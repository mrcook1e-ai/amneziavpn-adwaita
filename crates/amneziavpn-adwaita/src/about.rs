use amneziavpn_adwaita_core::probe;
use amneziavpn_adwaita_core::tunnel::{GO_BINARY, TOOLS_BINARY};
use gtk4 as gtk;
use gtk4::glib::object::IsA;
use libadwaita as adw;
use libadwaita::prelude::*;

pub const APP_ID: &str = "org.amnezia.vpn";
pub const WEBSITE: &str = "https://github.com/mrcook1e-ai/amneziavpn-adwaita";
pub const ISSUE_URL: &str = "https://github.com/mrcook1e-ai/amneziavpn-adwaita/issues";

/// Summarize the runtime, toolkit versions, and AmneziaWG stack for bug reports.
pub fn collect_debug_info() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let module = if probe::kernel_module_present() {
        "present"
    } else {
        "absent"
    };
    let tools = probe::binary_version_line(TOOLS_BINARY);
    let go = probe::binary_version_line(GO_BINARY);
    let os = probe::os_pretty_name();
    let gtk_ver = format!(
        "{}.{}.{}",
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version()
    );
    let adw_ver = if gtk::is_initialized() || gtk::init().is_ok() {
        format!(
            "{}.{}.{}",
            adw::major_version(),
            adw::minor_version(),
            adw::micro_version()
        )
    } else {
        "uninitialized".to_string()
    };

    [
        format!("Amnezia VPN {version} (amneziavpn-adwaita)"),
        format!("GTK {gtk_ver} / libadwaita {adw_ver}"),
        format!("amneziawg-tools: {tools}"),
        format!("amneziawg-go: {go}"),
        format!("amneziawg kernel module: {module}"),
        format!("OS: {os}"),
    ]
    .join("\n")
}

/// Present the About dialog attached to `parent`.
pub fn present_about(parent: &impl IsA<gtk::Widget>) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Amnezia VPN")
        .application_icon(APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .developer_name("mrcook1e")
        .license_type(gtk::License::MitX11)
        .website(WEBSITE)
        .issue_url(ISSUE_URL)
        .comments("GTK4 / libadwaita client for AmneziaWG on Linux.")
        .debug_info(collect_debug_info())
        .debug_info_filename("amneziavpn-adwaita-debug.txt")
        .build();

    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_info_reports_version_and_stack() {
        let info = collect_debug_info();
        assert!(info.contains(&format!("Amnezia VPN {} (amneziavpn-adwaita)", env!("CARGO_PKG_VERSION"))));
        assert!(info.contains("GTK "));
        assert!(info.contains("libadwaita "));
        assert!(info.contains("amneziawg-tools:"));
        assert!(info.contains("amneziawg-go:"));
        assert!(info.contains("amneziawg kernel module:"));
        assert!(info.contains("OS:"));
    }
}
