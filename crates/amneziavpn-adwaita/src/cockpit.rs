use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use amneziavpn_adwaita_core::{
    Profile, TunnelStatus, awg_version_label, parse_conf_fields, probe,
};
use gtk4 as gtk;
use gtk4::{glib, pango};
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::sparkline::Sparkline;

#[derive(Clone)]
struct Tile {
    root: gtk::Box,
    value: gtk::Label,
    unit: gtk::Label,
}

impl Tile {
    fn new(label: &str, icon_name: &str) -> Self {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .build();
        root.add_css_class("card");
        root.add_css_class("amz-tile");

        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        let icon = gtk::Image::builder()
            .icon_name(icon_name)
            .pixel_size(14)
            .css_classes(["amz-tile-icon"])
            .build();
        let lbl = gtk::Label::builder().label(label).xalign(0.0).build();
        lbl.add_css_class("amz-tile-label");
        header.append(&icon);
        header.append(&lbl);
        root.append(&header);

        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk::Align::BaselineFill)
            .build();

        let value = gtk::Label::builder()
            .label("—")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        value.add_css_class("amz-tile-value");

        let unit = gtk::Label::builder()
            .label("")
            .xalign(0.0)
            .valign(gtk::Align::End)
            .build();
        unit.add_css_class("amz-tile-unit");

        row.append(&value);
        row.append(&unit);
        root.append(&row);

        Self { root, value, unit }
    }

    fn set(&self, value: &str, unit: &str) {
        self.value.set_label(value);
        self.unit.set_label(unit);
    }
}

struct CockpitState {
    profile: Option<Profile>,
    iface: String,
    on_toggle: Option<Rc<dyn Fn(bool)>>,
    on_open_settings: Option<Rc<dyn Fn()>>,
    poll_id: Option<glib::SourceId>,
    prev_bytes: Option<(u64, u64, Instant)>,
    connected_since: Option<Instant>,
    is_busy: bool,
    was_up: bool,
    status: TunnelStatus,
    client_ip: String,
    dns_tick_counter: u32,
    probe_in_flight: bool,
    generation: u64,
}

#[derive(Clone)]
pub struct Cockpit {
    root: gtk::Box,
    w_status_pill: gtk::Box,
    w_status_dot: gtk::Box,
    w_spinner: gtk::Spinner,
    w_status: gtk::Label,
    w_uptime: gtk::Label,
    w_subtitle: gtk::Label,
    w_proto_lbl: gtk::Label,
    w_routing_lbl: gtk::Label,
    w_ks_btn: gtk::Button,
    w_ks_icon: gtk::Image,
    w_ks_lbl: gtk::Label,
    w_pill: gtk::Button,
    t_rx: Tile,
    t_tx: Tile,
    t_hs: Tile,
    t_dns: Tile,
    w_rate_rx: gtk::Label,
    w_rate_tx: gtk::Label,
    w_peak: gtk::Label,
    spark: Sparkline,
    state: Rc<RefCell<CockpitState>>,
}

impl Default for Cockpit {
    fn default() -> Self {
        Self::new()
    }
}

