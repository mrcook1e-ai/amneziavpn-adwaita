use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use amneziavpn_adwaita_core::{Profile, awg_version_label, parse_conf_fields};
use gtk4 as gtk;
use gtk4::glib;
use libadwaita as adw;
use libadwaita::prelude::*;

const SECRET_MASK: &str = "••••••••••••••••";

const IFACE_FIELDS: &[(&str, &str)] = &[
    ("Interface.Address", "Client address"),
    ("Interface.PrivateKey", "Private key"),
    ("Interface.DNS", "DNS"),
    ("Interface.MTU", "MTU"),
];

// AmneziaWG obfuscation parameters across 1.0 / 1.5 / 2.0 / 3.1.
// J1-J3 and ITime are deliberately absent (removed 1.5-beta fields).
const OBFUSCATION_FIELDS: &[(&str, &str)] = &[
    ("Interface.Jc", "Jc — junk count"),
    ("Interface.Jmin", "Jmin"),
    ("Interface.Jmax", "Jmax"),
    ("Interface.S1", "S1"),
    ("Interface.S2", "S2"),
    ("Interface.H1", "H1"),
    ("Interface.H2", "H2"),
    ("Interface.H3", "H3"),
    ("Interface.H4", "H4"),
    ("Interface.S3", "S3"),
    ("Interface.S4", "S4"),
    ("Interface.I1", "I1 — CPS init"),
    ("Interface.I2", "I2"),
    ("Interface.I3", "I3"),
    ("Interface.I4", "I4"),
    ("Interface.I5", "I5"),
    ("Interface.HeaderProtectionKey", "Header protection key"),
    ("Interface.ContentPaddingAddition", "ContentPaddingAddition"),
    ("Interface.RekeyAfterTime", "RekeyAfterTime"),
    ("Interface.RekeyTimeout", "RekeyTimeout"),
    ("Interface.RejectAfterTime", "RejectAfterTime"),
    ("Interface.KeepaliveTimeout", "KeepaliveTimeout"),
    ("Interface.MaxHandshakeAttempts", "MaxHandshakeAttempts"),
    ("Interface.RandomTrailers", "RandomTrailers"),
    ("Interface.DisableCookies", "DisableCookies"),
];

const PEER_FIELDS: &[(&str, &str)] = &[
    ("Peer.Endpoint", "Endpoint"),
    ("Peer.PublicKey", "Server public key"),
    ("Peer.PresharedKey", "Preshared key"),
    ("Peer.AllowedIPs", "Allowed IPs"),
    ("Peer.PersistentKeepalive", "Keepalive"),
];

const SECRET_KEYS: &[&str] = &[
    "Interface.PrivateKey",
    "Interface.HeaderProtectionKey",
    "Peer.PresharedKey",
];

const COPYABLE_KEYS: &[&str] = &[
    "Peer.Endpoint",
    "Peer.PublicKey",
    "Interface.PrivateKey",
    "Interface.HeaderProtectionKey",
    "Peer.PresharedKey",
];

#[derive(Clone)]
struct RowEntry {
    row: adw::ActionRow,
    toggle_btn: Option<gtk::Button>,
}

struct DetailsState {
    raw_values: HashMap<String, String>,
    raw_conf: String,
    secret_revealed: HashMap<String, bool>,
    on_rename: Option<Rc<dyn Fn(String)>>,
    loading: bool,
}

#[derive(Clone)]
pub struct DetailsPage {
    page: adw::PreferencesPage,
    name_entry: adw::EntryRow,
    obf_expander: adw::ExpanderRow,
    rows: HashMap<String, RowEntry>,
    secret_keys: HashSet<&'static str>,
    state: Rc<RefCell<DetailsState>>,
}

