# AGENTS.md — AI Coding Agent & Contributor Guide

This file is the canonical engineering reference for AI coding agents (Claude Code, Codex, Antigravity, Cursor, etc.) and human maintainers working on **Amnezia VPN** (`amneziavpn-adwaita`).

---

## 1. Project Identity

| Property | Value |
| --- | --- |
| Repository | `amneziavpn-adwaita` (`https://github.com/mrcook1e-ai/amneziavpn-adwaita`) |
| App display name | **Amnezia VPN** |
| App ID | `org.amnezia.vpn` |
| Binary | `/usr/bin/amnezia-vpn` |
| Privileged helper | `/usr/libexec/amnezia-vpn-helper` |
| Language / Stack | Rust (`edition = "2024"`), GTK4 (`v4_14`), libadwaita (`v1_5`), `ksni` D-Bus tray |
| License | MIT |

Config & cache paths (XDG-compliant):
- Profiles store: `$XDG_CONFIG_HOME/amneziavpn-adwaita/profiles.json` (mode `0600`, atomic temp+rename)
- Structured logs: `$XDG_CACHE_HOME/amneziavpn-adwaita/log.jsonl` (JSONL, rotated at 2 MiB)
- Active tunnel configs (root-owned): `/etc/amnezia/amneziawg/<iface>.conf` (mode `0600`)

---

## 2. Workspace Layout

```text
crates/
├── amneziavpn-adwaita-core/          # Pure Rust core (no GTK dependency)
│   ├── src/
│   │   ├── lib.rs                    # Public re-exports
│   │   ├── profile.rs                # Profile, SplitMode, DnsMode, DnsPreset, Stats, AwgVersion
│   │   ├── vpn_url.rs                # vpn:// & .conf parser, AWG 1.0–3.1 detection, config sanitizer,
│   │   │                             #   split-tunnel (ip -batch) & kill-switch script generator
│   │   ├── store.rs                  # Atomic 0600 JSON profile persistence
│   │   ├── log.rs                    # Thread-safe JSONL logger + reverse-chunked tail reader
│   │   ├── tunnel.rs                 # AWG 3.1 preflight, sudo -n helper IPC, sysfs stats,
│   │   │                             #   single-flight TunnelStatusCache
│   │   └── probe.rs                  # Optional external IP / latency probe
│   └── tests/
│       └── perf_optimization.rs      # Latency & allocation regression tests
└── amneziavpn-adwaita/               # Native GTK4 / libadwaita desktop GUI
    ├── resources/style.css           # Adaptive Adwaita CSS (.amz-* utility classes)
    └── src/
        ├── main.rs                   # AdwApplication entry, CSS load, icons, --minimized
        ├── window.rs                 # AdwNavigationSplitView (sidebar + Cockpit + inline import)
        ├── cockpit.rs                # Hero status card, interactive chips, 2x2 metrics, traffic card
        ├── sparkline.rs              # Smooth Cairo Bézier sparkline with adaptive colors
        ├── settings_dialog.rs        # AdwDialog (Routing + Details ViewStack)
        ├── routing.rs                # Split mode, DNS presets, Kill Switch, IP/CIDR list
        ├── details.rs                # Editable name, .property rows, masked secrets, copy .conf
        ├── logs_dialog.rs            # AdwDialog hosting LogPage + HeaderBar Refresh/Copy/Clear
        ├── log_page.rs               # Level filter toggles, search, colored tags, journalctl import
        ├── about.rs                  # AdwAboutDialog
        ├── tray.rs                   # Native StatusNotifierItem D-Bus tray (ksni blocking)
        ├── icons.rs                  # Embedded filled-outline Tabler symbolic SVGs + brand icon
        └── screenshot_capture.rs     # #[cfg(test)] #[ignore] headless PNG capture via broadwayd

helper/amnezia-vpn-helper             # Root bash helper invoked via sudo -n (pins amneziawg-go)
data/                                 # .desktop, .metainfo.xml, polkit .policy, app & tray SVGs
polkit/50-amnezia-vpn.rules           # Polkit rule for wheel/sudo users
sudoers/amnezia-vpn                   # NOPASSWD rule restricted to /usr/libexec/amnezia-vpn-helper
packaging/                            # RPM spec + build-rpm, build-deb, arch/PKGBUILD + build-arch
```

---

## 3. Essential Commands

```bash
# Type-check & test everything with warnings denied
RUSTFLAGS="-D warnings" cargo test --workspace

# Release-mode tests including performance regression suite
RUSTFLAGS="-D warnings" cargo test --release --workspace

# Lint (run in CI on Fedora 44)
cargo clippy --workspace --all-targets -- -D warnings

# Version sync check across Cargo.toml, metainfo.xml, and PKGBUILD
packaging/check-version 0.4.0

# Shell syntax check for all packaging & helper scripts
bash -n helper/amnezia-vpn-helper packaging/build-rpm packaging/build-deb \
  packaging/build-arch packaging/check-version packaging/release-notes install-system.sh

# Build packages
packaging/build-rpm                    # -> dist/rpm/
packaging/build-deb ubuntu24.04        # -> dist/deb/ (on Ubuntu/Debian)
packaging/build-arch                   # -> dist/arch/ (as non-root on Arch)
```

### Headless UI Screenshot Verification

Any UI change can be visually verified headlessly without a desktop session using `gtk4-broadwayd`:

