# Contributing to Amnezia VPN

Contributions from both humans and AI coding agents are welcome. If you are using an LLM coding assistant, point it at **[AGENTS.md](AGENTS.md)** first — it documents all architectural invariants and sharp edges.

---

## 1. Development Environment

Requires **Rust >= 1.85** (`edition = "2024"`), **GTK4 >= 4.14**, and **libadwaita >= 1.5**.

| Distribution | Install Build Dependencies |
| --- | --- |
| **Fedora 41+** | `sudo dnf install rust cargo gtk4-devel libadwaita-devel pkgconf-pkg-config` |
| **Ubuntu 24.04 / Debian 13** | `sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev` + [rustup](https://rustup.rs/) |
| **Arch Linux** | `sudo pacman -S base-devel rust gtk4 libadwaita pkgconf` |

Runtime VPN tools (needed only for live tunnel testing): `amneziawg-tools` (`awg` / `awg-quick`) and `amneziawg-go` (v3.1+ for AWG 2.0/3.1).

---

## 2. Running & Testing

```bash
# Run the desktop app in development
cargo run -p amneziavpn-adwaita

# Run unit & performance regression tests (warnings denied)
RUSTFLAGS="-D warnings" cargo test --release --workspace

# Run clippy lints
cargo clippy --workspace --all-targets -- -D warnings

# Validate version consistency and packaging scripts
packaging/check-version 0.4.0
bash -n helper/amnezia-vpn-helper packaging/build-* packaging/check-version packaging/release-notes install-system.sh
```

---

## 3. Capturing & Reviewing UI Screenshots

The GUI crate includes a deterministic, demo-mode screenshot harness (`crates/amneziavpn-adwaita/src/screenshot_capture.rs`) that renders the main views (Dark, Light, Routing, Details, Logs) headlessly via `gtk4-broadwayd`:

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

When modifying widgets, CSS, or icons, capture and inspect both dark and light screenshots before opening a PR.

---

## 4. Coding & PR Guidelines

- **Respect `libadwaita v1_5`**: Keep compatibility with Ubuntu 24.04 LTS (`libadwaita` 1.5).
- **Filled-outline symbolic icons only**: GTK4 forces `fill: currentColor !important` on `-symbolic.svg` files. Never add stroked-only SVGs to `crates/amneziavpn-adwaita/src/icons.rs`.
- **Keep the GTK main loop non-blocking**: Offload subprocesses and I/O to worker threads communicating via `async_channel`.
- **Protect secrets**: Never emit private keys or preshared keys into logs or toast messages.
- **Keep commits focused**: Run `cargo test --release --workspace` and `packaging/check-version` before pushing.
