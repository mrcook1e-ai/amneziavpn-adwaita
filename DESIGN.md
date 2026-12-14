# Amnezia VPN — GTK4 / Libadwaita Design Contract

## 1. Visual Language & Adaptive Tokens

**Amnezia VPN** is a native GNOME / GTK4 application built with Libadwaita primitives (`gtk4 4.14+`, `libadwaita 1.5+`).
All styling relies strictly on Libadwaita semantic theme variables so light and dark themes adapt cleanly:

- **Window & surfaces**: `@window_bg_color`, `@window_fg_color`, `@view_bg_color`, `@card_bg_color`
- **Accent actions**: `@accent_color`, `@accent_bg_color`, `@accent_fg_color`
- **Destructive actions**: `@destructive_color`, `@destructive_bg_color`, `@destructive_fg_color`
- **Semantic status**: `@success_color`, `@warning_color`, `@error_color`
- **Cards & containers**: Libadwaita `.card`, `.boxed-list`, `.property`, and scoped `.amz-*` classes in `crates/amneziavpn-adwaita/resources/style.css`.

**Constraints:**
- No hard-coded hex/RGB backgrounds or text colors that break light/dark switching.
- No custom web fonts — use the system GTK/Pango stack (`monospace`, `.title-2`, `.heading`, `.caption`, `.dim-label`).
- No non-native decorative drop shadows or synthetic glassmorphism.

---

## 2. Layout Hierarchy

- **Navigation (`AdwNavigationSplitView`)**:
  - **Sidebar**: HeaderBar titled **Amnezia VPN**, inline import toggle (`GtkRevealer`), search entry, and compact server rows with status dot, server name, protocol subtitle, and hover/focus delete button.
  - **Main Pane (`Cockpit`)**: Wrapped in `AdwClamp` for comfortable reading width:
    1. **Hero Connection Card**: Status pill (`Connected` / `Connecting` / `Disconnected`) with live uptime, primary Connect/Disconnect CTA, and clickable info chips (Routing Mode, DNS, AWG Protocol) that open Settings directly on the relevant page.
    2. **2×2 Homogeneous Metric Grid**: `Endpoint`, `Tunnel IP`, `Download`, and `Upload` tiles with equal width/height and aligned tabular numbers.
    3. **Live Traffic Card**: Header with live RX/TX throughput readouts and a smooth Cairo cubic Bézier sparkline (`Sparkline`) with subtle vertical gradient fills.
- **Settings (`SettingsDialog` — `AdwDialog`)**:
  - `AdwViewSwitcher` switching between **Routing** (Full / Whitelist / Blacklist, compact DNS preset chip strip, Kill Switch `AdwSwitchRow`, auto-hidden IP/CIDR list in Full mode) and **Details** (editable profile name with apply button, `.property` metadata rows, masked secrets, Copy `.conf`).
- **Logs (`LogsDialog` — `AdwDialog`)**:
  - Compact `HeaderBar` housing Refresh, Copy, and Clear actions; linked severity filter toggles, search bar, colored level badges, and system journal integration.

---

## 3. Symbolic Icons (GTK4 Filled-Outline Rule)

Custom UI icons (`crates/amneziavpn-adwaita/src/icons.rs`) are derived from Tabler Icons re-weighted to **2.25 px** to match GNOME Adwaita's optical density on a `24×24` grid.

- **Critical GTK4 rule**: GTK4 overrides `fill: currentColor !important` on `-symbolic.svg` files. Therefore, **every icon MUST be pure filled-outline `<path fill="#222222"/>` geometry** with zero `stroke=` attributes.
- Icons are cached to `$XDG_CACHE_HOME/amneziavpn-adwaita/icons/hicolor/scalable/actions/` and loaded via `gtk::IconTheme::add_search_path`.

---

## 4. Keyboard Accessibility & Focus Rules

- Every interactive control (`GtkButton`, `AdwActionRow`, `GtkListBoxRow`, clickable chips) displays a high-contrast focus ring (`outline: 2px solid @accent_color`).
- Destructive row controls (`.amz-del-btn`) stay subtle at rest (`opacity: 0`) and become fully visible (`opacity: 1`) with `@destructive_color` focus outlines on hover or keyboard focus (`:focus`, `:focus-visible`).

---

## 5. Secret Display Policy

- Cryptographic secrets (`PrivateKey`, `PresharedKey`) are truncated/masked by default in **Details** and revealed only via an explicit eye toggle (`amz-eye-symbolic` / `amz-eye-off-symbolic`).
- Secrets are never logged to `log.jsonl`, `journalctl`, or `AdwToast` notifications.
- Import happens inline via `GtkRevealer` rather than intrusive modal dialogs.

---

## 6. Motion & Responsiveness

- Transitions are restrained and functional (150ms opacity/hover fades, `GtkRevealer` slide, standard `AdwViewStack` crossfade, connecting spinner).
- All subprocess and network probes run off the GTK main thread; sysfs statistics polling keeps the UI smooth at low CPU overhead.
