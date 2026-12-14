use gtk4 as gtk;
use gtk4::glib::object::IsA;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::log_page::LogPage;

#[derive(Clone)]
pub struct LogsDialog {
    dialog: adw::Dialog,
    log_page: LogPage,
}

impl LogsDialog {
    pub fn new(log_page: LogPage) -> Self {
        let dialog = adw::Dialog::builder()
            .title("Application Log")
            .content_width(800)
            .content_height(580)
            .build();

        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();

        // Action buttons live in the HeaderBar so they are never clipped
        let refresh_btn = gtk::Button::builder()
            .icon_name("amz-refresh-symbolic")
            .tooltip_text("Refresh logs")
            .build();
        {
            let page_ref = log_page.clone();
            refresh_btn.connect_clicked(move |_| page_ref.refresh());
        }

        let copy_btn = gtk::Button::builder()
            .icon_name("amz-copy-symbolic")
            .tooltip_text("Copy visible logs")
            .build();
        {
            let page_ref = log_page.clone();
            copy_btn.connect_clicked(move |_| page_ref.copy_visible_to_clipboard());
        }

        let clear_btn = gtk::Button::builder()
            .icon_name("amz-trash-symbolic")
            .tooltip_text("Clear logs")
            .css_classes(["destructive-action"])
            .build();
        {
            let page_ref = log_page.clone();
            clear_btn.connect_clicked(move |_| page_ref.clear_logs());
        }

        header.pack_start(&refresh_btn);
        header.pack_start(&copy_btn);
        header.pack_end(&clear_btn);
        toolbar.add_top_bar(&header);

        // LogPage manages its own inner ScrolledWindow for the TextView
        toolbar.set_content(Some(log_page.widget()));
        dialog.set_child(Some(&toolbar));

        Self { dialog, log_page }
    }

    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present(Some(parent));
    }

    pub fn refresh(&self) {
        self.log_page.refresh();
    }

    pub fn focus_search(&self) {
        self.log_page.focus_search();
    }
}
