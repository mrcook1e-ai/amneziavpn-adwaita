use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use amneziavpn_adwaita_core::probe::DNS_PRESETS;
use amneziavpn_adwaita_core::{Profile, SplitMode, parse_amnezia_json};
use gtk4 as gtk;
use gtk4::{gio, glib};
use libadwaita as adw;
use libadwaita::prelude::*;

const DEBOUNCE_MS: u64 = 700;

#[derive(Clone)]
pub struct RoutingPage {
    page: adw::PreferencesPage,
    dns1: adw::EntryRow,
    dns2: adw::EntryRow,
    ip_list: gtk::TextView,
    list_grp: adw::PreferencesGroup,
    mode_buttons: HashMap<SplitModeKey, gtk::CheckButton>,
    kill_switch: adw::SwitchRow,
    on_change: Rc<dyn Fn(Profile)>,
    state: Rc<RefCell<RoutingState>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum SplitModeKey {
    All,
    Whitelist,
    Blacklist,
}

impl From<SplitMode> for SplitModeKey {
    fn from(mode: SplitMode) -> Self {
        match mode {
            SplitMode::All => Self::All,
            SplitMode::Whitelist => Self::Whitelist,
            SplitMode::Blacklist => Self::Blacklist,
        }
    }
}

impl From<SplitModeKey> for SplitMode {
    fn from(key: SplitModeKey) -> Self {
        match key {
            SplitModeKey::All => Self::All,
            SplitModeKey::Whitelist => Self::Whitelist,
            SplitModeKey::Blacklist => Self::Blacklist,
        }
    }
}

struct RoutingState {
    profile: Option<Profile>,
    save_id: Option<glib::SourceId>,
    loading: bool,
}

impl RoutingPage {
    pub fn new<F>(on_change: F) -> Self
    where
        F: Fn(Profile) + 'static,
    {
        let page = adw::PreferencesPage::builder()
            .title("Routing")
            .icon_name("amz-route-symbolic")
            .build();

        let state = Rc::new(RefCell::new(RoutingState {
            profile: None,
            save_id: None,
            loading: false,
        }));
        let on_change: Rc<dyn Fn(Profile)> = Rc::new(on_change);

        // ── DNS section + compact preset chip strip ──────────────────
        let dns_grp = adw::PreferencesGroup::builder()
            .title("DNS")
            .description(
                "Custom resolvers used inside the tunnel. Leave blank to use the server's DNS.",
            )
            .build();

        let dns1 = adw::EntryRow::builder()
            .title("Primary DNS")
            .input_hints(gtk::InputHints::NO_SPELLCHECK)
            .build();
        let dns2 = adw::EntryRow::builder()
            .title("Secondary DNS")
            .input_hints(gtk::InputHints::NO_SPELLCHECK)
            .build();
        dns_grp.add(&dns1);
        dns_grp.add(&dns2);

        // Compact single-row pill presets right under the DNS entries
        let preset_box = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(6)
            .max_children_per_line(6)
            .homogeneous(false)
            .margin_top(10)
            .build();

        for &(label, d1, d2) in DNS_PRESETS {
            let short_label = if label.starts_with("From tunnel") {
                "VPN DNS"
            } else {
                label
            };
            let tip = [d1, d2]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let btn = gtk::Button::builder()
                .label(short_label)
                .tooltip_text(&tip)
                .css_classes(["amz-preset-chip"])
                .build();
            let dns1_ref = dns1.clone();
            let dns2_ref = dns2.clone();
            btn.connect_clicked(move |_| {
                dns1_ref.set_text(d1);
                dns2_ref.set_text(d2);
            });
            preset_box.append(&btn);
        }
        dns_grp.add(&preset_box);

        // ── Split mode section ───────────────────────────────────────
        let mode_grp = adw::PreferencesGroup::builder()
            .title("Split tunneling")
            .description("Choose which traffic goes through the VPN")
            .build();
        let modes = [
            (
                SplitModeKey::All,
                "Full tunnel",
                "All traffic goes through VPN — simplest, no exceptions",
            ),
            (
                SplitModeKey::Whitelist,
                "Whitelist — listed IPs via VPN",
                "Only the networks below use VPN; everything else goes direct",
            ),
            (
                SplitModeKey::Blacklist,
                "Blacklist — listed IPs direct",
                "All traffic through VPN except the networks below",
            ),
        ];

        let mut mode_buttons = HashMap::new();
        let mut first_cb: Option<gtk::CheckButton> = None;
        for (mode_key, label, subtitle) in modes {
            let row = adw::ActionRow::builder()
                .title(label)
                .subtitle(subtitle)
                .build();
            let cb = gtk::CheckButton::builder()
                .valign(gtk::Align::Center)
                .build();
            if let Some(ref first) = first_cb {
                cb.set_group(Some(first));
            } else {
                first_cb = Some(cb.clone());
            }
            row.add_prefix(&cb);
            row.set_activatable_widget(Some(&cb));
            mode_grp.add(&row);
            mode_buttons.insert(mode_key, cb);
        }

        // ── Kill switch section (immediately visible without scrolling) ─
        let ks_grp = adw::PreferencesGroup::builder()
            .title("Protection")
            .build();
        let kill_switch = adw::SwitchRow::builder()
            .title("Kill switch")
            .subtitle(
                "Block non-VPN outbound traffic via iptables while connected (LAN stays accessible)",
            )
            .build();
        ks_grp.add(&kill_switch);

        // ── IP / CIDR list section (hidden in Full tunnel mode) ──────
        let list_grp = adw::PreferencesGroup::builder()
            .title("IP / CIDR list")
            .description(
                "One address or network per line (e.g. 192.168.1.0/24). Lines starting with # are comments.",
            )
            .build();

        let header_actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .valign(gtk::Align::Center)
            .build();
        let import_btn = gtk::Button::builder()
            .icon_name("amz-file-import-symbolic")
            .tooltip_text("Import .txt / .json list")
            .css_classes(["flat"])
            .build();
        let clear_btn = gtk::Button::builder()
            .icon_name("amz-trash-symbolic")
            .tooltip_text("Clear IP list")
            .css_classes(["flat", "destructive-action"])
            .build();
        header_actions.append(&import_btn);
        header_actions.append(&clear_btn);
        list_grp.set_header_suffix(Some(&header_actions));

        let ip_list = gtk::TextView::builder()
            .monospace(true)
            .top_margin(10)
            .bottom_margin(10)
            .left_margin(12)
            .right_margin(12)
            .wrap_mode(gtk::WrapMode::None)
            .build();

        let sw = gtk::ScrolledWindow::builder()
            .child(&ip_list)
            .min_content_height(180)
            .vexpand(true)
            .css_classes(["card"])
            .build();
        list_grp.add(&sw);

        page.add(&dns_grp);
        page.add(&mode_grp);
        page.add(&ks_grp);
        page.add(&list_grp);

        let routing = Self {
            page,
            dns1,
            dns2,
            ip_list,
            list_grp,
            mode_buttons,
            kill_switch,
            on_change,
            state,
        };

        routing.connect_signals(&import_btn, &clear_btn);
        routing
    }

