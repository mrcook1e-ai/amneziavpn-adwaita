use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use amneziavpn_adwaita_core::profile::{HeaderVal, Profile, SplitMode};
use amneziavpn_adwaita_core::{log, store};
use gtk4 as gtk;
use gtk4::prelude::*;
use gtk4::{gio, glib, graphene, gsk};
use libadwaita as adw;
use libadwaita::prelude::AdwApplicationWindowExt;
use serde_json::json;

use crate::window::MainWindow;

const AWG31_CONF: &str = "\
[Interface]
Address = 10.8.1.2/32
DNS = 1.1.1.1, 1.0.0.1
PrivateKey = c2VjcmV0X3ByaXZhdGVfa2V5X2V4YW1wbGVfMTIzNDU=
MTU = 1420
Jc = 5
Jmin = 10
Jmax = 50
S1 = 88
S2 = 104
S3 = 32
S4 = 16
H1 = 100000-200000
H2 = 300000-400000
H3 = 500000-600000
H4 = 700000-800000
I1 = <b 0xdeadbeef>
HeaderProtectionKey = aGVhZGVyX3Byb3RlY3Rpb25fa2V5X2V4YW1wbGVfOTk=
ContentPaddingAddition = 64
RandomTrailers = on
DisableCookies = off

[Peer]
PublicKey = c2VydmVyX3B1YmxpY19rZXlfZXhhbXBsZV8xMjM0NTY=
PresharedKey = cHJlc2hhcmVkX2tleV9leGFtcGxlXzk4NzY1NDMyMTA=
AllowedIPs = 0.0.0.0/0
Endpoint = 31.77.183.118:43195
PersistentKeepalive = 15-30
";

const AWG20_CONF: &str = "\
[Interface]
Address = 10.8.2.5/32
DNS = 9.9.9.9
PrivateKey = c2VjcmV0X2tleV9hd2cyX2V4YW1wbGVfMTIzNDU2Nzg=
Jc = 4
Jmin = 8
Jmax = 40
S1 = 44
S2 = 66
S3 = 18
S4 = 24
H1 = 10-20
H2 = 30-40
H3 = 50-60
H4 = 70-80

[Peer]
PublicKey = c2VydmVyX2F3ZzJfcHVibGljX2tleV8xMjM0NTY3ODk=
AllowedIPs = 0.0.0.0/0
Endpoint = 185.220.101.44:51820
";

const AWG10_CONF: &str = "\
[Interface]
Address = 10.8.3.9/32
DNS = 1.1.1.1
PrivateKey = c2VjcmV0X2tleV9hd2cxX2V4YW1wbGVfMTIzNDU2Nzg=
Jc = 3
Jmin = 10
Jmax = 50
S1 = 15
S2 = 25
H1 = 101
H2 = 202
H3 = 303
H4 = 404

[Peer]
PublicKey = c2VydmVyX2F3ZzFfcHVibGljX2tleV8xMjM0NTY3ODk=
AllowedIPs = 0.0.0.0/0
Endpoint = 45.142.212.19:51820
";

