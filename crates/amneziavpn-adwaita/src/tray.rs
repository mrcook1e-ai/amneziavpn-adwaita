use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem, SubMenu};
use ksni::{Category, Tray};

const SPEED_SAMPLES: usize = 12;
const SYSTEM_TRAY_ICON: &str = "/usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-tray.svg";
const TRAY_ICON_FILE: &str = "org.amnezia.vpn-tray.svg";

#[derive(Debug, Clone)]
pub enum TrayAction {
    Open,
    Toggle(bool),
    Switch(usize),
    Quit,
}

#[derive(Debug, Clone, Default)]
pub struct TrayProfileItem {
    pub idx: usize,
    pub name: String,
    pub up: bool,
}

#[derive(Debug, Clone, Default)]
pub struct TrayState {
    pub profile: String,
    pub connected: bool,
    pub endpoint: String,
    pub uptime: u64,
    pub total_rx: u64,
    pub total_tx: u64,
    pub profiles: Vec<TrayProfileItem>,
}

pub struct TrayHandle {
    handle: ksni::blocking::Handle<AmneziaTray>,
}

impl TrayHandle {
    pub fn start(tx: async_channel::Sender<TrayAction>) -> Option<Self> {
        let tray = AmneziaTray::new(tx);
        match tray.spawn() {
            Ok(handle) => Some(Self { handle }),
            Err(err) => {
                amneziavpn_adwaita_core::log::warn(
                    "tray.unavailable",
                    &[("error", serde_json::json!(err.to_string()))],
                );
                None
            }
        }
    }

    pub fn update(&self, state: TrayState) {
        self.handle.update(|tray| {
            tray.apply_state(state);
        });
    }

    pub fn send_stats(&self, rx_bps: f64, tx_bps: f64) {
        self.handle.update(|tray| {
            tray.push_stats(rx_bps, tx_bps);
        });
    }

    pub fn shutdown(self) {
        self.handle.shutdown().wait();
    }
}

struct AmneziaTray {
    tx: async_channel::Sender<TrayAction>,
    state: TrayState,
    rx_samples: VecDeque<f64>,
    tx_samples: VecDeque<f64>,
    theme_path: String,
}

impl AmneziaTray {
    fn new(tx: async_channel::Sender<TrayAction>) -> Self {
        Self {
            tx,
            state: TrayState::default(),
            rx_samples: VecDeque::with_capacity(SPEED_SAMPLES),
            tx_samples: VecDeque::with_capacity(SPEED_SAMPLES),
            theme_path: resolve_icon_theme_path(),
        }
    }

    fn apply_state(&mut self, state: TrayState) {
        if !state.connected {
            self.rx_samples.clear();
            self.tx_samples.clear();
        }
        self.state = state;
    }

    fn push_stats(&mut self, rx_bps: f64, tx_bps: f64) {
        if self.rx_samples.len() == SPEED_SAMPLES {
            self.rx_samples.pop_front();
        }
        self.rx_samples.push_back(rx_bps.max(0.0));

        if self.tx_samples.len() == SPEED_SAMPLES {
            self.tx_samples.pop_front();
        }
        self.tx_samples.push_back(tx_bps.max(0.0));
    }

    fn avg_speeds(&self) -> (f64, f64) {
        let avg = |q: &VecDeque<f64>| -> f64 {
            if q.is_empty() {
                0.0
            } else {
                q.iter().sum::<f64>() / q.len() as f64
            }
        };
        (avg(&self.rx_samples), avg(&self.tx_samples))
    }
}

impl Tray for AmneziaTray {
    fn id(&self) -> String {
        "amnezia-vpn".to_string()
    }

    fn category(&self) -> Category {
        Category::Communications
    }

    fn title(&self) -> String {
        "Amnezia VPN".to_string()
    }

    fn icon_name(&self) -> String {
        if self.state.connected {
            "org.amnezia.vpn-tray".to_string()
        } else {
            "org.amnezia.vpn-tray-dark".to_string()
        }
    }