impl Cockpit {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);

        let clamp = adw::Clamp::builder()
            .maximum_size(700)
            .tightening_threshold(560)
            .build();

        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(20)
            .margin_bottom(24)
            .margin_start(16)
            .margin_end(16)
            .build();

        // ── Hero card ────────────────────────────────────────────────
        let hero = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(16)
            .valign(gtk::Align::Center)
            .build();
        hero.add_css_class("card");
        hero.add_css_class("amz-hero");

        let left = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .build();

        // Top status line: pill (dot/spinner + label) + session uptime
        let status_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();

        let w_status_pill = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(7)
            .valign(gtk::Align::Center)
            .css_classes(["amz-status-pill"])
            .build();

        let w_status_dot = gtk::Box::builder()
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .css_classes(["amz-dot", "down"])
            .build();

        let w_spinner = gtk::Spinner::builder().visible(false).build();

        let w_status = gtk::Label::builder()
            .label("Disconnected")
            .xalign(0.0)
            .css_classes(["amz-status", "down"])
            .build();

        w_status_pill.append(&w_status_dot);
        w_status_pill.append(&w_spinner);
        w_status_pill.append(&w_status);

        let w_uptime = gtk::Label::builder()
            .label("")
            .xalign(0.0)
            .visible(false)
            .css_classes(["amz-uptime", "monospace"])
            .build();

        status_row.append(&w_status_pill);
        status_row.append(&w_uptime);

        // Primary detail line: tunnel IP when connected, endpoint when offline
        let w_subtitle = gtk::Label::builder()
            .label("")
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .margin_top(4)
            .css_classes(["heading", "monospace"])
            .build();

        // Interactive status chips row (Protocol, Routing, Kill Switch)
        let chips = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_top(6)
            .build();

        // Protocol chip (static)
        let proto_chip = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(5)
            .valign(gtk::Align::Center)
            .css_classes(["amz-chip"])
            .build();
        let proto_icon = gtk::Image::builder()
            .icon_name("amz-lock-symbolic")
            .pixel_size(13)
            .build();
        let w_proto_lbl = gtk::Label::builder().label("AWG").build();
        proto_chip.append(&proto_icon);
        proto_chip.append(&w_proto_lbl);

        // Routing chip button (opens Server settings)
        let routing_inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(5)
            .valign(gtk::Align::Center)
            .build();
        routing_inner.append(
            &gtk::Image::builder()
                .icon_name("amz-route-symbolic")
                .pixel_size(13)
                .build(),
        );
        let w_routing_lbl = gtk::Label::builder().label("Full tunnel").build();
        routing_inner.append(&w_routing_lbl);
        let routing_btn = gtk::Button::builder()
            .child(&routing_inner)
            .css_classes(["flat", "amz-chip"])
            .tooltip_text("Configure routing & DNS")
            .build();

        // Kill switch chip button (opens Server settings)
        let ks_inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(5)
            .valign(gtk::Align::Center)
            .build();
        let w_ks_icon = gtk::Image::builder()
            .icon_name("amz-shield-symbolic")
            .pixel_size(13)
            .build();
        let w_ks_lbl = gtk::Label::builder().label("Kill Switch off").build();
        ks_inner.append(&w_ks_icon);
        ks_inner.append(&w_ks_lbl);
        let w_ks_btn = gtk::Button::builder()
            .child(&ks_inner)
            .css_classes(["flat", "amz-chip"])
            .tooltip_text("Configure kill switch")
            .build();

        chips.append(&proto_chip);
        chips.append(&routing_btn);
        chips.append(&w_ks_btn);

        left.append(&status_row);
        left.append(&w_subtitle);
        left.append(&chips);

        let right = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .build();

        let w_pill = gtk::Button::builder()
            .label("Connect")
            .css_classes(["pill", "suggested-action"])
            .build();
        right.append(&w_pill);

        hero.append(&left);
        hero.append(&right);

        // ── 2x2 Homogeneous Metric Grid ──────────────────────────────
        let grid = gtk::Grid::builder()
            .column_spacing(10)
            .row_spacing(10)
            .column_homogeneous(true)
            .row_homogeneous(true)
            .build();

        let t_rx = Tile::new("Received", "amz-arrow-down-symbolic");
        let t_tx = Tile::new("Sent", "amz-arrow-up-symbolic");
        let t_hs = Tile::new("Handshake", "amz-clock-symbolic");
        let t_dns = Tile::new("DNS resolver", "amz-world-symbolic");

        grid.attach(&t_rx.root, 0, 0, 1, 1);
        grid.attach(&t_tx.root, 1, 0, 1, 1);
        grid.attach(&t_hs.root, 0, 1, 1, 1);
        grid.attach(&t_dns.root, 1, 1, 1, 1);

        // ── Traffic Chart Card ───────────────────────────────────────
        let chart_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .css_classes(["card", "amz-chart-card"])
            .build();

        let chart_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .valign(gtk::Align::Center)
            .build();

        let chart_title_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        chart_title_box.append(
            &gtk::Image::builder()
                .icon_name("amz-activity-symbolic")
                .pixel_size(15)
                .css_classes(["amz-tile-icon"])
                .build(),
        );
        chart_title_box.append(
            &gtk::Label::builder()
                .label("Live traffic")
                .xalign(0.0)
                .css_classes(["amz-chart-title"])
                .build(),
        );

        let w_rate_rx = gtk::Label::builder()
            .label("")
            .visible(false)
            .css_classes(["amz-rate-rx"])
            .build();
        let w_rate_tx = gtk::Label::builder()
            .label("")
            .visible(false)
            .css_classes(["amz-rate-tx"])
            .build();
        let w_peak = gtk::Label::builder()
            .label("")
            .visible(false)
            .css_classes(["amz-chart-peak"])
            .build();

        chart_header.append(&chart_title_box);
        chart_header.append(&w_rate_rx);
        chart_header.append(&w_rate_tx);
        chart_header.append(&w_peak);

        let spark = Sparkline::new(60);
        chart_card.append(&chart_header);
        chart_card.append(spark.widget());

        inner.append(&hero);
        inner.append(&grid);
        inner.append(&chart_card);
        clamp.set_child(Some(&inner));
        root.append(&clamp);

        let state = Rc::new(RefCell::new(CockpitState {
            profile: None,
            iface: String::new(),
            on_toggle: None,
            on_open_settings: None,
            poll_id: None,
            prev_bytes: None,
            connected_since: None,
            is_busy: false,
            was_up: false,
            status: TunnelStatus::default(),
            client_ip: String::new(),
            dns_tick_counter: 0,
            probe_in_flight: false,
            generation: 0,
        }));

        let cockpit = Self {
            root,
            w_status_pill,
            w_status_dot,
            w_spinner,
            w_status,
            w_uptime,
            w_subtitle,
            w_proto_lbl,
            w_routing_lbl,
            w_ks_btn,
            w_ks_icon,
            w_ks_lbl,
            w_pill,
            t_rx,
            t_tx,
            t_hs,
            t_dns,
            w_rate_rx,
            w_rate_tx,
            w_peak,
            spark,
            state,
        };

        {
            let this = cockpit.clone();
            cockpit.w_pill.connect_clicked(move |_| {
                this.trigger_toggle();
            });
        }

        {
            let st_ref = Rc::clone(&cockpit.state);
            routing_btn.connect_clicked(move |_| {
                let cb = st_ref.borrow().on_open_settings.clone();
                if let Some(cb) = cb {
                    cb();
                }
            });
        }

        {
            let st_ref = Rc::clone(&cockpit.state);
            cockpit.w_ks_btn.connect_clicked(move |_| {
                let cb = st_ref.borrow().on_open_settings.clone();
                if let Some(cb) = cb {
                    cb();
                }
            });
        }

        {
            let this = cockpit.clone();
            cockpit.root.connect_unrealize(move |_| {
                this.stop_polling();
            });
        }

        cockpit.schedule_poll();
        cockpit
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn set_on_open_settings<F>(&self, cb: F)
    where
        F: Fn() + 'static,
    {
        self.state.borrow_mut().on_open_settings = Some(Rc::new(cb));
    }

    pub fn set_profile<F>(&self, profile: &Profile, iface: &str, on_toggle: F)
    where
        F: Fn(bool) + 'static,
    {
        let client_ip = extract_client_ipv4(&profile.conf);
        {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st.profile = Some(profile.clone());
            st.iface = iface.to_string();
            st.on_toggle = Some(Rc::new(on_toggle));
            st.prev_bytes = None;
            st.connected_since = None;
            st.was_up = false;
            st.dns_tick_counter = 0;
            st.probe_in_flight = false;
            st.client_ip = client_ip;
        }
        self.spark.clear();
        self.w_rate_rx.set_visible(false);
        self.w_rate_tx.set_visible(false);
        self.w_peak.set_visible(false);
        self.w_proto_lbl.set_label(awg_version_label(&profile.conf));
        self.refresh_state();
    }

    /// Refresh profile-derived hero chips without resetting live traffic history or uptime.
    pub fn update_profile_metadata(&self, profile: &Profile) {
        self.state.borrow_mut().profile = Some(profile.clone());
        self.w_proto_lbl.set_label(awg_version_label(&profile.conf));
        self.refresh_state();
    }

    /// Apply a MainWindow-owned cached tunnel snapshot on the GTK thread.
    pub fn set_status(&self, status: TunnelStatus) {
        {
            let mut st = self.state.borrow_mut();
            if status.up && !st.was_up {
                st.connected_since = Some(Instant::now());
            } else if !status.up {
                st.connected_since = None;
                st.prev_bytes = None;
            }
            st.was_up = status.up;
            st.status = status;
        }
        self.refresh_state();
    }

    /// Render an operation as busy until MainWindow delivers completion.
    pub fn start_busy(&self, message: &str) {
        self.w_status_pill.remove_css_class("up");
        self.w_status_pill.add_css_class("busy");
        self.w_status_dot.set_visible(false);
        self.w_spinner.set_visible(true);
        self.w_spinner.start();
        self.w_status.remove_css_class("up");
        self.w_status.remove_css_class("down");
        self.w_status.add_css_class("busy");
        self.w_status.set_label(message);
        self.w_pill.set_sensitive(false);
        self.state.borrow_mut().is_busy = true;
    }

    /// Called by MainWindow after a connect/disconnect operation completes.
    pub fn finish_busy(&self) {
        self.state.borrow_mut().is_busy = false;
        self.refresh_state();
    }

    pub fn trigger_toggle(&self) {
        let (cb, next_up) = {
            let st = self.state.borrow();
            if st.profile.is_none() {
                return;
            }
            (st.on_toggle.clone(), !st.status.up)
        };
        if let Some(cb) = cb {
            cb(next_up);
        }
    }

    fn poll_interval_ms(&self) -> u64 {
        let st = self.state.borrow();
        if st.profile.is_none() || st.iface.is_empty() || !st.status.up {
            return 3000;
        }
        let is_visible = self
            .root
            .root()
            .and_then(|r| r.downcast::<gtk::Window>().ok())
            .is_some_and(|win| win.is_active());
        if is_visible { 1000 } else { 3000 }
    }

    fn schedule_poll(&self) {
        self.stop_polling();
        let interval = self.poll_interval_ms();
        let this = self.clone();
        let id = glib::timeout_add_local_once(Duration::from_millis(interval), move || {
            this.state.borrow_mut().poll_id = None;
            this.tick();
        });
        self.state.borrow_mut().poll_id = Some(id);
    }

    fn stop_polling(&self) {
        if let Some(id) = self.state.borrow_mut().poll_id.take() {
            id.remove();
        }
    }

    fn tick(&self) {
        if self.state.borrow().profile.is_some() {
            self.refresh_state();
            self.refresh_traffic();
        }
        self.schedule_poll();
    }

    fn refresh_state(&self) {
        let (profile, is_busy, up, client_ip, connected_since) = {
            let st = self.state.borrow();
            (
                st.profile.clone(),
                st.is_busy,
                st.status.up,
                st.client_ip.clone(),
                st.connected_since,
            )
        };

        let Some(profile) = profile else {
            return;
        };

        // Update routing & kill switch chips even while busy
        let mode_label = match profile.split_mode {
            amneziavpn_adwaita_core::SplitMode::All => "Full tunnel",
            amneziavpn_adwaita_core::SplitMode::Whitelist => "Whitelist",
            amneziavpn_adwaita_core::SplitMode::Blacklist => "Blacklist",
        };
        self.w_routing_lbl.set_label(mode_label);

        if profile.kill_switch {
            self.w_ks_icon
                .set_icon_name(Some("amz-shield-check-symbolic"));
            self.w_ks_lbl.set_label("Kill Switch");
            self.w_ks_btn.add_css_class("active");
        } else {
            self.w_ks_icon.set_icon_name(Some("amz-shield-symbolic"));
            self.w_ks_lbl.set_label("Kill Switch off");
            self.w_ks_btn.remove_css_class("active");
        }

        if is_busy {
            return;
        }

        self.w_spinner.stop();
        self.w_spinner.set_visible(false);
        self.w_status_dot.set_visible(true);
        self.w_pill.set_sensitive(true);

        if up {
            self.w_status_pill.remove_css_class("busy");
            self.w_status_pill.add_css_class("up");
            self.w_status_dot.remove_css_class("down");
            self.w_status_dot.remove_css_class("busy");
            self.w_status_dot.add_css_class("up");
            self.w_status.remove_css_class("down");
            self.w_status.remove_css_class("busy");
            self.w_status.add_css_class("up");
            self.w_status.set_label("Connected");

            if let Some(since) = connected_since {
                self.w_uptime.set_label(&fmt_uptime(since.elapsed().as_secs()));
                self.w_uptime.set_visible(true);
            } else {
                self.w_uptime.set_visible(false);
            }

            if !client_ip.is_empty() {
                self.w_subtitle
                    .set_label(&format!("Tunnel IP  {client_ip}"));
            } else {
                self.w_subtitle.set_label(&profile.host_port());
            }

            self.w_pill.remove_css_class("suggested-action");
            self.w_pill.set_label("Disconnect");
        } else {
            self.w_status_pill.remove_css_class("up");
            self.w_status_pill.remove_css_class("busy");
            self.w_status_dot.remove_css_class("up");
            self.w_status_dot.remove_css_class("busy");
            self.w_status_dot.add_css_class("down");
            self.w_status.remove_css_class("up");
            self.w_status.remove_css_class("busy");
            self.w_status.add_css_class("down");
            self.w_status.set_label("Disconnected");
            self.w_uptime.set_visible(false);

            self.w_subtitle.set_label(&profile.host_port());

            self.w_pill.add_css_class("suggested-action");
            self.w_pill.set_label("Connect");

            self.t_rx.set("—", "");
            self.t_tx.set("—", "");
            self.t_hs.set("—", "");
            self.t_dns.set("—", "");
            self.w_rate_rx.set_visible(false);
            self.w_rate_tx.set_visible(false);
            self.w_peak.set_visible(false);
            self.spark.clear();
        }
    }

    fn refresh_traffic(&self) {
        let (iface, status, prev_bytes, should_probe_dns, probe_in_flight, generation) = {
            let mut st = self.state.borrow_mut();
            if st.iface.is_empty() || !st.status.up {
                return;
            }
            st.dns_tick_counter += 1;
            let probe_dns = st.dns_tick_counter >= 5;
            if probe_dns {
                st.dns_tick_counter = 0;
            }
            let in_flight = st.probe_in_flight;
            if !in_flight {
                st.probe_in_flight = true;
            }
            (
                st.iface.clone(),
                st.status,
                st.prev_bytes,
                probe_dns,
                in_flight,
                st.generation,
            )
        };

        let now = Instant::now();
        let rx_total = status.rx;
        let tx_total = status.tx;

        if let Some((prx, ptx, pts)) = prev_bytes {
            let dt = now.duration_since(pts).as_secs_f64().max(0.001);
            let rx_bps = (rx_total.saturating_sub(prx) as f64) / dt;
            let tx_bps = (tx_total.saturating_sub(ptx) as f64) / dt;
            self.spark.push(rx_bps, tx_bps);
            self.update_rate_labels(rx_bps, tx_bps);
        }

        self.state.borrow_mut().prev_bytes = Some((rx_total, tx_total, now));

        let (rxv, rxu) = human_bytes(rx_total as f64);
        let (txv, txu) = human_bytes(tx_total as f64);
        self.t_rx.set(&rxv, rxu);
        self.t_tx.set(&txv, txu);

        if probe_in_flight {
            return;
        }

        let (tx, rx) = async_channel::bounded::<(Option<u64>, Option<Option<String>>)>(1);
        std::thread::spawn(move || {
            let hs = probe::handshake_age(&iface);
            let dns = if should_probe_dns {
                Some(probe::resolvectl_dns(&iface))
            } else {
                None
            };
            let _ = tx.send_blocking((hs, dns));
        });

        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((hs, dns_update)) = rx.recv().await {
                let valid = {
                    let mut st = this.state.borrow_mut();
                    st.probe_in_flight = false;
                    st.generation == generation && st.status.up
                };
                if !valid {
                    return;
                }
                match hs {
                    None => this.t_hs.set("—", ""),
                    Some(age) if age < 60 => this.t_hs.set(&age.to_string(), "s ago"),
                    Some(age) => this.t_hs.set(&(age / 60).to_string(), "m ago"),
                }
                if let Some(dns) = dns_update {
                    this.t_dns.set(dns.as_deref().unwrap_or("—"), "");
                }
            } else {
                this.state.borrow_mut().probe_in_flight = false;
            }
        });
    }

    fn update_rate_labels(&self, rx_bps: f64, tx_bps: f64) {
        self.w_rate_rx
            .set_label(&format!("↓ {}", fmt_speed(rx_bps)));
        self.w_rate_tx
            .set_label(&format!("↑ {}", fmt_speed(tx_bps)));
        self.w_rate_rx.set_visible(true);
        self.w_rate_tx.set_visible(true);

        let peak = self.spark.peak_bps();
        if peak > 0.0 {
            self.w_peak
                .set_label(&format!("Peak {}", fmt_speed(peak)));
            self.w_peak.set_visible(true);
        }
    }

    #[cfg(test)]
    pub fn seed_demo_connected(&self, rx: u64, tx: u64, hs_secs: u64, dns: &str) {
        {
            let mut st = self.state.borrow_mut();
            st.status = TunnelStatus { up: true, rx, tx };
            st.was_up = true;
            st.connected_since = Some(Instant::now() - Duration::from_secs(872));
        }
        self.refresh_state();
        let (rxv, rxu) = human_bytes(rx as f64);
        let (txv, txu) = human_bytes(tx as f64);
        self.t_rx.set(&rxv, rxu);
        self.t_tx.set(&txv, txu);
        self.t_hs.set(&hs_secs.to_string(), "s ago");
        self.t_dns.set(dns, "");
        self.spark.clear();
        let mut last_rx = 0.0;
        let mut last_tx = 0.0;
        for i in 0..56 {
            let phase = i as f64 * 0.22;
            let rx_bps =
                220_000.0 + (phase.sin() + 1.0) * 340_000.0 + ((i % 5) as f64) * 28_000.0;
            let tx_bps = 55_000.0 + ((phase * 0.65).cos() + 1.0) * 85_000.0;
            self.spark.push(rx_bps, tx_bps);
            last_rx = rx_bps;
            last_tx = tx_bps;
        }
        self.update_rate_labels(last_rx, last_tx);
    }
}