fn pump(ms: u64) {
    let ctx = glib::MainContext::default();
    let deadline = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < deadline {
        while ctx.iteration(false) {}
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn render_widget_to_png(widget: &impl IsA<gtk::Widget>, w: i32, h: i32, path: &PathBuf) {
    widget.queue_draw();

    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let mut node = None;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        pump(60);
        widget.queue_draw();
        pump(60);
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
        if let Some(n) = snapshot.to_node() {
            node = Some(n);
            if start.elapsed() >= Duration::from_millis(300) {
                break;
            }
        }
    }
    let node = node.expect("WidgetPaintable did not produce a render node");

    let renderer = gsk::CairoRenderer::new();
    renderer
        .realize_for_display(&gtk::gdk::Display::default().expect("display"))
        .expect("realize cairo renderer");
    let rect = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
    let texture = renderer.render_texture(&node, Some(&rect));
    texture.save_to_png(path).expect("save screenshot png");
    renderer.unrealize();
    eprintln!("Saved screenshot: {}", path.display());
}

fn render_window_to_png(win: &adw::ApplicationWindow, path: &PathBuf) {
    win.set_default_size(960, 680);
    win.set_visible(true);
    render_widget_to_png(win, 960, 680, path);
}

#[test]
#[ignore = "run explicitly with gtk4-broadwayd to capture UI screenshots"]
fn capture_ui_screenshots() {
    let out_dir = PathBuf::from(
        std::env::var("AMZ_SCREENSHOT_DIR")
            .unwrap_or_else(|_| "/tmp/amneziavpn-adwaita-screenshots".into()),
    );
    fs::create_dir_all(&out_dir).expect("create screenshot dir");

    let tmp_xdg = out_dir.join("_xdg");
    let _ = fs::remove_dir_all(&tmp_xdg);
    let cfg_dir = tmp_xdg.join("config");
    let cache_dir = tmp_xdg.join("cache");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();

    adw::init().expect("adw init");
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_enable_animations(false);
    }
    crate::load_css();

    // Override XDG dirs AFTER GTK/broadway connects so broadwayd's socket under
    // ~/.cache is found while profiles/logs stay isolated in temp storage.
    // SAFETY: single-threaded ignored test dedicated to screenshot capture.
    unsafe {
        std::env::set_var("XDG_CONFIG_HOME", &cfg_dir);
        std::env::set_var("XDG_CACHE_HOME", &cache_dir);
    }

    // Ensure local icons are discoverable in hicolor icon theme
    if let Some(display) = gtk::gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        let repo_icons = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/icons");
        if repo_icons.is_dir() {
            theme.add_search_path(repo_icons);
        }
    }

    let style_mgr = adw::StyleManager::default();
    let app = adw::Application::builder()
        .application_id("org.amnezia.vpn.screenshots")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).expect("register app");

    // 1. Empty state (dark)
    style_mgr.set_color_scheme(adw::ColorScheme::ForceDark);
    let empty_win = MainWindow::new(&app, |_, _| {});
    empty_win.window().present();
    render_window_to_png(empty_win.window(), &out_dir.join("04_empty_dark.png"));
    empty_win.window().close();
    pump(100);

    // Seed realistic profiles + logs
    let profiles = vec![
        Profile {
            name: "Finland Helsinki".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), "1.0.0.1".into()],
            conf: AWG31_CONF.into(),
            h1: Some(HeaderVal::Str("100000-200000".into())),
            split_mode: SplitMode::Blacklist,
            split_list: "# Local / direct services\n192.168.0.0/16\n10.0.0.0/8\n77.88.55.0/24\n".into(),
            kill_switch: true,
            ..Default::default()
        },
        Profile {
            name: "Germany Frankfurt".into(),
            host: "185.220.101.44".into(),
            port: 51820,
            dns: ["9.9.9.9".into(), "149.112.112.112".into()],
            conf: AWG20_CONF.into(),
            split_mode: SplitMode::Whitelist,
            split_list: "1.1.1.1/32\n8.8.8.8/32\n".into(),
            ..Default::default()
        },
        Profile {
            name: "Netherlands AMS".into(),
            host: "45.142.212.19".into(),
            port: 51820,
            dns: ["1.1.1.1".into(), String::new()],
            conf: AWG10_CONF.into(),
            split_mode: SplitMode::All,
            ..Default::default()
        },
    ];
    store::save(&profiles).expect("save demo profiles");

    log::info("import.ok", &[("profile", json!("Finland Helsinki")), ("host", json!("31.77.183.118:43195"))]);
    log::info("toggle", &[("iface", json!("awg0")), ("on", json!(true)), ("profile", json!("Finland Helsinki"))]);
    log::warn("dns.fallback", &[("iface", json!("awg0")), ("reason", json!("resolvectl slow"))]);
    log::error("tunnel.operation.fail", &[("action", json!("Connect")), ("error_type", json!("StackVersionError"))]);
    log::info("toggle", &[("iface", json!("awg0")), ("on", json!(true)), ("profile", json!("Finland Helsinki"))]);

    // 2. Main window (dark, connected + sparkline)
    style_mgr.set_color_scheme(adw::ColorScheme::ForceDark);
    let win = MainWindow::new(&app, |_, _| {});
    win.window().present();
    pump(250);
    // Re-apply connected state right before snapshot so the real sysfs poll cannot overwrite it.
    win.demo_set_first_connected();
    render_widget_to_png(win.window(), 960, 680, &out_dir.join("01_main_dark.png"));

    // 3. Main window (light, connected + sparkline)
    style_mgr.set_color_scheme(adw::ColorScheme::ForceLight);
    win.demo_set_first_connected();
    render_widget_to_png(win.window(), 960, 680, &out_dir.join("02_main_light.png"));

    // Back to dark for remaining views
    style_mgr.set_color_scheme(adw::ColorScheme::ForceDark);

    // 4. Import revealer open (with error feedback)
    win.demo_set_first_connected();
    win.demo_set_import_open(true, Some("Enter a valid vpn:// link."));
    render_widget_to_png(win.window(), 960, 680, &out_dir.join("03_import_open_dark.png"));
    win.demo_set_import_open(false, None);
    win.window().close();
    pump(100);

    // 5. Server Settings — Routing page (inside AdwToolbarView matching PreferencesDialog)
    let routing_page = crate::routing::RoutingPage::new(|_| {});
    routing_page.set_profile(&profiles[0]);
    let routing_win = adw::ApplicationWindow::builder()
        .application(&app)
        .title("Server settings")
        .default_width(680)
        .default_height(680)
        .build();
    let rt_tb = adw::ToolbarView::new();
    let rt_hdr = adw::HeaderBar::new();
    rt_hdr.set_title_widget(Some(&adw::WindowTitle::new("Server settings", "Routing")));
    rt_tb.add_top_bar(&rt_hdr);
    rt_tb.set_content(Some(routing_page.page()));
    routing_win.set_content(Some(&rt_tb));
    routing_win.present();
    render_widget_to_png(&routing_win, 680, 680, &out_dir.join("05_settings_routing_dark.png"));
    routing_win.close();
    pump(100);

    // 6. Server Settings — Details page (with Obfuscation expanded)
    let details_page = crate::details::DetailsPage::new(|_| {});
    details_page.set_profile(&profiles[0]);
    details_page.set_obfuscation_expanded(true);
    let details_win = adw::ApplicationWindow::builder()
        .application(&app)
        .title("Server settings")
        .default_width(680)
        .default_height(680)
        .build();
    let dt_tb = adw::ToolbarView::new();
    let dt_hdr = adw::HeaderBar::new();
    dt_hdr.set_title_widget(Some(&adw::WindowTitle::new("Server settings", "Details")));
    dt_tb.add_top_bar(&dt_hdr);
    dt_tb.set_content(Some(details_page.page()));
    details_win.set_content(Some(&dt_tb));
    details_win.present();
    render_widget_to_png(&details_win, 680, 680, &out_dir.join("06_settings_details_dark.png"));
    details_win.close();
    pump(100);

    // 7. Logs dialog content (with HeaderBar actions matching LogsDialog)
    let log_page = crate::log_page::LogPage::new();
    log_page.refresh();
    let logs_win = adw::ApplicationWindow::builder()
        .application(&app)
        .title("Application Log")
        .default_width(800)
        .default_height(580)
        .build();
    let lg_tb = adw::ToolbarView::new();
    let lg_hdr = adw::HeaderBar::new();
    lg_hdr.pack_start(
        &gtk::Button::builder()
            .icon_name("amz-refresh-symbolic")
            .tooltip_text("Refresh logs")
            .build(),
    );
    lg_hdr.pack_start(
        &gtk::Button::builder()
            .icon_name("amz-copy-symbolic")
            .tooltip_text("Copy visible logs")
            .build(),
    );
    lg_hdr.pack_end(
        &gtk::Button::builder()
            .icon_name("amz-trash-symbolic")
            .tooltip_text("Clear logs")
            .css_classes(["destructive-action"])
            .build(),
    );
    lg_tb.add_top_bar(&lg_hdr);
    lg_tb.set_content(Some(log_page.widget()));
    logs_win.set_content(Some(&lg_tb));
    logs_win.present();
    render_widget_to_png(&logs_win, 800, 580, &out_dir.join("07_logs_dark.png"));
    logs_win.close();

    let _ = fs::remove_dir_all(&tmp_xdg);
}
