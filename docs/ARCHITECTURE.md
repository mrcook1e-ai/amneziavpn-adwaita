# Architecture

**Amnezia VPN** (`amneziavpn-adwaita`) is split into a pure-Rust headless core crate (`amneziavpn-adwaita-core`), a GTK4 / libadwaita desktop client (`amneziavpn-adwaita`), and a minimal root-privileged shell helper (`helper/amnezia-vpn-helper`).

```mermaid
flowchart LR
    subgraph GUI["amneziavpn-adwaita (GTK4 / libadwaita)"]
        Window["Window (NavigationSplitView)"]
        Cockpit["Cockpit + Sparkline"]
        Settings["SettingsDialog (Routing / Details)"]
        Logs["LogsDialog (LogPage)"]
        Tray["D-Bus Tray (ksni)"]
    end

    subgraph Core["amneziavpn-adwaita-core (pure Rust)"]
        VpnUrl["vpn_url (parser & generator)"]
        Store["store (0600 profiles.json)"]
        Tunnel["tunnel (preflight, sysfs, cache)"]
        Log["log (JSONL + tail)"]
        Probe["probe (external IP)"]
    end

    subgraph System["Linux System Layer"]
        Helper["/usr/libexec/amnezia-vpn-helper (sudo -n)"]
        AwgQuick["awg-quick + amneziawg-go"]
        Sysfs["/sys/class/net/awg*/statistics"]
        Dbus["StatusNotifierWatcher (D-Bus)"]
    end

    Window --> Cockpit
    Window --> Settings
    Window --> Logs
    Window --> Tray

    GUI --> Core
    Tray --> Dbus
    Tunnel -->|"sudo -n (install / up / down)"| Helper
    Helper --> AwgQuick
    Tunnel -->|"zero-fork reads"| Sysfs
```

---

## 1. Crate Boundaries

### `crates/amneziavpn-adwaita-core`
Zero GTK dependencies — fully unit-testable in headless environments:
- **`profile.rs`**: Data models (`Profile`, `SplitMode`, `DnsMode`, `DnsPreset`, `TunnelStats`, `AwgVersion`, `AwgCapabilities`) with serde JSON compatibility.
- **`vpn_url.rs`**:
  - Decodes Amnezia `vpn://` URLs (URL-safe base64 → 4-byte big-endian length header → zlib payload → JSON container) as well as raw `.conf` files.
  - Zero-allocation `detect_awg_version()` classifies configs as `Wg`, `Awg10`, `Awg15`, `Awg20`, or `Awg31` (`Jc`/`Jmin`/`Jmax`/`S1`–`S4`/`H1`–`H4` ranges/`I1`–`I5`).
  - Sanitizes WireGuard/AWG configs and generates `Table = off` split-tunneling `PostUp`/`PostDown` scripts using single-buffer `ip -batch` invocations (`ip rule` priority 50) and optional `iptables` / `ip6tables` Kill Switch chains (`AMZ_KILLSWITCH`).
  - Fast bitmask IPv4 CIDR partitioning (`partition_cidrs`) for blacklist/whitelist routing.
- **`store.rs`**: Atomic persistence (`tmp` + `rename`, mode `0600`) of profiles to `$XDG_CONFIG_HOME/amneziavpn-adwaita/profiles.json`.
- **`log.rs`**: Thread-safe JSONL event logger (`$XDG_CACHE_HOME/amneziavpn-adwaita/log.jsonl`, rotated at 2 MiB) with a reverse 16 KiB chunked `tail_from()` reader so opening the Logs dialog is O(tail) regardless of log size.
- **`tunnel.rs`**:
  - `preflight()`: Verifies `amneziawg-go` and `awg-quick` presence and AWG 2.0/3.1 capability before starting a tunnel.
  - `connect()` / `disconnect()` / `clean_stale()`: Invokes `sudo -n /usr/libexec/amnezia-vpn-helper`.
  - `is_up()` / `stats()`: Reads `/sys/class/net/<iface>/operstate` and `/sys/class/net/<iface>/statistics/{rx,tx}_bytes` directly without spawning subprocesses.
  - `TunnelStatusCache`: Single-flight throttled cache for heavier CLI probes (`awg show`, `resolvectl`).
- **`probe.rs`**: Asynchronous external IP lookup for status diagnostics.