```bash
BROADWAY_SOCK=/tmp/amz-broadway.sock
rm -f "$BROADWAY_SOCK"
gtk4-broadwayd -u "$BROADWAY_SOCK" :11 &
BD_PID=$!
sleep 0.4
AMZ_SCREENSHOT_DIR=/tmp/amz-shots GDK_BACKEND=broadway BROADWAY_DISPLAY=:11 \
  cargo test -p amneziavpn-adwaita --bin amnezia-vpn screenshot_capture::capture_ui_screenshots \
  -- --ignored --nocapture
kill "$BD_PID" 2>/dev/null || true
```

---

## 4. Non-Negotiable Invariants & Sharp Edges

### 4.1 GTK4 Symbolic SVG Rule (CRITICAL)
GTK4 forces `fill: currentColor !important` on `-symbolic.svg` files. **Never** add stroked-only SVGs (`fill="none" stroke="#222222"`) to `crates/amneziavpn-adwaita/src/icons.rs` — GTK4 will render them as solid blobs or invisible paths.
- Every custom icon in `icons.rs` MUST be pure **filled-outline `<path fill="#222222"/>` geometry** (no `stroke=` attributes), weighted at `2.25px` stroke equivalent to match GNOME Adwaita's optical weight (`viewBox="0 0 24 24"`).
- Icons are materialized on startup into `$XDG_CACHE_HOME/amneziavpn-adwaita/icons/hicolor/scalable/actions/` and registered via `gtk::IconTheme::add_search_path`.
- Bump the icon cache marker/version whenever modifying SVG paths so stale cached files are overwritten.

### 4.2 Distro Compatibility Floor (`libadwaita v1_5`)
`Cargo.toml` intentionally pins:
- `gtk4 = { version = "0.10", features = ["v4_14"] }`
- `libadwaita = { version = "0.8", features = ["v1_5"] }`

**Do not** bump `libadwaita` to `v1_6+` unless dropping Ubuntu 24.04 LTS (`libadwaita-1-dev` 1.5.0). Always verify builds against `v1_5` APIs only.

### 4.3 Security & Secret Handling
- Never log or display raw `PrivateKey` or `PresharedKey` values in logs, error messages, or `AdwToast` notifications.
- `details.rs` masks cryptographic secrets by default (`xxxx...yyyy`) and only reveals them when explicitly toggled via the eye button (`amz-eye-symbolic` / `amz-eye-off-symbolic`).
- `profiles.json` and `/etc/amnezia/amneziawg/*.conf` MUST remain mode `0600`, written atomically via temp file + rename.
- `helper/amnezia-vpn-helper` runs as `root` via `sudo -n` (no password prompt). Validate interface names strictly (`^[a-zA-Z0-9_-]{1,15}$`) and never interpolate untrusted shell strings into helper commands.

### 4.4 AWG 1.0–3.1 Stack & Privileged Helper Protocol
- `helper/amnezia-vpn-helper` pins `WG_QUICK_USERSPACE_IMPLEMENTATION=amneziawg-go` and intentionally does **not** load legacy kernel modules that silently drop AWG 2.0/3.x parameters (`S3`, `S4`, `I1`–`I5`, range `H1`–`H4`).
- `tunnel::preflight()` verifies `amneziawg-go` and `awg-quick` capabilities before bringing up AWG 2.0/3.1 profiles.
- The helper `install` command accepts either a plain WireGuard `.conf` on stdin or a multipart payload delimited by `AMZCONF` / `AMZPOSTUP` / `AMZPOSTDOWN` section markers. Do not break this contract between `crates/amneziavpn-adwaita-core/src/tunnel.rs` and `helper/amnezia-vpn-helper`.

### 4.5 Performance & Main-Loop Responsiveness
- **Never** run blocking subprocesses (`sudo`, `awg-quick`, `ip`, `resolvectl`, `journalctl`) on the GTK main thread. Dispatch work to background threads and deliver results via `async_channel` + `glib::spawn_future_local`.
- Hot-path tunnel liveness (`is_up`) and byte counters (`stats`) read directly from `/sys/class/net/<iface>/...` — do not replace them with shell invocations.
- Keep `TunnelStatusCache` single-flight behavior intact so rapid UI polls never stampede `awg` / `resolvectl`.
- Preserve `crates/amneziavpn-adwaita-core/tests/perf_optimization.rs` benchmarks when changing `vpn_url.rs` or `log.rs`.

### 4.6 Design & Tray Constraints
- Follow [DESIGN.md](DESIGN.md): use Libadwaita semantic tokens (`@window_bg_color`, `@accent_color`, `@success_color`, `@warning_color`, `@error_color`, `@destructive_color`) — no hard-coded palettes that break light/dark switching.
- Keep `ksni = { version = "0.3", features = ["blocking"] }` — do not reintroduce GTK3 `AppIndicator3` or Python bindings.

### 4.7 Version Synchronization
When bumping the version, update **all three** locations and run `packaging/check-version <ver>`:
1. `Cargo.toml` (`[workspace.package] version`)
2. `data/org.amnezia.vpn.metainfo.xml` (`<release version="...">` — also used as GitHub Release notes!)
3. `packaging/arch/PKGBUILD` (`pkgver=`)

---

## 5. Pre-Commit / PR Checklist

1. `RUSTFLAGS="-D warnings" cargo test --release --workspace` passes with zero warnings.
2. `cargo clippy --workspace --all-targets -- -D warnings` passes (if `clippy` is installed locally; enforced in CI).
3. `bash -n helper/amnezia-vpn-helper packaging/build-* packaging/check-version packaging/release-notes install-system.sh` passes.
4. `packaging/check-version <current_version>` exits `0`.
5. If UI code or `style.css` changed, capture screenshots via `screenshot_capture` and visually inspect both dark and light modes.
6. Update `docs/ARCHITECTURE.md`, `DESIGN.md`, or `AGENTS.md` if you change contracts, file paths, or invariants.