fn human_bytes(mut n: f64) -> (String, &'static str) {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    for &unit in &UNITS {
        if n < 1024.0 || unit == "TiB" {
            let val = if unit == "B" {
                format!("{}", n.max(0.0) as u64)
            } else {
                format!("{n:.1}")
            };
            return (val, unit);
        }
        n /= 1024.0;
    }
    (format!("{n:.1}"), "TiB")
}

fn fmt_speed(bps: f64) -> String {
    if bps < 1024.0 {
        format!("{bps:.0} B/s")
    } else if bps < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bps / 1024.0)
    } else {
        format!("{:.2} MB/s", bps / (1024.0 * 1024.0))
    }
}

fn fmt_uptime(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    }
}

fn extract_client_ipv4(conf: &str) -> String {
    let fields = parse_conf_fields(conf);
    let Some(addr) = fields.get("Interface.Address") else {
        return String::new();
    };
    addr.split(',')
        .map(str::trim)
        .find(|part| part.contains('.'))
        .and_then(|part| part.split('/').next())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_bytes_formats_expected_units() {
        assert_eq!(human_bytes(0.0), ("0".to_string(), "B"));
        assert_eq!(human_bytes(512.0), ("512".to_string(), "B"));
        assert_eq!(human_bytes(2048.0), ("2.0".to_string(), "KiB"));
        assert_eq!(
            human_bytes(1024.0 * 1024.0 * 1.5),
            ("1.5".to_string(), "MiB")
        );
    }

    #[test]
    fn extract_client_ipv4_prefers_first_v4_without_prefix() {
        let conf = "[Interface]\nAddress = fd00::2/64, 10.8.0.2/32, 10.8.0.3/32\n";
        assert_eq!(extract_client_ipv4(conf), "10.8.0.2");
        assert_eq!(
            extract_client_ipv4("[Interface]\nAddress = fd00::2/64\n"),
            ""
        );
    }
}
