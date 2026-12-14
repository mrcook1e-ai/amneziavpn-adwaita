mod about;
mod cockpit;
mod details;
mod icons;
mod log_page;
mod logs_dialog;
mod routing;
mod settings_dialog;
mod sparkline;
mod tray;
mod window;
#[cfg(test)]
mod screenshot_capture;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use gtk4 as gtk;
use libadwaita as adw;

use tray::{TrayAction, TrayHandle, TrayProfileItem, TrayState};
use window::MainWindow;

const STYLE_CSS: &str = include_str!("../resources/style.css");

#[derive(Default)]
struct TraySession {
    connect_ts: Option<Instant>,
    prev_bytes: Option<(u64, u64, Instant)>,
    tray_connected: Option<bool>,
    last_profile: String,
    last_profile_count: usize,
    tick_count: u64,
}

fn load_css() {
    icons::register_icons();
    let provider = gtk::CssProvider::new();
    provider.load_from_string(STYLE_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn tray_profile_list(win: &MainWindow) -> Vec<TrayProfileItem> {
    let (_selected, profiles) = win.profiles_snapshot();
    profiles
        .into_iter()
        .enumerate()
        .map(|(idx, p)| {
            let up = win.status_for(&format!("awg{idx}")).up;
            TrayProfileItem {
                idx,
                name: p.name,
                up,
            }
        })
        .collect()
}

fn tray_full_update(
    win: &MainWindow,
    tray_cell: &Rc<RefCell<Option<TrayHandle>>>,
    session_cell: &Rc<RefCell<TraySession>>,
) {
    let tray_ref = tray_cell.borrow();
    let Some(tray) = tray_ref.as_ref() else {
        return;
    };

    let (selected, profiles) = win.profiles_snapshot();
    let profile_items = tray_profile_list(win);
    let profile_count = profiles.len();

    let Some(idx) = selected.filter(|&i| i < profiles.len()) else {
        let mut session = session_cell.borrow_mut();
        session.connect_ts = None;
        session.prev_bytes = None;
        session.tray_connected = Some(false);
        session.last_profile.clear();
        session.last_profile_count = profile_count;
        tray.update(TrayState {
            profiles: profile_items,
            ..Default::default()
        });
        return;
    };

    let profile = &profiles[idx];
    let status = win.status_for(&format!("awg{idx}"));
    let connected = status.up;
    let mut session = session_cell.borrow_mut();

    let (uptime, endpoint, total_rx, total_tx) = if connected {
        let started = *session.connect_ts.get_or_insert_with(Instant::now);
        (
            started.elapsed().as_secs(),
            profile.host_port(),
            status.rx,
            status.tx,
        )
    } else {
        session.connect_ts = None;
        session.prev_bytes = None;
        (0, String::new(), 0, 0)
    };

    session.tray_connected = Some(connected);
    session.last_profile = profile.name.clone();
    session.last_profile_count = profile_count;

    tray.update(TrayState {
        profile: profile.name.clone(),
        connected,
        endpoint,
        uptime,
        total_rx,
        total_tx,
        profiles: profile_items,
    });
}

fn start_tray(
    app: &adw::Application,
    win: &MainWindow,
    tray_cell: &Rc<RefCell<Option<TrayHandle>>>,
    hold_guard: &Rc<RefCell<Option<gio::ApplicationHoldGuard>>>,
    session_cell: &Rc<RefCell<TraySession>>,
) {
    let (tray_tx, tray_rx) = async_channel::unbounded::<TrayAction>();
    let Some(handle) = TrayHandle::start(tray_tx) else {
        return;
    };

    *tray_cell.borrow_mut() = Some(handle);
    *hold_guard.borrow_mut() = Some(app.hold());

    // Close-to-tray when tray service is active
    let tray_close = tray_cell.clone();
    let win_close = win.clone();
    win.window().connect_close_request(move |w| {
        if tray_close.borrow().is_some() {
            w.set_visible(false);
            let win_toast = win_close.clone();
            glib::idle_add_local_once(move || {
                win_toast.toast("Amnezia VPN is running in the background");
            });
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });

    // Seed initial state
    tray_full_update(win, tray_cell, session_cell);

    // 1s stats & state sync tick
    let win_tick = win.clone();
    let tray_tick = tray_cell.clone();
    let session_tick = session_cell.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        if tray_tick.borrow().is_none() {
            return glib::ControlFlow::Break;
        }

        let (selected, profiles) = win_tick.profiles_snapshot();
        let Some(idx) = selected.filter(|&i| i < profiles.len()) else {
            let needs_refresh = {
                let s = session_tick.borrow();
                s.tray_connected != Some(false) || s.last_profile_count != profiles.len()
            };
            if needs_refresh {
                tray_full_update(&win_tick, &tray_tick, &session_tick);
            }
            return glib::ControlFlow::Continue;
        };

        let status = win_tick.status_for(&format!("awg{idx}"));
        let (status_changed, selection_changed) = {
            let s = session_tick.borrow();
            (
                Some(status.up) != s.tray_connected,
                s.last_profile != profiles[idx].name || s.last_profile_count != profiles.len(),
            )
        };

        if status_changed || selection_changed {
            tray_full_update(&win_tick, &tray_tick, &session_tick);
        }

        if !status.up {
            session_tick.borrow_mut().prev_bytes = None;
            return glib::ControlFlow::Continue;
        }

        let now = Instant::now();
        let mut stats_to_send: Option<(f64, f64)> = None;
        let should_refresh_totals = {
            let mut s = session_tick.borrow_mut();
            s.tick_count = s.tick_count.wrapping_add(1);
            if let Some((prx, ptx, pts)) = s.prev_bytes {
                let dt = now.duration_since(pts).as_secs_f64().max(0.001);
                let rx_bps = status.rx.saturating_sub(prx) as f64 / dt;
                let tx_bps = status.tx.saturating_sub(ptx) as f64 / dt;
                stats_to_send = Some((rx_bps, tx_bps));
            }
            s.prev_bytes = Some((status.rx, status.tx, now));
            !status_changed && s.tick_count.is_multiple_of(5)
        };

        if let Some((rx_bps, tx_bps)) = stats_to_send
            && let Some(tray) = tray_tick.borrow().as_ref()
        {
            tray.send_stats(rx_bps, tx_bps);
        }

        if should_refresh_totals {
            tray_full_update(&win_tick, &tray_tick, &session_tick);
        }

        glib::ControlFlow::Continue
    });

    // Handle tray menu / click actions
    let win_act = win.clone();
    let app_act = app.clone();
    let tray_act = tray_cell.clone();
    let hold_act = hold_guard.clone();
    glib::spawn_future_local(async move {
        while let Ok(action) = tray_rx.recv().await {
            match action {
                TrayAction::Open => {
                    win_act.window().present();
                }
                TrayAction::Toggle(target_up) => {
                    let (selected, profiles) = win_act.profiles_snapshot();
                    if let Some(idx) = selected.filter(|&i| i < profiles.len())
                        && win_act.status_for(&format!("awg{idx}")).up != target_up
                    {
                        win_act.toggle_active_vpn();
                    }
                }
                TrayAction::Switch(idx) => {
                    win_act.tray_switch_to(idx);
                }
                TrayAction::Quit => {
                    if let Some(tray) = tray_act.borrow_mut().take() {
                        tray.shutdown();
                    }
                    hold_act.borrow_mut().take();
                    app_act.quit();
                    break;
                }
            }
        }
    });
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("org.amnezia.vpn")
        .build();

    let main_win: Rc<RefCell<Option<MainWindow>>> = Rc::new(RefCell::new(None));
    let tray_cell: Rc<RefCell<Option<TrayHandle>>> = Rc::new(RefCell::new(None));
    let hold_guard: Rc<RefCell<Option<gio::ApplicationHoldGuard>>> = Rc::new(RefCell::new(None));
    let session_cell: Rc<RefCell<TraySession>> = Rc::new(RefCell::new(TraySession::default()));

    let main_win_act = main_win.clone();
    let tray_act = tray_cell.clone();
    let hold_act = hold_guard.clone();
    let session_act = session_cell.clone();

    app.connect_activate(move |app| {
        if let Some(existing) = main_win_act.borrow().as_ref() {
            existing.window().present();
            return;
        }

        load_css();

        let win_ref_for_cb: Rc<RefCell<Option<MainWindow>>> = Rc::new(RefCell::new(None));
        let win_ref_inner = win_ref_for_cb.clone();
        let tray_cb = tray_act.clone();
        let session_cb = session_act.clone();

        let win = MainWindow::new(app, move |_profile, connected| {
            {
                let mut s = session_cb.borrow_mut();
                if connected {
                    s.connect_ts = Some(Instant::now());
                    s.prev_bytes = None;
                } else {
                    s.connect_ts = None;
                    s.prev_bytes = None;
                }
            }
            if let Some(w) = win_ref_inner.borrow().as_ref() {
                tray_full_update(w, &tray_cb, &session_cb);
            }
        });
        *win_ref_for_cb.borrow_mut() = Some(win.clone());

        start_tray(app, &win, &tray_act, &hold_act, &session_act);
        win.window().present();
        *main_win_act.borrow_mut() = Some(win);
    });

    let tray_shutdown = tray_cell.clone();
    let hold_shutdown = hold_guard.clone();
    app.connect_shutdown(move |_| {
        if let Some(tray) = tray_shutdown.borrow_mut().take() {
            tray.shutdown();
        }
        hold_shutdown.borrow_mut().take();
    });

    app.run()
}
