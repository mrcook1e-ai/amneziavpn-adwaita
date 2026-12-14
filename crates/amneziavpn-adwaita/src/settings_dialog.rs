use gtk4 as gtk;
use gtk4::glib::object::IsA;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::details::DetailsPage;
use crate::routing::RoutingPage;

#[derive(Clone)]
pub struct ServerSettingsDialog {
    dialog: adw::PreferencesDialog,
}

impl ServerSettingsDialog {
    pub fn new(routing: RoutingPage, details: DetailsPage) -> Self {
        let dialog = adw::PreferencesDialog::builder()
            .title("Server settings")
            .build();

        dialog.add(routing.page());
        dialog.add(details.page());

        dialog.connect_closed(move |_| {
            // Flush debounced routing edits to disk on dialog close.
            routing.flush_pending();
            // Ensure revealed secret keys are masked again before next open.
            details.remask_secrets();
        });

        Self { dialog }
    }

    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.dialog.present(Some(parent));
    }
}