    fn icon_theme_path(&self) -> String {
        self.theme_path.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.try_send(TrayAction::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();

        // Status header
        items.push(
            StandardItem {
                label: if self.state.connected {
                    "● Connected".to_string()
                } else {
                    "○ Disconnected".to_string()
                },
                enabled: false,
                ..Default::default()
            }
            .into(),
        );

        if !self.state.profile.is_empty() {
            items.push(
                StandardItem {
                    label: escape_dbusmenu(&self.state.profile),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        if !self.state.endpoint.is_empty() {
            items.push(
                StandardItem {
                    label: escape_dbusmenu(&self.state.endpoint),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);

        // Live stats when connected
        if self.state.connected {
            let (rx_avg, tx_avg) = self.avg_speeds();
            items.push(
                StandardItem {
                    label: format!(
                        "↓ {}   Total {}",
                        fmt_speed(rx_avg),
                        fmt_bytes(self.state.total_rx)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: format!(
                        "↑ {}   Total {}",
                        fmt_speed(tx_avg),
                        fmt_bytes(self.state.total_tx)
                    ),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: format!("Connected {}", fmt_uptime(self.state.uptime)),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }

        // Quick-switch Servers submenu
        if !self.state.profiles.is_empty() {
            let submenu = self
                .state
                .profiles
                .iter()
                .map(|p| {
                    let prefix = if p.up { "● " } else { "  " };
                    let idx = p.idx;
                    let tx = self.tx.clone();
                    StandardItem {
                        label: format!("{prefix}{}", escape_dbusmenu(&p.name)),
                        enabled: !p.up,
                        activate: Box::new(move |_| {
                            let _ = tx.try_send(TrayAction::Switch(idx));
                        }),
                        ..Default::default()
                    }
                    .into()
                })
                .collect();

            items.push(
                SubMenu {
                    label: "Servers".to_string(),
                    submenu,
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }

        // Connect / Disconnect toggle
        let target_connected = !self.state.connected;
        let toggle_label = if self.state.connected {
            "● Disconnect"
        } else {
            "○ Connect"
        };
        let tx_toggle = self.tx.clone();
        items.push(
            StandardItem {
                label: toggle_label.to_string(),
                enabled: !self.state.profile.is_empty() || !self.state.profiles.is_empty(),
                activate: Box::new(move |_| {
                    let _ = tx_toggle.try_send(TrayAction::Toggle(target_connected));
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        // Open window
        let tx_open = self.tx.clone();
        items.push(
            StandardItem {
                label: "Open Amnezia VPN".to_string(),
                activate: Box::new(move |_| {
                    let _ = tx_open.try_send(TrayAction::Open);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        // Quit
        let tx_quit = self.tx.clone();
        items.push(
            StandardItem {
                label: "Quit".to_string(),
                activate: Box::new(move |_| {
                    let _ = tx_quit.try_send(TrayAction::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}

/// DBusMenu treats single underscores as mnemonic markers; double them so
/// profile names containing `_` render verbatim.
fn escape_dbusmenu(text: &str) -> String {
    text.replace('_', "__")
}

fn resolve_icon_theme_path() -> String {
    if Path::new(SYSTEM_TRAY_ICON).exists() {
        return String::new();
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("data/icons"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            candidates.push(ancestor.join("data/icons"));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/icons"));

    for dir in candidates {
        if dir.join(TRAY_ICON_FILE).is_file() {
            let resolved = std::fs::canonicalize(&dir).unwrap_or(dir);
            return resolved.to_string_lossy().into_owned();
        }
    }

    String::new()
}

fn fmt_speed(bps: f64) -> String {
    if bps < 1024.0 {
        format!("{bps:.0} B/s")
    } else if bps < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bps / 1024.0)
    } else {
        format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
    }
}

fn fmt_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    let nf = n as f64;
    if nf >= GB {
        format!("{:.1} GB", nf / GB)
    } else if nf >= MB {
        format!("{:.1} MB", nf / MB)
    } else if nf >= KB {
        format!("{:.1} KB", nf / KB)
    } else {
        format!("{n} B")
    }
}

fn fmt_uptime(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_helpers_match_expected_units() {
        assert_eq!(fmt_speed(512.0), "512 B/s");
        assert_eq!(fmt_speed(2048.0), "2.0 KB/s");
        assert_eq!(fmt_speed(1.5 * 1024.0 * 1024.0), "1.5 MB/s");

        assert_eq!(fmt_bytes(42), "42 B");
        assert_eq!(fmt_bytes(2048), "2.0 KB");
        assert_eq!(fmt_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(fmt_bytes(3 * 1024 * 1024 * 1024), "3.0 GB");

        assert_eq!(fmt_uptime(45), "45s");
        assert_eq!(fmt_uptime(125), "2m 5s");
        assert_eq!(fmt_uptime(3665), "1h 1m");
    }

    #[test]
    fn rolling_average_window_caps_at_twelve_samples() {
        let (tx, _rx) = async_channel::unbounded();
        let mut tray = AmneziaTray::new(tx);
        for i in 1..=15 {
            tray.push_stats(i as f64 * 10.0, i as f64 * 5.0);
        }
        assert_eq!(tray.rx_samples.len(), 12);
        // Samples 4..=15 -> mean is 9.5 * 10 = 95.0
        let (rx_avg, tx_avg) = tray.avg_speeds();
        assert!((rx_avg - 95.0).abs() < 1e-6);
        assert!((tx_avg - 47.5).abs() < 1e-6);

        tray.apply_state(TrayState {
            connected: false,
            ..Default::default()
        });
        assert!(tray.rx_samples.is_empty());
        assert!(tray.tx_samples.is_empty());
    }

    #[test]
    fn menu_contains_expected_sections_and_actions() {
        let (tx, rx) = async_channel::unbounded();
        let mut tray = AmneziaTray::new(tx);
        tray.apply_state(TrayState {
            profile: "us_east".to_string(),
            connected: true,
            endpoint: "1.2.3.4:51820".to_string(),
            uptime: 90,
            total_rx: 1024 * 1024,
            total_tx: 512 * 1024,
            profiles: vec![
                TrayProfileItem {
                    idx: 0,
                    name: "us_east".to_string(),
                    up: true,
                },
                TrayProfileItem {
                    idx: 1,
                    name: "eu_west".to_string(),
                    up: false,
                },
            ],
        });
        tray.push_stats(2048.0, 1024.0);

        let items = tray.menu();
        let labels: Vec<String> = items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Standard(s) => Some(s.label.clone()),
                MenuItem::SubMenu(s) => Some(s.label.clone()),
                _ => None,
            })
            .collect();

        assert_eq!(
            labels,
            vec![
                "● Connected",
                "us__east",
                "1.2.3.4:51820",
                "↓ 2.0 KB/s   Total 1.0 MB",
                "↑ 1.0 KB/s   Total 512.0 KB",
                "Connected 1m 30s",
                "Servers",
                "● Disconnect",
                "Open Amnezia VPN",
                "Quit",
            ]
        );

        // Trigger switch on the second server and toggle
        if let Some(MenuItem::SubMenu(sub)) = items.iter().find(|i| matches!(i, MenuItem::SubMenu(_))) {
            if let MenuItem::Standard(item) = &sub.submenu[1] {
                (item.activate)(&mut tray);
            }
        }
        assert!(matches!(rx.try_recv(), Ok(TrayAction::Switch(1))));
    }
}