### `crates/amneziavpn-adwaita`
Native GNOME / GTK4 desktop UI:
- **`window.rs`**: `AdwNavigationSplitView` with server sidebar (search, status dots, inline `GtkRevealer` import panel) and main `Cockpit` pane. Background operations communicate with the GTK main loop strictly via `async_channel` + `glib::spawn_future_local`.
- **`cockpit.rs`**: Hero connection card (status pill, uptime, connect/disconnect button, clickable Mode / DNS / Protocol chips), homogeneous 2×2 metric grid (`Endpoint`, `Tunnel IP`, `Download`, `Upload`), and Live Traffic card.
- **`sparkline.rs`**: Custom `GtkDrawingArea` rendering smooth Cairo cubic Bézier RX/TX curves with vertical gradient fills and theme-adaptive colors.
- **`settings_dialog.rs`**, **`routing.rs`**, **`details.rs`**: Non-modal `AdwDialog` with a `ViewStack` switching between **Routing** (Full / Whitelist / Blacklist, DNS preset chips, Kill Switch `AdwSwitchRow`, auto-hidden IP/CIDR list in Full mode) and **Details** (editable profile name, `.property` rows, masked secrets with reveal toggle, copy `.conf`).
- **`logs_dialog.rs`**, **`log_page.rs`**: `AdwDialog` with Refresh / Copy / Clear controls in its `HeaderBar`, linked severity filter toggles, search bar, colored level tags, and system journal integration (`journalctl -t amneziavpn-adwaita`).
- **`tray.rs`**: Native D-Bus `StatusNotifierItem` (`ksni` blocking backend) supporting KDE Plasma, GNOME (AppIndicator extension), Hyprland/Waybar, and Sway — with zero GTK3 or Python dependencies.
- **`icons.rs`**: Embedded filled-outline Tabler symbolic SVGs (2.25px Adwaita optical weight) and brand emblem materialized into `$XDG_CACHE_HOME/amneziavpn-adwaita/icons/`.

---

## 2. Privileged Helper Contract

`/usr/libexec/amnezia-vpn-helper` is the sole privilege boundary, authorized via `/etc/sudoers.d/amnezia-vpn` (`NOPASSWD` for `%wheel` / `%sudo` restricted strictly to that executable) and Polkit rules.

Supported subcommands:
- `install <iface>` — Reads stdin. Accepts either a plain `.conf` or a multipart payload separated by `AMZCONF`, `AMZPOSTUP`, and `AMZPOSTDOWN` lines. Writes `/etc/amnezia/amneziawg/<iface>.conf` (`0600`) and optional `.postup.sh`/`.postdown.sh` (`0700`) atomically.
- `up <iface>` — Runs `awg-quick up <iface>` with `WG_QUICK_USERSPACE_IMPLEMENTATION=amneziawg-go`.
- `down <iface>` — Runs `awg-quick down <iface>`.
- `status <iface>` — Prints `up` or `down`.
- `clean-stale` — Tears down any leftover `awg[0-9]+` interfaces and cleans `/etc/amnezia/amneziawg/`.

Why `WG_QUICK_USERSPACE_IMPLEMENTATION=amneziawg-go`?
Legacy `amneziawg-dkms` kernel packages on Linux distributions are often AWG 1.0-era and silently drop AWG 2.0/3.1 obfuscation parameters if `awg-quick` picks the kernel module. Pinning userspace `amneziawg-go` ensures consistent support across AWG 1.0, 1.5, 2.0, and 3.1.

---

## 3. Split Tunneling & Kill Switch

| Mode | Behavior |
| --- | --- |
| **Full tunnel** (`All`) | Routes `0.0.0.0/0` (and IPv6 if present) through the tunnel. Optional Kill Switch installs `AMZ_KILLSWITCH` firewall rules blocking non-tunnel egress while allowing LAN + VPN endpoint. |
| **Whitelist** (`Whitelist`) | Sets `Table = off` and installs targeted `route replace` entries via `ip -batch` only for user-specified IPs/CIDRs; O(1) teardown via `ip route flush dev <iface>`. |
| **Blacklist** (`Blacklist`) | Routes general traffic through the tunnel while loading excluded CIDRs into dedicated routing table `51821` via `ip -batch` (O(log N) LC-trie) with a single `ip rule` at priority `50`; O(1) teardown via `ip route flush table 51821`. |
