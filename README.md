<h1 align="center">
  <img src="assets/brand/header.svg" alt="Amnezia VPN — Native GTK4 / libadwaita Client for AmneziaWG" width="100%">
</h1>

<p><strong>English</strong> · <a href="README.ru.md">Русский</a></p>

<p>
  <a href="https://github.com/mrcook1e-ai/amneziavpn-adwaita/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/mrcook1e-ai/amneziavpn-adwaita/ci.yml?branch=master&style=flat-square&label=ci&labelColor=2A2A2A" alt="CI status"></a>
  <a href="https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases"><img src="https://img.shields.io/badge/packages-RPM%20%7C%20DEB%20%7C%20Arch-050505?style=flat-square&labelColor=2A2A2A" alt="Packages: RPM, DEB, Arch"></a>
  <img src="https://img.shields.io/badge/stack-Rust%20%7C%20GTK4%20%7C%20libadwaita-050505?style=flat-square&labelColor=2A2A2A" alt="Rust, GTK4, libadwaita">
  <img src="https://img.shields.io/badge/protocol-AWG%201.0%E2%80%933.1-050505?style=flat-square&labelColor=2A2A2A" alt="AWG 1.0–3.1">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-050505?style=flat-square&labelColor=2A2A2A" alt="MIT license"></a>
</p>

<p>
  <a href="docs/README.md">Documentation</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="DESIGN.md">Design</a> ·
  <a href="AGENTS.md">Agent Guide</a> ·
  <a href="docs/PACKAGING.md">Packaging</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

---

**Amnezia VPN** (`amneziavpn-adwaita`) is a fast, lightweight, native **Rust + GTK4 / libadwaita** desktop client for **AmneziaWG (AWG 1.0–3.1)** and **WireGuard** on Linux (Wayland & X11). Built as a native GNOME-friendly alternative to heavy Qt/Electron VPN apps, it supports official Amnezia `vpn://` links and `.conf` files, O(1) split tunneling, IPv4/IPv6 Kill Switch, direct sysfs telemetry, and a native D-Bus tray — with ready-to-install packages for **Fedora (RPM)**, **Ubuntu & Debian (DEB)**, and **Arch Linux**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/main-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/main-light.png">
    <img src="assets/screenshots/main-dark.png" alt="Amnezia VPN main cockpit view" width="100%">
  </picture>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/main-light.png" alt="Adaptive light theme" width="100%">
      <p align="center"><sub>Adaptive Light / Dark Libadwaita theme</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/routing-dark.png" alt="Routing, DNS presets, and Kill Switch" width="100%">
      <p align="center"><sub>Split tunneling, DNS presets &amp; Kill Switch</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/details-dark.png" alt="Profile details with masked secrets" width="100%">
      <p align="center"><sub>Profile metadata, masked keys &amp; .conf export</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/logs-dark.png" alt="Live logs and journald viewer" width="100%">
      <p align="center"><sub>Live JSONL + journald logs with level filters</sub></p>
    </td>
  </tr>
</table>

---

## Features

- **Native Rust + GTK4 / libadwaita**: Fast startup, low memory footprint, zero Python or GTK3 runtime dependencies.
- **Full AmneziaWG 1.0 – 3.1 support**: Automatic protocol detection (`WG`, `AWG 1.0`, `1.5`, `2.0`, `3.1`) with preflight checks for `amneziawg-go` and `awg-quick`.
- **One-click import**: Paste `vpn://` links or open `.conf` files inline without intrusive modals.
- **Split tunneling & Kill Switch**: Full tunnel, Whitelist, or Blacklist routing via fast batched `ip -batch` scripts (`ip rule` priority 50), quick DNS presets (`Cloudflare`, `Quad9`, `Google`, `AdGuard`, custom), and `AMZ_KILLSWITCH` leak protection.
- **Live cockpit telemetry**: Zero-fork `/sys/class/net` traffic counters, handshake freshness, uptime, and a smooth Bézier throughput sparkline.
- **Native D-Bus tray**: Built with `ksni` (`StatusNotifierItem`) — works on GNOME (AppIndicator), KDE Plasma, Hyprland/Waybar, and Sway (`amnezia-vpn --minimized`).
- **Secure by default**: `0600` atomic profile storage, masked private/preshared keys in UI, and a minimal `sudo -n` helper restricted strictly to `/usr/libexec/amnezia-vpn-helper`.