    fn connect_signals(&self, import_btn: &gtk::Button, clear_btn: &gtk::Button) {
        {
            let this = self.clone();
            self.dns1.connect_changed(move |_| this.schedule_save());
        }
        {
            let this = self.clone();
            self.dns2.connect_changed(move |_| this.schedule_save());
        }
        {
            let this = self.clone();
            self.ip_list
                .buffer()
                .connect_changed(move |_| this.schedule_save());
        }

        for (&mode_key, btn) in &self.mode_buttons {
            let this = self.clone();
            btn.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                this.list_grp.set_visible(mode_key != SplitModeKey::All);
                {
                    let mut st = this.state.borrow_mut();
                    if st.loading {
                        return;
                    }
                    let Some(ref mut p) = st.profile else {
                        return;
                    };
                    p.split_mode = SplitMode::from(mode_key);
                }
                this.immediate_save();
            });
        }

        {
            let this = self.clone();
            self.kill_switch.connect_active_notify(move |sw| {
                {
                    let mut st = this.state.borrow_mut();
                    if st.loading {
                        return;
                    }
                    let Some(ref mut p) = st.profile else {
                        return;
                    };
                    p.kill_switch = sw.is_active();
                }
                this.immediate_save();
            });
        }

        {
            let buf = self.ip_list.buffer();
            clear_btn.connect_clicked(move |_| {
                buf.set_text("");
            });
        }

