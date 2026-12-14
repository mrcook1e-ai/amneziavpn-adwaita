use std::cell::RefCell;
use std::rc::Rc;

use amneziavpn_adwaita_core::log::{self, LogRecord};
use gtk4 as gtk;
use gtk4::prelude::*;

const LEVELS: &[&str] = &["all", "info", "warn", "error"];
const TAIL_LIMIT: usize = 500;

#[derive(Clone)]
pub struct LogPage {
    root: gtk::Box,
    search: gtk::SearchEntry,
    view: gtk::TextView,
    state: Rc<RefCell<LogState>>,
}

struct LogState {
    active_level: String,
    records: Vec<LogRecord>,
}

impl Default for LogPage {
    fn default() -> Self {
        Self::new()
    }
}

impl LogPage {
    pub fn new() -> Self {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(12)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .vexpand(true)
            .build();

        let state = Rc::new(RefCell::new(LogState {
            active_level: "all".to_string(),
            records: Vec::new(),
        }));

        // Compact single-row filter + search toolbar
        let toolbar = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .build();

        let btn_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .css_classes(["linked"])
            .build();

        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search log messages…")
            .hexpand(true)
            .build();

        let view = gtk::TextView::builder()
            .monospace(true)
            .editable(false)
            .cursor_visible(false)
            .top_margin(12)
            .bottom_margin(12)
            .left_margin(12)
            .right_margin(12)
            .wrap_mode(gtk::WrapMode::WordChar)
            .css_classes(["amz-log-view"])
            .build();

        // Register semantic tags for log severity & timestamps
        let buf = view.buffer();
        let tag_table = buf.tag_table();
        let ts_tag = gtk::TextTag::builder().name("ts").foreground("#8c929d").build();
        let warn_tag = gtk::TextTag::builder()
            .name("warn")
            .foreground("#e5a50a")
            .weight(700)
            .build();
        let err_tag = gtk::TextTag::builder()
            .name("error")
            .foreground("#e01b24")
            .weight(700)
            .build();
        let info_tag = gtk::TextTag::builder()
            .name("info")
            .foreground("#3584e4")
            .weight(600)
            .build();
        let _ = tag_table.add(&ts_tag);
        let _ = tag_table.add(&warn_tag);
        let _ = tag_table.add(&err_tag);
        let _ = tag_table.add(&info_tag);

        let mut first_btn: Option<gtk::ToggleButton> = None;
        let mut all_btn: Option<gtk::ToggleButton> = None;
        for &level in LEVELS {
            let label = capitalize(level);
            let btn = gtk::ToggleButton::builder().label(&label).build();
            if let Some(ref first) = first_btn {
                btn.set_group(Some(first));
            } else {
                first_btn = Some(btn.clone());
                all_btn = Some(btn.clone());
            }

            let state_ref = Rc::clone(&state);
            let search_ref = search.clone();
            let view_ref = view.clone();
            let level_str = level.to_string();
            btn.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                state_ref.borrow_mut().active_level = level_str.clone();
                render_records(&state_ref.borrow(), &search_ref, &view_ref);
            });

            btn_box.append(&btn);
        }

        {
            let state_ref = Rc::clone(&state);
            let view_ref = view.clone();
            search.connect_search_changed(move |entry| {
                render_records(&state_ref.borrow(), entry, &view_ref);
            });
        }

        toolbar.append(&btn_box);
        toolbar.append(&search);
        root.append(&toolbar);

        // Log text view fills all remaining height — never clips buttons!
        let sw = gtk::ScrolledWindow::builder()
            .child(&view)
            .vexpand(true)
            .hexpand(true)
            .css_classes(["card"])
            .build();
        root.append(&sw);

        // Subtle footer hint for kernel/helper logs
        let hint = gtk::Label::builder()
            .label("Helper & split-routing logs: journalctl -t amneziavpn-adwaita")
            .xalign(0.0)
            .selectable(true)
            .css_classes(["caption", "dim-label", "monospace"])
            .build();
        root.append(&hint);

        if let Some(btn) = all_btn {
            btn.set_active(true);
        }

        let page = Self {
            root,
            search,
            view,
            state,
        };

        page.refresh();
        page
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn refresh(&self) {
        self.state.borrow_mut().records = log::tail(TAIL_LIMIT);
        render_records(&self.state.borrow(), &self.search, &self.view);
    }

    pub fn clear_logs(&self) {
        log::clear();
        self.refresh();
    }

    pub fn copy_visible_to_clipboard(&self) {
        let buf = self.view.buffer();
        let text = buf.text(&buf.start_iter(), &buf.end_iter(), false);
        self.view.clipboard().set_text(&text);
    }

    pub fn focus_search(&self) {
        self.search.grab_focus();
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn matches_record(rec: &LogRecord, active_level: &str, needle_lower: &str) -> bool {
    if active_level != "all" && rec.level != active_level {
        return false;
    }
    if !needle_lower.is_empty() {
        let msg_hit = rec.msg.to_lowercase().contains(needle_lower);
        let lvl_hit = rec.level.to_lowercase().contains(needle_lower);
        if !msg_hit && !lvl_hit {
            return false;
        }
    }
    true
}

fn render_records(state: &LogState, search: &gtk::SearchEntry, view: &gtk::TextView) {
    let needle_lower = search.text().trim().to_lowercase();
    let buf = view.buffer();
    buf.set_text("");

    let mut first = true;
    for rec in &state.records {
        if !matches_record(rec, &state.active_level, &needle_lower) {
            continue;
        }
        if !first {
            let mut end = buf.end_iter();
            buf.insert(&mut end, "\n");
        }
        first = false;

        let mut end = buf.end_iter();
        let ts_prefix = format!("{}  ", rec.ts);
        buf.insert_with_tags_by_name(&mut end, &ts_prefix, &["ts"]);

        let lvl_tag = match rec.level.as_str() {
            "warn" => "warn",
            "error" => "error",
            _ => "info",
        };
        let lvl_badge = format!("[{:<5}]", rec.level);
        buf.insert_with_tags_by_name(&mut end, &lvl_badge, &[lvl_tag]);

        let extra = rec
            .extra
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "ts" | "level" | "msg"))
            .map(|(k, v)| match v {
                serde_json::Value::String(s) => format!("{k}={s}"),
                other => format!("{k}={other}"),
            })
            .collect::<Vec<_>>()
            .join(" ");

        let body = if extra.is_empty() {
            format!(" {}", rec.msg)
        } else {
            format!(" {}  {extra}", rec.msg)
        };
        buf.insert(&mut end, &body);
    }

    let mut end = buf.end_iter();
    view.scroll_to_iter(&mut end, 0.0, false, 0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    #[test]
    fn matches_record_filters_by_level_and_substring() {
        let rec = LogRecord {
            ts: "2026-12-14T10:00:00Z".to_string(),
            level: "warn".to_string(),
            msg: "Handshake delayed".to_string(),
            extra: Map::new(),
        };

        assert!(matches_record(&rec, "all", ""));
        assert!(matches_record(&rec, "warn", "delayed"));
        assert!(!matches_record(&rec, "error", ""));
        assert!(!matches_record(&rec, "all", "missing"));
    }
}
