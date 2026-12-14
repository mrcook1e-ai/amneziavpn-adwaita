use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use amneziavpn_adwaita_core::{
    Profile, TunnelError, TunnelStatus, TunnelStatusCache, awg_version_label, build_conf, decode,
    log, store, tunnel,
};
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib, pango};
use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::about::present_about;
use crate::cockpit::Cockpit;
use crate::details::DetailsPage;
use crate::log_page::LogPage;
use crate::logs_dialog::LogsDialog;
use crate::routing::RoutingPage;
use crate::settings_dialog::ServerSettingsDialog;

fn iface_for(idx: usize) -> String {
    format!("awg{idx}")
}

fn error_type_name(err: &TunnelError) -> &'static str {
    match err {
        TunnelError::StackVersion(_) => "StackVersionError",
        TunnelError::PermissionDenied(_) => "PermissionDenied",
        TunnelError::Failed(_) => "TunnelError",
    }
}

struct MainWindowInner {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::NavigationSplitView,

    profiles: RefCell<Vec<Profile>>,
    selected: Cell<Option<usize>>,
    tunnel_lock: Arc<Mutex<()>>,
    operation_busy: Cell<bool>,
    pending_reapply: Cell<bool>,
    suppress_reapply: Cell<bool>,
    status_cache: TunnelStatusCache,
    #[cfg(test)]
    demo_lock_status: Cell<bool>,
    on_vpn_change: Box<dyn Fn(String, bool)>,

    // Sidebar widgets
    import_toggle: gtk::ToggleButton,
    import_revealer: gtk::Revealer,
    url_entry: adw::EntryRow,
    import_error: gtk::Label,
    sidebar_list: gtk::ListBox,
    sidebar_dots: RefCell<Vec<gtk::Box>>,

    // Content widgets
    window_title: adw::WindowTitle,
    outer_stack: gtk::Stack,
    server_settings_action: gio::SimpleAction,

    // Long-lived pages & dialogs
    cockpit: Cockpit,
    details: DetailsPage,
    routing: RoutingPage,
    log_page: LogPage,
    settings_dialog: ServerSettingsDialog,
    logs_dialog: LogsDialog,
}

#[derive(Clone)]
pub struct MainWindow {
    inner: Rc<MainWindowInner>,
}

impl MainWindow {
    pub fn new<F>(app: &adw::Application, on_vpn_change: F) -> Self
    where
        F: Fn(String, bool) + 'static,
    {
        let profiles = match store::load() {
            Ok(p) => p,
            Err(err) => {
                log::error("store.load.fail", &[("error", json!(err.to_string()))]);
                Vec::new()
            }
        };
        let initial_selected = if profiles.is_empty() { None } else { Some(0) };

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Amnezia VPN")
            .default_width(960)
            .default_height(680)
            .build();

        let toasts = adw::ToastOverlay::new();
        window.set_content(Some(&toasts));

        let split = adw::NavigationSplitView::builder()
            .min_sidebar_width(270.0)
            .max_sidebar_width(340.0)
            .sidebar_width_fraction(0.27)
            .build();
        toasts.set_child(Some(&split));

        // ── Sidebar widgets ───────────────────────────────────────────
        let sidebar_toolbar = adw::ToolbarView::new();
        let sidebar_header = adw::HeaderBar::new();
        let sidebar_title = gtk::Label::builder()
            .label("Amnezia VPN")
            .css_classes(["title-4"])
            .build();
        sidebar_header.set_title_widget(Some(&sidebar_title));

        let import_toggle = gtk::ToggleButton::builder()
            .icon_name("amz-plus-symbolic")
            .tooltip_text("Add server")
            .build();
        sidebar_header.pack_start(&import_toggle);
        sidebar_toolbar.add_top_bar(&sidebar_header);

        let import_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["amz-import-box"])
            .build();

        let import_lb = gtk::ListBox::builder()
            .css_classes(["boxed-list"])
            .selection_mode(gtk::SelectionMode::None)
            .build();

        let url_entry = adw::EntryRow::builder()
            .title("vpn:// link")
            .input_hints(gtk::InputHints::NO_SPELLCHECK)
            .build();

        let go_btn = gtk::Button::builder()
            .icon_name("amz-arrow-right-symbolic")
            .tooltip_text("Import URL")
            .css_classes(["suggested-action", "amz-import-go"])
            .valign(gtk::Align::Center)
            .build();
        url_entry.add_suffix(&go_btn);
        import_lb.append(&url_entry);

        let file_row = adw::ActionRow::builder()
            .title("Import from file…")
            .activatable(true)
            .build();
        file_row.add_prefix(
            &gtk::Image::builder()
                .icon_name("amz-file-import-symbolic")
                .pixel_size(16)
                .build(),
        );
        import_lb.append(&file_row);