impl DetailsPage {
    pub fn new<F>(on_toast: F) -> Self
    where
        F: Fn(String) + 'static,
    {
        let page = adw::PreferencesPage::builder()
            .title("Details")
            .icon_name("amz-info-symbolic")
            .build();

        let meta_group = adw::PreferencesGroup::builder().title("Profile").build();
        let iface_group = adw::PreferencesGroup::builder().title("Interface").build();
        let peer_group = adw::PreferencesGroup::builder().title("Peer").build();

        page.add(&meta_group);
        page.add(&iface_group);
        page.add(&peer_group);

        let secret_keys: HashSet<&'static str> = SECRET_KEYS.iter().copied().collect();
        let copyable_keys: HashSet<&'static str> = COPYABLE_KEYS.iter().copied().collect();

        let mut secret_revealed = HashMap::new();
        for &key in SECRET_KEYS {
            secret_revealed.insert(key.to_string(), false);
        }

        let state = Rc::new(RefCell::new(DetailsState {
            raw_values: HashMap::new(),
            raw_conf: String::new(),
            secret_revealed,
            on_rename: None,
            loading: false,
        }));
        let toast_cb: Rc<dyn Fn(String)> = Rc::new(on_toast);

        // Copy full .conf button in Profile group header
        let copy_conf_btn = gtk::Button::builder()
            .icon_name("amz-copy-symbolic")
            .tooltip_text("Copy WireGuard configuration")
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .build();
        {
            let state_ref = Rc::clone(&state);
            let toast_ref = Rc::clone(&toast_cb);
            copy_conf_btn.connect_clicked(move |btn| {
                let conf = state_ref.borrow().raw_conf.clone();
                if conf.is_empty() {
                    return;
                }
                btn.clipboard().set_text(&conf);
                btn.grab_focus();
                toast_ref("Copied WireGuard configuration".to_string());
            });
        }
        meta_group.set_header_suffix(Some(&copy_conf_btn));

        // Editable profile name row
        let name_entry = adw::EntryRow::builder()
            .title("Name")
            .show_apply_button(true)
            .build();
        {
            let state_ref = Rc::clone(&state);
            let toast_ref = Rc::clone(&toast_cb);
            name_entry.connect_apply(move |entry| {
                let new_name = entry.text().trim().to_string();
                if new_name.is_empty() {
                    return;
                }
                let cb = {
                    let st = state_ref.borrow();
                    if st.loading {
                        return;
                    }
                    st.on_rename.clone()
                };
                if let Some(cb) = cb {
                    cb(new_name);
                    toast_ref("Server renamed".to_string());
                }
            });
        }
        meta_group.add(&name_entry);

        let mut rows: HashMap<String, RowEntry> = HashMap::new();

        // Protocol row in Profile group
        let proto_entry = create_value_row(
            "awg_version",
            "Protocol",
            false,
            false,
            &state,
            &toast_cb,
        );
        meta_group.add(&proto_entry.row);
        rows.insert("awg_version".to_string(), proto_entry);

        // Core interface rows
        for &(key, label) in IFACE_FIELDS {
            let entry = create_value_row(
                key,
                label,
                secret_keys.contains(key),
                copyable_keys.contains(key),
                &state,
                &toast_cb,
            );
            iface_group.add(&entry.row);
            rows.insert(key.to_string(), entry);
        }

        // AmneziaWG obfuscation collapsed under ExpanderRow
        let obf_expander = adw::ExpanderRow::builder()
            .title("AmneziaWG obfuscation")
            .subtitle("Junk packet and handshake parameters")
            .expanded(false)
            .build();
        obf_expander.add_prefix(
            &gtk::Image::builder()
                .icon_name("amz-lock-symbolic")
                .pixel_size(16)
                .build(),
        );
        iface_group.add(&obf_expander);

        for &(key, label) in OBFUSCATION_FIELDS {
            let entry = create_value_row(
                key,
                label,
                secret_keys.contains(key),
                copyable_keys.contains(key),
                &state,
                &toast_cb,
            );
            obf_expander.add_row(&entry.row);
            rows.insert(key.to_string(), entry);
        }

        // Peer rows
        for &(key, label) in PEER_FIELDS {
            let entry = create_value_row(
                key,
                label,
                secret_keys.contains(key),
                copyable_keys.contains(key),
                &state,
                &toast_cb,
            );
            peer_group.add(&entry.row);
            rows.insert(key.to_string(), entry);
        }

        let details = Self {
            page,
            name_entry,
            obf_expander,
            rows,
            secret_keys,
            state,
        };

        // Wire toggle buttons now that all rows exist
        for &key in SECRET_KEYS {
            if let Some(entry) = details.rows.get(key)
                && let Some(ref btn) = entry.toggle_btn
            {
                let this = details.clone();
                btn.connect_clicked(move |_| {
                    this.toggle_secret(key);
                });
            }
        }

        details
    }

    pub fn page(&self) -> &adw::PreferencesPage {
        &self.page
    }

    pub fn set_on_rename<F>(&self, cb: F)
    where
        F: Fn(String) + 'static,
    {
        self.state.borrow_mut().on_rename = Some(Rc::new(cb));
    }

    #[cfg(test)]
    pub fn set_obfuscation_expanded(&self, expanded: bool) {
        self.obf_expander.set_expanded(expanded);
    }

    pub fn set_profile(&self, profile: &Profile) {
        self.remask_secrets();

        let fields = parse_conf_fields(&profile.conf);
        {
            let mut st = self.state.borrow_mut();
            st.loading = true;
            st.raw_conf = profile.conf.clone();
            st.raw_values.clear();
            st.raw_values.insert(
                "awg_version".to_string(),
                awg_version_label(&profile.conf).to_string(),
            );
            for (k, v) in fields {
                st.raw_values.insert(k, v);
            }
        }

        self.name_entry.set_text(&profile.name);
        self.state.borrow_mut().loading = false;

        self.update_row_display("awg_version");

        for &(key, _) in IFACE_FIELDS {
            let has_val = self.has_value(key);
            self.update_row_display(key);
            if let Some(entry) = self.rows.get(key) {
                entry.row.set_visible(has_val);
            }
        }

        let mut obf_present = false;
        for &(key, _) in OBFUSCATION_FIELDS {
            let has_val = self.has_value(key);
            self.update_row_display(key);
            if let Some(entry) = self.rows.get(key) {
                entry.row.set_visible(has_val);
            }
            if has_val {
                obf_present = true;
            }
        }
        self.obf_expander.set_visible(obf_present);

        for &(key, _) in PEER_FIELDS {
            let has_val = self.has_value(key);
            self.update_row_display(key);
            if let Some(entry) = self.rows.get(key) {
                entry.row.set_visible(has_val);
            }
        }
    }