---

## Install (`x86_64` / `amd64`)

Prebuilt packages for Fedora, Ubuntu, Debian, and Arch Linux are attached to every [GitHub Release](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases) together with `SHA256SUMS.txt`.

### Fedora (41+)

Download `amnezia-vpn-<version>-1.fc*.x86_64.rpm` from [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo dnf install ./amnezia-vpn-*.x86_64.rpm
```

### Ubuntu 24.04 LTS / Debian 13 (Trixie)

Download the matching `.deb` (`ubuntu24.04` or `debian13`) from [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo apt install ./amnezia-vpn_*_amd64.deb
```

### Arch Linux

Download `amnezia-vpn-<version>-1-x86_64.pkg.tar.zst` from [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo pacman -U ./amnezia-vpn-*.pkg.tar.zst
```

Or build from the included `PKGBUILD`:

```bash
cd packaging/arch
makepkg -si
```

### AmneziaWG Runtime Stack (AWG 1.0 – 3.1)

Amnezia VPN manages tunnels via `awg-quick` pinned to userspace **`amneziawg-go`** (avoiding legacy `amneziawg-dkms` kernel modules that silently drop AWG 2.0/3.1 parameters). Install both runtime binaries if not already present:

- **Fedora**: `amneziawg-tools` + `amneziawg-go` (v3.1+) from [amnezia-vpn/amneziawg-tools](https://github.com/amnezia-vpn/amneziawg-tools) / [amnezia-vpn/amneziawg-go](https://github.com/amnezia-vpn/amneziawg-go) or COPR.
- **Ubuntu / Debian**: `amneziawg-tools` + `amneziawg-go` via PPA or built from upstream Go/C sources.
- **Arch Linux**: `amneziawg-tools` and `amneziawg-go` from AUR.

Verify your runtime stack:

```bash
awg --version && amneziawg-go --version
```

### Uninstall

```bash
# Fedora
sudo dnf remove amnezia-vpn

# Ubuntu / Debian
sudo apt remove amnezia-vpn

# Arch Linux
sudo pacman -R amnezia-vpn
```

---

## Build from Source

Requires **Rust >= 1.85** (`edition = "2024"`), **GTK4 >= 4.14**, and **libadwaita >= 1.5**.

```bash
cargo build --release --locked
sudo ./install-system.sh
```

To build distribution packages locally (`packaging/build-rpm`, `packaging/build-deb`, `packaging/build-arch`), see [docs/PACKAGING.md](docs/PACKAGING.md).

---

## Documentation & LLM-Friendly Development

This repository is structured for independent maintenance by both human contributors and AI coding agents:

| Guide | Purpose |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Canonical reference for AI coding agents (invariants, sharp edges, verification commands) |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crate layout, `vpn://` parser, AWG 3.1 preflight, helper protocol, split-tunneling & Kill Switch |
| [DESIGN.md](DESIGN.md) | GTK4 / libadwaita design contract, semantic tokens, filled-outline symbolic icon rules |
| [docs/PACKAGING.md](docs/PACKAGING.md) | Building RPM, DEB, and Arch packages and cutting releases |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Dev setup, test suite, and headless `gtk4-broadwayd` screenshot capture |

---

## FAQ

- **Is it compatible with official AmneziaVPN keys and servers?**
  Yes. You can import standard `vpn://` share links generated by AmneziaVPN as well as raw AmneziaWG / WireGuard `.conf` files across **AWG 1.0, 1.5, 2.0, and 3.1**.
- **Does it work on Wayland, GNOME, KDE Plasma, Hyprland, and Sway?**
  Yes. The UI is native GTK4 / libadwaita (Wayland-first, X11 supported) and the system tray uses the modern D-Bus `StatusNotifierItem` protocol (`ksni`), requiring no GTK3 or X11 tray hacks.
- **How does split tunneling handle large IP/CIDR lists (e.g. 10,000+ subnets)?**
  Blacklist mode loads routes into a dedicated kernel LC-trie routing table (`table 51821`) with a single `ip rule`, and Whitelist mode uses batched `ip -batch` `route replace`. Both tear down in **O(1)** time (< 5 ms) without freezing the system or leaving stale `awg*` interfaces behind.

---

## License

MIT — see [LICENSE](LICENSE).