        let import_error = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["error"])
            .visible(false)
            .build();
        import_error.set_accessible_role(gtk::AccessibleRole::Alert);

        import_box.append(&import_lb);
        import_box.append(&import_error);
        import_box.append(
            &gtk::Separator::builder()
                .orientation(gtk::Orientation::Horizontal)
                .margin_top(4)
                .build(),
        );

        let import_revealer = gtk::Revealer::builder()
            .child(&import_box)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .reveal_child(false)
            .build();

        let sidebar_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();

        let sidebar_sw = gtk::ScrolledWindow::builder()
            .child(&sidebar_list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();

        let sidebar_body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar_body.append(&import_revealer);
        sidebar_body.append(&sidebar_sw);
        sidebar_toolbar.set_content(Some(&sidebar_body));

        let sidebar_page = adw::NavigationPage::builder()
            .child(&sidebar_toolbar)
            .title("Servers")
            .build();
        split.set_sidebar(Some(&sidebar_page));

        // ── Content widgets ───────────────────────────────────────────
        let content_toolbar = adw::ToolbarView::new();
        let content_header = adw::HeaderBar::new();
        let window_title = adw::WindowTitle::new("Amnezia VPN", "");
        content_header.set_title_widget(Some(&window_title));

        let main_menu = build_main_menu();
        let menu_btn = gtk::MenuButton::builder()
            .icon_name("amz-menu-symbolic")
            .menu_model(&main_menu)
            .primary(true)
            .tooltip_text("Main menu")
            .build();
        content_header.pack_end(&menu_btn);

        let settings_btn = gtk::Button::builder()
            .icon_name("amz-settings-symbolic")
            .tooltip_text("Server settings")
            .action_name("win.server-settings")
            .build();
        content_header.pack_end(&settings_btn);
        content_toolbar.add_top_bar(&content_header);

        let outer_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();

        let empty_btn = gtk::Button::builder()
            .label("Add server")
            .css_classes(["pill", "suggested-action"])
            .halign(gtk::Align::Center)
            .build();
        let empty_page = adw::StatusPage::builder()
            .icon_name("amz-brand-symbolic")
            .title("No server selected")
            .description("Import a vpn:// link or a config file to get started")
            .child(&empty_btn)
            .build();
        outer_stack.add_named(&empty_page, Some("empty"));

        let cockpit = Cockpit::new();
        let toasts_for_details = toasts.clone();
        let details = DetailsPage::new(move |msg| {
            toasts_for_details.add_toast(adw::Toast::builder().title(&msg).timeout(2).build());
        });

        type RoutingCallback = Box<dyn Fn(Profile)>;
        let routing_handler: Rc<RefCell<Option<RoutingCallback>>> =
            Rc::new(RefCell::new(None));
        let routing_handler_cb = routing_handler.clone();
        let routing = RoutingPage::new(move |p| {
            if let Some(cb) = routing_handler_cb.borrow().as_ref() {
                cb(p);
            }
        });
        let log_page = LogPage::new();

        let profile_sw = gtk::ScrolledWindow::builder()
            .child(cockpit.widget())
            .vexpand(true)
            .build();
        outer_stack.add_named(&profile_sw, Some("profile"));

        content_toolbar.set_content(Some(&outer_stack));
        let content_page = adw::NavigationPage::builder()
            .child(&content_toolbar)
            .title("Tunnel")
            .build();
        split.set_content(Some(&content_page));

        let settings_dialog = ServerSettingsDialog::new(routing.clone(), details.clone());
        let logs_dialog = LogsDialog::new(log_page.clone());

        let server_settings_action = gio::SimpleAction::new("server-settings", None);
        server_settings_action.set_enabled(initial_selected.is_some());

        let win = Self {
            inner: Rc::new(MainWindowInner {
                window: window.clone(),
                toasts,
                split,
                profiles: RefCell::new(profiles),
                selected: Cell::new(initial_selected),
                tunnel_lock: Arc::new(Mutex::new(())),
                operation_busy: Cell::new(false),
                pending_reapply: Cell::new(false),
                suppress_reapply: Cell::new(false),
                status_cache: TunnelStatusCache::new(),
                #[cfg(test)]
                demo_lock_status: Cell::new(false),
                on_vpn_change: Box::new(on_vpn_change),
                import_toggle: import_toggle.clone(),
                import_revealer,
                url_entry: url_entry.clone(),
                import_error,
                sidebar_list: sidebar_list.clone(),
                sidebar_dots: RefCell::new(Vec::new()),
                window_title,
                outer_stack,
                server_settings_action: server_settings_action.clone(),
                cockpit,
                details: details.clone(),
                routing,
                log_page,
                settings_dialog,
                logs_dialog,
            }),
        };

        // Hook routing change, settings-chip click, and rename callbacks now that `win` exists.
        {
            let win_r = win.clone();
            *routing_handler.borrow_mut() = Some(Box::new(move |p| {
                win_r.on_routing_change(p);
            }));
        }
        {
            let win_s = win.clone();
            win.inner.cockpit.set_on_open_settings(move || {
                win_s.open_server_settings();
            });
        }
        {
            let win_n = win.clone();
            win.inner.details.set_on_rename(move |new_name| {
                win_n.on_profile_rename(new_name);
            });
        }

        win.install_actions(server_settings_action);
        win.connect_signals(&empty_btn, &go_btn, &file_row);

        // Initial render + 1s background status refresh timer
        win.render_sidebar();
        win.show_selected();
        win.refresh_statuses();
        let win_poll = win.clone();
        glib::timeout_add_local(Duration::from_millis(1000), move || {
            win_poll.refresh_statuses();
            glib::ControlFlow::Continue
        });

        win
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.inner.window
    }

    pub fn status_for(&self, iface: &str) -> TunnelStatus {
        self.inner.status_cache.get(iface)
    }

    pub fn profiles_snapshot(&self) -> (Option<usize>, Vec<Profile>) {
        (
            self.inner.selected.get(),
            self.inner.profiles.borrow().clone(),
        )
    }

    pub fn toggle_active_vpn(&self) {
        if self.inner.selected.get().is_none() || self.inner.profiles.borrow().is_empty() {
            return;
        }
        self.inner.cockpit.trigger_toggle();
    }

    pub fn tray_switch_to(&self, idx: usize) {
        let profiles = self.inner.profiles.borrow();
        if idx >= profiles.len() || Some(idx) == self.inner.selected.get() {
            return;
        }
        let target_profile = profiles[idx].clone();
        drop(profiles);

        if let Some(old) = self.inner.selected.get() {
            let old_iface = iface_for(old);
            if self.status_for(&old_iface).up {
                if self.switch_tunnels(old_iface, iface_for(idx), target_profile) {
                    self.inner.selected.set(Some(idx));
                    self.show_selected();
                }
                return;
            }
        }

        self.inner.selected.set(Some(idx));
        self.show_selected();
        self.render_sidebar();
    }

    pub fn toast(&self, text: &str) {
        self.inner
            .toasts
            .add_toast(adw::Toast::builder().title(text).timeout(2).build());
    }

    // ================================================================
    // Wiring & actions
    // ================================================================

    fn install_actions(&self, server_settings_action: gio::SimpleAction) {
        let win = self.clone();
        server_settings_action.connect_activate(move |_, _| {
            win.open_server_settings();
        });
        self.inner.window.add_action(&server_settings_action);

        let logs_action = gio::SimpleAction::new("logs", None);
        let win = self.clone();
        logs_action.connect_activate(move |_, _| {
            win.open_logs(false);
        });
        self.inner.window.add_action(&logs_action);

        let clean_action = gio::SimpleAction::new("clean-stale", None);
        let win = self.clone();
        clean_action.connect_activate(move |_, _| {
            win.on_clean_stale();
        });
        self.inner.window.add_action(&clean_action);

        let about_action = gio::SimpleAction::new("about", None);
        let win = self.clone();
        about_action.connect_activate(move |_, _| {
            present_about(&win.inner.window);
        });
        self.inner.window.add_action(&about_action);

        let quit_action = gio::SimpleAction::new("quit", None);
        let win = self.clone();
        quit_action.connect_activate(move |_, _| {
            win.quit_app();
        });
        self.inner.window.add_action(&quit_action);
    }

    fn connect_signals(
        &self,
        empty_btn: &gtk::Button,
        go_btn: &gtk::Button,
        file_row: &adw::ActionRow,
    ) {
        // Import toggle & entry
        let win = self.clone();
        self.inner.import_toggle.connect_toggled(move |btn| {
            let active = btn.is_active();
            win.inner.import_revealer.set_reveal_child(active);
            if active {
                win.inner.url_entry.grab_focus();
            } else {
                btn.grab_focus();
            }
        });

        let win = self.clone();
        empty_btn.connect_clicked(move |_| {
            win.inner.import_toggle.set_active(true);
        });

        let win = self.clone();
        self.inner.url_entry.connect_entry_activated(move |_| {
            win.on_url_import();
        });

        let win = self.clone();
        go_btn.connect_clicked(move |_| {
            win.on_url_import();
        });

        let win = self.clone();
        file_row.connect_activated(move |_| {
            win.on_file_import();
        });

        // Sidebar activation
        let win = self.clone();
        self.inner.sidebar_list.connect_row_activated(move |_, row| {
            win.on_sidebar_activate(row);
        });

        // Remask secrets whenever the window hides
        let details = self.inner.details.clone();
        self.inner.window.connect_visible_notify(move |w| {
            if !w.is_visible() {
                details.remask_secrets();
            }
        });

        // Keyboard shortcuts
        let key_ctl = gtk::EventControllerKey::new();
        let win = self.clone();
        key_ctl.connect_key_pressed(move |_ctl, keyval, _keycode, state| {
            if !state.contains(gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            if keyval == gdk::Key::i || keyval == gdk::Key::I {
                let active = win.inner.import_toggle.is_active();
                win.inner.import_toggle.set_active(!active);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::t || keyval == gdk::Key::T {
                win.toggle_active_vpn();
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::f || keyval == gdk::Key::F {
                win.open_logs(true);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::l || keyval == gdk::Key::L {
                win.open_logs(false);
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::comma {
                win.open_server_settings();
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::q || keyval == gdk::Key::Q {
                win.quit_app();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.inner.window.add_controller(key_ctl);
    }

    fn quit_app(&self) {
        if let Some(app) = self.inner.window.application() {
            app.quit();
        }
    }

    fn open_server_settings(&self) {
        if self.inner.selected.get().is_none() || self.inner.profiles.borrow().is_empty() {
            return;
        }
        self.inner.settings_dialog.present(&self.inner.window);
    }

    fn open_logs(&self, focus_search: bool) {
        self.inner.logs_dialog.refresh();
        self.inner.logs_dialog.present(&self.inner.window);
        if focus_search {
            self.inner.logs_dialog.focus_search();
        }
    }

    // ================================================================
    // Status polling
    // ================================================================

    fn refresh_statuses(&self) {
        #[cfg(test)]
        if self.inner.demo_lock_status.get() {
            return;
        }
        let count = self.inner.profiles.borrow().len();
        let ifaces: Vec<String> = (0..count).map(iface_for).collect();
        let (tx, rx) = async_channel::bounded::<()>(1);

        let started = self.inner.status_cache.refresh(ifaces, move || {
            let _ = tx.try_send(());
        });

        if started {
            let win = self.clone();
            glib::spawn_future_local(async move {
                if rx.recv().await.is_ok() {
                    win.render_cached_status();
                }
            });
        }
    }

    fn render_cached_status(&self) {
        self.update_sidebar_status_dots();
        if let Some(idx) = self.inner.selected.get() {
            let count = self.inner.profiles.borrow().len();
            if idx < count {
                self.inner
                    .cockpit
                    .set_status(self.status_for(&iface_for(idx)));
            }
        }
    }

    // ================================================================
    // Sidebar rendering & selection
    // ================================================================

    fn render_sidebar(&self) {
        while let Some(child) = self.inner.sidebar_list.first_child() {
            self.inner.sidebar_list.remove(&child);
        }

        let mut dots = self.inner.sidebar_dots.borrow_mut();
        dots.clear();

        let profiles = self.inner.profiles.borrow();
        for (idx, p) in profiles.iter().enumerate() {
            let (row, dot) = self.make_sidebar_row(idx, p);
            dots.push(dot);
            self.inner.sidebar_list.append(&row);
        }
        drop(dots);
        drop(profiles);

        if let Some(idx) = self.inner.selected.get()
            && let Some(row) = self.inner.sidebar_list.row_at_index(idx as i32)
        {
            self.inner.sidebar_list.select_row(Some(&row));
        }
    }

    fn update_sidebar_status_dots(&self) {
        #[cfg(test)]
        if self.inner.demo_lock_status.get() {
            return;
        }
        let dots = self.inner.sidebar_dots.borrow();
        for (idx, dot) in dots.iter().enumerate() {
            let up = self.status_for(&iface_for(idx)).up;
            if up {
                dot.remove_css_class("down");
                dot.add_css_class("up");
            } else {
                dot.remove_css_class("up");
                dot.add_css_class("down");
            }
        }
    }

    fn make_sidebar_row(&self, idx: usize, p: &Profile) -> (gtk::ListBoxRow, gtk::Box) {
        let row = gtk::ListBoxRow::builder()
            .css_classes(["amz-server-row"])
            .build();
        let hbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(10)
            .margin_end(6)
            .margin_top(8)
            .margin_bottom(8)
            .build();

        let dot = gtk::Box::builder()
            .css_classes(["amz-dot"])
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .build();
        dot.add_css_class(if self.status_for(&iface_for(idx)).up {
            "up"
        } else {
            "down"
        });
        hbox.append(&dot);

        let vbox = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();

        let name_lbl = gtk::Label::builder()
            .label(&p.name)
            .xalign(0.0)
            .css_classes(["amz-server-name"])
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        let host_lbl = gtk::Label::builder()
            .label(p.host_port())
            .xalign(0.0)
            .css_classes(["amz-server-host", "caption"])
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        let proto_lbl = gtk::Label::builder()
            .label(awg_version_label(&p.conf))
            .xalign(0.0)
            .css_classes(["amz-proto-badge", "caption"])
            .valign(gtk::Align::Center)
            .build();

        let sub = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .build();
        sub.append(&host_lbl);
        sub.append(&proto_lbl);

        vbox.append(&name_lbl);
        vbox.append(&sub);
        hbox.append(&vbox);

        let del_btn = gtk::Button::builder()
            .icon_name("amz-trash-symbolic")
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .css_classes(["flat", "circular", "amz-del-btn"])
            .tooltip_text("Delete")
            .can_focus(true)
            .build();
        let win = self.clone();
        del_btn.connect_clicked(move |_| {
            win.on_delete(idx);
        });
        hbox.append(&del_btn);

        row.set_child(Some(&hbox));
        (row, dot)
    }

    fn on_sidebar_activate(&self, row: &gtk::ListBoxRow) {
        let raw_idx = row.index();
        if raw_idx < 0 {
            return;
        }
        let idx = raw_idx as usize;
        let len = self.inner.profiles.borrow().len();
        if idx >= len {
            return;
        }

        if Some(idx) == self.inner.selected.get() {
            self.inner.split.set_show_content(true);
            return;
        }

        if let Some(old) = self.inner.selected.get()
            && old < len
            && self.status_for(&iface_for(old)).up
        {
            self.ask_switch(old, idx);
            return;
        }

        self.inner.selected.set(Some(idx));
        self.show_selected();
        self.inner.split.set_show_content(true);
    }

    fn ask_switch(&self, old_idx: usize, new_idx: usize) {
        let new_name = {
            let profiles = self.inner.profiles.borrow();
            let Some(p) = profiles.get(new_idx) else {
                return;
            };
            p.name.clone()
        };

        let dialog = adw::AlertDialog::builder()
            .heading("Switch server?")
            .body(format!(
                "Disconnect from the current server and connect to \"{new_name}\"?"
            ))
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("switch", "Switch");
        dialog.set_response_appearance("switch", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("switch"));
        dialog.set_close_response("cancel");

        let win = self.clone();
        dialog.connect_response(None, move |_, response| {
            win.on_switch_response(response, old_idx, new_idx);
        });
        dialog.present(Some(&self.inner.window));
    }

    fn on_switch_response(&self, response: &str, old_idx: usize, new_idx: usize) {
        if response != "switch" {
            if let Some(row) = self.inner.sidebar_list.row_at_index(old_idx as i32) {
                self.inner.sidebar_list.select_row(Some(&row));
            }
            return;
        }

        let target = {
            let profiles = self.inner.profiles.borrow();
            profiles.get(new_idx).cloned()
        };
        let Some(p) = target else {
            return;
        };

        let old_iface = iface_for(old_idx);
        let new_iface = iface_for(new_idx);
        if self.switch_tunnels(old_iface, new_iface, p) {
            self.inner.selected.set(Some(new_idx));
            self.show_selected();
        }
    }

    fn show_selected(&self) {
        let Some(idx) = self.inner.selected.get() else {
            self.inner.outer_stack.set_visible_child_name("empty");
            self.set_header(None);
            return;
        };
        let profile = {
            let profiles = self.inner.profiles.borrow();
            profiles.get(idx).cloned()
        };
        let Some(p) = profile else {
            self.inner.outer_stack.set_visible_child_name("empty");
            self.set_header(None);
            return;
        };

        let iface = iface_for(idx);
        self.set_header(Some(&p));

        let win = self.clone();
        let iface_cb = iface.clone();
        self.inner.cockpit.set_profile(&p, &iface, move |state| {
            win.toggle(idx, iface_cb.clone(), state);
        });
        self.inner.cockpit.set_status(self.status_for(&iface));
        self.inner.details.set_profile(&p);
        self.inner.routing.set_profile(&p);
        self.inner.log_page.refresh();

        self.inner.outer_stack.set_visible_child_name("profile");
        self.inner.split.set_show_content(true);
    }

    fn set_header(&self, p: Option<&Profile>) {
        match p {
            Some(prof) => {
                self.inner.window_title.set_title(&prof.name);
                self.inner.window_title.set_subtitle(&prof.host_port());
                self.inner.server_settings_action.set_enabled(true);
            }
            None => {
                self.inner.window_title.set_title("Amnezia VPN");
                self.inner.window_title.set_subtitle("");
                self.inner.server_settings_action.set_enabled(false);
            }
        }
    }

    // ================================================================
    // Import
    // ================================================================

    fn on_url_import(&self) {
        let text = self.inner.url_entry.text().trim().to_string();
        if text.is_empty() {
            self.set_import_error(Some("Enter a vpn:// link to import."));
            return;
        }
        if !text.starts_with("vpn://") {
            self.set_import_error(Some("Enter a valid vpn:// link."));
            return;
        }
        if !self.do_import(&text) {
            return;
        }
        self.inner.url_entry.set_text("");
        self.inner.import_toggle.set_active(false);
    }

    fn set_import_error(&self, message: Option<&str>) {
        self.inner.import_error.set_text(message.unwrap_or(""));
        self.inner.import_error.set_visible(message.is_some());
        if message.is_none() {
            self.inner.url_entry.remove_css_class("error");
            return;
        }
        self.inner.url_entry.add_css_class("error");
        self.inner.import_toggle.set_active(true);
    }

    fn on_file_import(&self) {
        let flt = gtk::FileFilter::new();
        flt.set_name(Some("VPN config files (*.txt, *.vpn, *.conf)"));
        flt.add_pattern("*.txt");
        flt.add_pattern("*.vpn");
        flt.add_pattern("*.conf");
        flt.add_mime_type("text/plain");

        let flt_store = gio::ListStore::new::<gtk::FileFilter>();
        flt_store.append(&flt);

        let chooser = gtk::FileDialog::builder()
            .title("Import VPN config")
            .filters(&flt_store)
            .default_filter(&flt)
            .build();

        let win = self.clone();
        chooser.open(
            Some(&self.inner.window),
            None::<&gio::Cancellable>,
            move |res| {
                let Ok(file) = res else {
                    return;
                };
                let win_load = win.clone();
                file.load_contents_async(None::<&gio::Cancellable>, move |load_res| {
                    let Ok((bytes, _etag)) = load_res else {
                        return;
                    };
                    let raw = String::from_utf8_lossy(&bytes);
                    let candidate = raw
                        .lines()
                        .map(str::trim)
                        .find(|line| line.starts_with("vpn://"))
                        .unwrap_or(raw.as_ref());
                    win_load.do_import(candidate);
                });
            },
        );
    }

    fn do_import(&self, text: &str) -> bool {
        let profile = match decode(text) {
            Ok(p) => p,
            Err(err) => {
                log::error("import.fail", &[("error", json!(err.to_string()))]);
                self.set_import_error(Some(
                    "Couldn't import this VPN link. Check the link and try again.",
                ));
                return false;
            }
        };

        let name = profile.name.clone();
        let host_port = profile.host_port();

        let new_idx = {
            let mut profiles = self.inner.profiles.borrow_mut();
            profiles.push(profile);
            self.save_profiles(&profiles);
            profiles.len() - 1
        };

        log::info(
            "import.ok",
            &[("profile", json!(name)), ("host", json!(host_port))],
        );
        self.inner.selected.set(Some(new_idx));
        self.render_sidebar();
        self.show_selected();
        self.refresh_statuses();
        self.toast(&format!("Imported \"{name}\""));
        self.set_import_error(None);
        true
    }

    fn save_profiles(&self, profiles: &[Profile]) {
        if let Err(err) = store::save(profiles) {
            log::error("store.save.fail", &[("error", json!(err.to_string()))]);
        }
    }

    // ================================================================
    // Delete
    // ================================================================

    fn on_delete(&self, idx: usize) {
        let name = {
            let profiles = self.inner.profiles.borrow();
            let Some(p) = profiles.get(idx) else {
                return;
            };
            p.name.clone()
        };

        let dialog = adw::AlertDialog::builder()
            .heading(format!("Remove \"{name}\"?"))
            .body("The server will be removed from your list.")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("remove", "Remove");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");

        let win = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "remove" {
                win.on_delete_confirmed(idx);
            }
        });
        dialog.present(Some(&self.inner.window));
    }

    fn on_delete_confirmed(&self, idx: usize) {
        let name = {
            let profiles = self.inner.profiles.borrow();
            let Some(p) = profiles.get(idx) else {
                return;
            };
            p.name.clone()
        };

        let iface = iface_for(idx);
        if self.status_for(&iface).up {
            if !self.start_tunnel_operation("Disconnecting…") {
                return;
            }
            let win = self.clone();
            let iface_op = iface.clone();
            self.run_tunnel_operation(
                "Disconnect",
                move || tunnel::down(&iface_op),
                move |failure| {
                    win.remove_profile_at(idx, &name);
                    win.finish_tunnel_operation();
                    if failure.is_none() {
                        (win.inner.on_vpn_change)(name.clone(), false);
                    }
                },
            );
            return;
        }

        self.remove_profile_at(idx, &name);
        self.render_sidebar();
        self.show_selected();
        self.refresh_statuses();
    }

    fn remove_profile_at(&self, idx: usize, name: &str) {
        let mut profiles = self.inner.profiles.borrow_mut();
        if idx >= profiles.len() {
            return;
        }
        profiles.remove(idx);
        self.save_profiles(&profiles);
        let len = profiles.len();
        drop(profiles);

        log::info("profile.delete", &[("profile", json!(name))]);
        if len == 0 {
            self.inner.selected.set(None);
        } else {
            self.inner.selected.set(Some(idx.min(len - 1)));
        }
    }

    // ================================================================
    // Tunnel operations
    // ================================================================

    fn start_tunnel_operation(&self, message: &str) -> bool {
        if self.inner.operation_busy.get() || self.inner.tunnel_lock.try_lock().is_err() {
            self.toast("Tunnel busy — please wait");
            return false;
        }
        self.inner.operation_busy.set(true);
        self.inner.cockpit.start_busy(message);
        true
    }

    fn run_tunnel_operation<Op, Done>(&self, action: &'static str, operation: Op, on_done: Done)
    where
        Op: FnOnce() -> Result<(), TunnelError> + Send + 'static,
        Done: FnOnce(Option<String>) + 'static,
    {
        let lock = Arc::clone(&self.inner.tunnel_lock);
        let (tx, rx) = async_channel::bounded::<Option<String>>(1);

        std::thread::spawn(move || {
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let failure = match operation() {
                Ok(()) => None,
                Err(err) => {
                    let msg = tunnel::operation_failure_message(action, &err);
                    log::error(
                        "tunnel.operation.fail",
                        &[
                            ("action", json!(action)),
                            ("error_type", json!(error_type_name(&err))),
                        ],
                    );
                    Some(msg)
                }
            };
            drop(_guard);
            let _ = tx.try_send(failure);
        });

        glib::spawn_future_local(async move {
            if let Ok(failure) = rx.recv().await {
                on_done(failure);
            }
        });
    }

    fn finish_tunnel_operation(&self) {
        self.inner.operation_busy.set(false);
        self.render_sidebar();
        self.inner.cockpit.finish_busy();
        self.refresh_statuses();

        if self.inner.pending_reapply.replace(false)
            && let Some(selected) = self.inner.selected.get()
        {
            let profile = self.inner.profiles.borrow().get(selected).cloned();
            let iface = iface_for(selected);
            if let Some(p) = profile
                && tunnel::is_up(&iface)
            {
                self.reapply(iface, p);
            }
        }
    }

    fn flush_routing_without_reapply(&self) {
        self.inner.suppress_reapply.set(true);
        self.inner.routing.flush_pending();
        self.inner.suppress_reapply.set(false);
    }

    fn on_routing_change(&self, p: Profile) {
        let Some(selected) = self.inner.selected.get() else {
            return;
        };
        {
            let mut profiles = self.inner.profiles.borrow_mut();
            if selected >= profiles.len() {
                return;
            }
            profiles[selected] = p.clone();
            self.save_profiles(&profiles);
        }
        self.inner.cockpit.update_profile_metadata(&p);
        self.inner.details.set_profile(&p);
        self.render_sidebar();

        if self.inner.suppress_reapply.get() {
            return;
        }
        let iface = iface_for(selected);
        if self.status_for(&iface).up {
            if self.inner.operation_busy.get() {
                self.inner.pending_reapply.set(true);
                return;
            }
            self.reapply(iface, p);
        }
    }

    fn toggle(&self, idx: usize, iface: String, state: bool) {
        let action = if state { "Connect" } else { "Disconnect" };
        let message = if state {
            "Connecting…"
        } else {
            "Disconnecting…"
        };
        if !self.start_tunnel_operation(message) {
            return;
        }

        if state {
            self.flush_routing_without_reapply();
        }

        let Some(p) = self.inner.profiles.borrow().get(idx).cloned() else {
            self.finish_tunnel_operation();
            return;
        };

        log::info(
            "toggle",
            &[
                ("iface", json!(iface)),
                ("on", json!(state)),
                ("profile", json!(p.name)),
            ],
        );

        let profile_name = p.name.clone();
        let iface_op = iface.clone();
        let win = self.clone();

        self.run_tunnel_operation(
            action,
            move || {
                if state {
                    let result = build_conf(&p, &iface_op);
                    tunnel::install_conf(&iface_op, &result.conf, &result.postup, &result.postdown)?;
                    tunnel::up(&iface_op)
                } else {
                    tunnel::down(&iface_op)
                }
            },
            move |failure| {
                let success_msg = if state { "Connected" } else { "Disconnected" };
                win.toast(failure.as_deref().unwrap_or(success_msg));
                win.finish_tunnel_operation();
                if failure.is_none() {
                    (win.inner.on_vpn_change)(profile_name, state);
                }
            },
        );
    }

    fn reapply(&self, iface: String, p: Profile) {
        if !self.start_tunnel_operation("Reapplying settings…") {
            return;
        }
        self.flush_routing_without_reapply();

        let fresh_p = self
            .inner
            .selected
            .get()
            .and_then(|idx| self.inner.profiles.borrow().get(idx).cloned())
            .unwrap_or(p);

        let iface_op = iface.clone();
        let win = self.clone();
        self.run_tunnel_operation(
            "Reapply",
            move || {
                let _ = tunnel::down(&iface_op);
                let result = build_conf(&fresh_p, &iface_op);
                tunnel::install_conf(&iface_op, &result.conf, &result.postup, &result.postdown)?;
                tunnel::up(&iface_op)
            },
            move |failure| {
                win.toast(failure.as_deref().unwrap_or("Reconnected"));
                win.finish_tunnel_operation();
            },
        );
    }

    fn switch_tunnels(&self, old_iface: String, new_iface: String, p: Profile) -> bool {
        if !self.start_tunnel_operation("Switching…") {
            return false;
        }
        self.flush_routing_without_reapply();

        let profile_name = p.name.clone();
        let win = self.clone();
        self.run_tunnel_operation(
            "Switch",
            move || {
                let _ = tunnel::down(&old_iface);
                let result = build_conf(&p, &new_iface);
                tunnel::install_conf(&new_iface, &result.conf, &result.postup, &result.postdown)?;
                tunnel::up(&new_iface)
            },
            move |failure| {
                let fallback = format!("Switched to {profile_name}");
                win.toast(failure.as_deref().unwrap_or(&fallback));
                win.finish_tunnel_operation();
                if failure.is_none() {
                    (win.inner.on_vpn_change)(profile_name, true);
                }
            },
        );
        true
    }

    fn on_clean_stale(&self) {
        if !self.start_tunnel_operation("Cleaning…") {
            return;
        }
        let win = self.clone();
        self.run_tunnel_operation(
            "Clean",
            tunnel::clean_stale,
            move |failure| {
                match failure {
                    Some(msg) => win.toast(&format!("Clean failed: {msg}")),
                    None => win.toast("Cleaned all stale AWG interfaces & configs"),
                }
                win.finish_tunnel_operation();
            },
        );
    }

    fn on_profile_rename(&self, new_name: String) {
        let Some(idx) = self.inner.selected.get() else {
            return;
        };
        let snapshot = {
            let mut profiles = self.inner.profiles.borrow_mut();
            let Some(p) = profiles.get_mut(idx) else {
                return;
            };
            p.name = new_name;
            profiles.clone()
        };
        if let Err(err) = store::save(&snapshot) {
            log::error("store.save.fail", &[("error", json!(err.to_string()))]);
        }
        self.render_sidebar();
        if let Some(p) = snapshot.get(idx) {
            self.set_header(Some(p));
        }
    }

    #[cfg(test)]
    pub fn demo_set_first_connected(&self) {
        self.inner.demo_lock_status.set(true);
        self.inner
            .cockpit
            .seed_demo_connected(184_549_376, 38_797_312, 14, "1.1.1.1 (Cloudflare)");
        for (i, dot) in self.inner.sidebar_dots.borrow().iter().enumerate() {
            if i == 0 {
                dot.remove_css_class("down");
                dot.add_css_class("up");
            } else {
                dot.remove_css_class("up");
                dot.add_css_class("down");
            }
        }
    }

    #[cfg(test)]
    pub fn demo_set_import_open(&self, open: bool, error: Option<&str>) {
        self.inner.import_revealer.set_transition_duration(0);
        self.inner.import_toggle.set_active(open);
        self.inner.import_revealer.set_reveal_child(open);
        if let Some(msg) = error {
            self.inner.import_error.set_text(msg);
            self.inner.import_error.set_visible(true);
            self.inner.url_entry.add_css_class("error");
        } else {
            self.inner.import_error.set_text("");
            self.inner.import_error.set_visible(false);
            self.inner.url_entry.remove_css_class("error");
        }
    }
}

fn build_main_menu() -> gio::Menu {
    let menu = gio::Menu::new();

    let tools = gio::Menu::new();
    tools.append(Some("Logs"), Some("win.logs"));
    tools.append(Some("Clean stale interfaces"), Some("win.clean-stale"));
    menu.append_section(None, &tools);

    let app = gio::Menu::new();
    app.append(Some("About Amnezia VPN"), Some("win.about"));
    app.append(Some("Quit"), Some("win.quit"));
    menu.append_section(None, &app);

    menu
}