    /// Remask all secret fields back to hidden state.
    pub fn remask_secrets(&self) {
        let mut changed = Vec::new();
        {
            let mut st = self.state.borrow_mut();
            for &key in SECRET_KEYS {
                if st.secret_revealed.get(key).copied().unwrap_or(false) {
                    st.secret_revealed.insert(key.to_string(), false);
                    changed.push(key);
                }
            }
        }
        for key in changed {
            self.update_row_display(key);
        }
    }

    fn toggle_secret(&self, key: &str) {
        {
            let mut st = self.state.borrow_mut();
            let cur = st.secret_revealed.get(key).copied().unwrap_or(false);
            st.secret_revealed.insert(key.to_string(), !cur);
        }
        self.update_row_display(key);
    }

    fn has_value(&self, key: &str) -> bool {
        self.state
            .borrow()
            .raw_values
            .get(key)
            .is_some_and(|v| !v.is_empty())
    }

    fn update_row_display(&self, key: &str) {
        let Some(entry) = self.rows.get(key) else {
            return;
        };

        let (val, revealed) = {
            let st = self.state.borrow();
            let val = st.raw_values.get(key).cloned().unwrap_or_default();
            let rev = st.secret_revealed.get(key).copied().unwrap_or(false);
            (val, rev)
        };

        let display = if self.secret_keys.contains(key) {
            if let Some(ref btn) = entry.toggle_btn {
                btn.set_icon_name(if revealed {
                    "amz-eye-off-symbolic"
                } else {
                    "amz-eye-symbolic"
                });
            }
            if val.is_empty() {
                entry.row.set_subtitle_selectable(false);
                "—".to_string()
            } else if revealed {
                entry.row.set_subtitle_selectable(true);
                val
            } else {
                entry.row.set_subtitle_selectable(false);
                SECRET_MASK.to_string()
            }
        } else {
            entry.row.set_subtitle_selectable(true);
            if val.is_empty() {
                "—".to_string()
            } else {
                val
            }
        };

        let escaped = glib::markup_escape_text(&display);
        entry.row.set_subtitle(&escaped);
    }
}

fn create_value_row(
    key: &str,
    title: &str,
    is_secret: bool,
    is_copyable: bool,
    state: &Rc<RefCell<DetailsState>>,
    toast_cb: &Rc<dyn Fn(String)>,
) -> RowEntry {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle("—")
        .subtitle_selectable(!is_secret)
        .activatable(false)
        .build();
    // Native libadwaita .property styling puts muted label on top and prominent value below.
    row.add_css_class("property");
    row.add_css_class("amz-mono-row");

    let toggle_btn = if is_secret {
        let btn = gtk::Button::builder()
            .icon_name("amz-eye-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .tooltip_text(format!("Toggle visibility for {title}"))
            .build();
        row.add_suffix(&btn);
        Some(btn)
    } else {
        None
    };

    if is_copyable {
        let copy_btn = gtk::Button::builder()
            .icon_name("amz-copy-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .tooltip_text(format!("Copy {title}"))
            .build();

        let key_owned = key.to_string();
        let label_owned = title.to_string();
        let state_ref = Rc::clone(state);
        let toast_ref = Rc::clone(toast_cb);
        copy_btn.connect_clicked(move |btn| {
            let val = state_ref
                .borrow()
                .raw_values
                .get(&key_owned)
                .cloned()
                .unwrap_or_default();
            if val.is_empty() {
                return;
            }
            btn.clipboard().set_text(&val);
            btn.grab_focus();
            // Toast references ONLY the label — never the secret value.
            toast_ref(format!("Copied {label_owned}"));
        });

        row.add_suffix(&copy_btn);
    }

    RowEntry { row, toggle_btn }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_and_obfuscation_fields_match_awg31_policy() {
        assert!(SECRET_KEYS.contains(&"Interface.PrivateKey"));
        assert!(SECRET_KEYS.contains(&"Interface.HeaderProtectionKey"));
        assert!(SECRET_KEYS.contains(&"Peer.PresharedKey"));
        assert!(COPYABLE_KEYS.contains(&"Interface.HeaderProtectionKey"));

        let obf_keys: Vec<&str> = OBFUSCATION_FIELDS.iter().map(|(k, _)| *k).collect();
        for removed in ["Interface.J1", "Interface.J2", "Interface.J3", "Interface.ITime"] {
            assert!(!obf_keys.contains(&removed));
        }
        for v3 in [
            "Interface.HeaderProtectionKey",
            "Interface.RandomTrailers",
            "Interface.DisableCookies",
        ] {
            assert!(obf_keys.contains(&v3));
        }
    }
}