        {
            let page_ref = self.page.clone();
            let buf = self.ip_list.buffer();
            import_btn.connect_clicked(move |_| {
                let chooser = gtk::FileDialog::builder().title("Import IP list").build();
                let flt = gtk::FileFilter::new();
                flt.set_name(Some("IP list files"));
                flt.add_pattern("*.txt");
                flt.add_pattern("*.json");
                flt.add_pattern("*.list");
                flt.add_mime_type("text/plain");
                flt.add_mime_type("application/json");

                let flt_store = gio::ListStore::new::<gtk::FileFilter>();
                flt_store.append(&flt);
                chooser.set_filters(Some(&flt_store));
                chooser.set_default_filter(Some(&flt));

                let parent = page_ref
                    .root()
                    .and_then(|r| r.downcast::<gtk::Window>().ok());
                let buf_ref = buf.clone();
                chooser.open(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                    let Ok(file) = res else {
                        return;
                    };
                    let buf_inner = buf_ref.clone();
                    file.load_contents_async(gio::Cancellable::NONE, move |load_res| {
                        let Ok((bytes, _etag)) = load_res else {
                            return;
                        };
                        let raw = String::from_utf8_lossy(&bytes);
                        let text =
                            parse_amnezia_json(&raw).unwrap_or_else(|| raw.into_owned());
                        buf_inner.set_text(text.trim());
                    });
                });
            });
        }
    }

    pub fn page(&self) -> &adw::PreferencesPage {
        &self.page
    }

    pub fn set_profile(&self, profile: &Profile) {
        {
            let mut st = self.state.borrow_mut();
            st.loading = true;
            st.profile = Some(profile.clone());
            if let Some(id) = st.save_id.take() {
                id.remove();
            }
        }

        self.dns1.set_text(&profile.dns[0]);
        self.dns2.set_text(&profile.dns[1]);
        // Set IP list BEFORE radio buttons — mode toggle would otherwise
        // fire immediate_save() and read the stale (previous profile) buffer.
        self.ip_list.buffer().set_text(&profile.split_list);

        let target_mode = SplitModeKey::from(profile.split_mode);
        for (&mode_key, btn) in &self.mode_buttons {
            btn.set_active(mode_key == target_mode);
        }
        self.list_grp.set_visible(target_mode != SplitModeKey::All);
        self.kill_switch.set_active(profile.kill_switch);

        self.state.borrow_mut().loading = false;
    }

    /// Commit a scheduled edit immediately before it is consumed by tunnel setup or dialog close.
    pub fn flush_pending(&self) {
        let pending = self.state.borrow_mut().save_id.take();
        if let Some(id) = pending {
            id.remove();
            self.do_save();
        }
    }

    fn schedule_save(&self) {
        {
            let mut st = self.state.borrow_mut();
            if st.loading {
                return;
            }
            if let Some(id) = st.save_id.take() {
                id.remove();
            }
        }
        let this = self.clone();
        let id = glib::timeout_add_local_once(Duration::from_millis(DEBOUNCE_MS), move || {
            this.state.borrow_mut().save_id = None;
            this.do_save();
        });
        self.state.borrow_mut().save_id = Some(id);
    }

    fn immediate_save(&self) {
        if let Some(id) = self.state.borrow_mut().save_id.take() {
            id.remove();
        }
        self.do_save();
    }

    fn do_save(&self) {
        let dns1 = self.dns1.text().trim().to_string();
        let dns2 = self.dns2.text().trim().to_string();
        let buf = self.ip_list.buffer();
        let split_list = buf
            .text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string();

        let updated = {
            let mut st = self.state.borrow_mut();
            let Some(ref mut profile) = st.profile else {
                return;
            };
            profile.dns = [dns1, dns2];
            profile.split_list = split_list;
            profile.clone()
        };

        (self.on_change)(updated);
    }
}
