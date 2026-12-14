# Amnezia VPN GTK4 / Libadwaita Design Contract

## 1. Visual Language & Adaptive Tokens
Amnezia VPN is designed as a native GNOME / GTK4 application using Libadwaita primitives.
All visual styling strictly relies on Libadwaita semantic theme variables to support light and dark system themes adaptively:
- **Window background & foreground**: `@window_bg_color`, `@window_fg_color`
- **Accent actions**: `@accent_color`, `@accent_bg_color`, `@accent_fg_color`
- **Destructive actions**: `@destructive_color`, `@destructive_bg_color`, `@destructive_fg_color`
- **Status indicators**: `@success_color`, `@warning_color`, `@error_color`
- **Cards & containers**: Built-in Libadwaita `.card` CSS class combined with custom `.amz-*` utility classes.

**Constraints:**
- No hard-coded hex or RGB palettes that break dark/light mode switching.
- No external web fonts or non-native font loading; relies on GTK Pango font stack (`monospace`, `.title-2`, `.caption`, `.heading`).
- No non-native decorative shadow or elevation effects.

## 2. Keyboard Accessibility & Focus Rules
Keyboard navigation is a first-class requirement across all views:
- **Visible Focus Outlines**: All interactive action controls (`Gtk.Button`, `Adw.ActionRow`, `Gtk.ListBoxRow`) exhibit a high-contrast focus ring using `@accent_color` (`outline: 2px solid @accent_color`).
- **Destructive Controls (`.amz-del-btn`)**: Delete action buttons inside server rows remain hidden by default during cursor movement (`opacity: 0`), but become fully visible (`opacity: 1`) and display a clear red outline (`outline: 2px solid @destructive_color`) whenever keyboard focus (`:focus`, `:focus-visible`) lands on them.
- **Row Navigation**: Server list rows (`.amz-server-row`) handle `:focus-visible` to ensure keyboard users can tab and activate entries cleanly.

## 3. Responsive & Narrow-Layout Rules
The UI scales gracefully across standard window sizes and small mobile/tiling views:
- **Adaptive Containers**: Dashboard (`Cockpit`) and `RoutingPage` content are wrapped in `Adw.Clamp` (max-width 700px / 860px) to prevent stretched layouts on wide screens.
- **ViewSwitcherBar**: Automatically reveals a bottom navigation bar when header space becomes restricted (`Adw.ViewSwitcherTitle` notify::title-visible integration).
- **Metric Tiles**: Arranged inside `Gtk.FlowBox` to wrap metric cards (`.amz-tile`) onto multiple lines when the sidebar or pane width is narrow.

## 4. Secret Display Policy
Sensitive cryptographic and profile parameters are handled securely:
- **Key Truncation**: Public keys and secrets (e.g. `Peer.PublicKey`, `Interface.PrivateKey`) are truncated in the middle (`xxxx...yyyy`) in details lists to prevent accidental visual exposure.
- **Selectable Read-Only Fields**: Action row subtitles (`row.amz-mono-row subtitle`) permit text selection for copying without allowing accidental mutation.
- **No Modal Dialogs**: Import and configuration actions use inline revealers (`Gtk.Revealer`) and inline view stacks rather than intrusive modal dialogs.

## 5. Motion & Transition Rules
- **State Animations**: Subdued, native GTK transitions (150ms linear/ease opacity transitions for hover/focus states, standard `Adw.ViewStack` and `Gtk.Stack` crossfades).
- **No Decorative Slop Motion**: Animations exclusively convey state transitions (connecting spinners, revealer slide downs, traffic graph updates).

## 6. Accepted Debt & UI Scope Boundaries
- **Traffic Sparkline**: Custom drawing on `Gtk.DrawingArea` via Cairo (`Sparkline`), using semi-transparent RGBA tints derived from neutral system grey and copper/mint accents for readability across dark/light themes.
- **External CLI Status**: `resolvectl` and `awg` CLI queries operate asynchronously or on throttled polling intervals to preserve GTK main loop performance.
