#!/bin/bash
# One-shot system install: helper + polkit + icon + .desktop entry.
# Run once with sudo. After this the GUI works without password prompts
# and appears in the GNOME application launcher.
set -e

cd "$(dirname "$0")"

# ── Privileged helper ──────────────────────────────────────────────────────
install -D -m 0755 -o root -g root helper/amnezia-vpn-helper \
    /usr/libexec/amnezia-vpn-helper

# ── Polkit / sudoers ───────────────────────────────────────────────────────
install -D -m 0644 -o root -g root data/org.amnezia.vpn.policy \
    /usr/share/polkit-1/actions/org.amnezia.vpn.policy
install -D -m 0644 -o root -g root polkit/50-amnezia-vpn.rules \
    /etc/polkit-1/rules.d/50-amnezia-vpn.rules
install -D -m 0440 -o root -g root sudoers/amnezia-vpn \
    /etc/sudoers.d/amnezia-vpn

# ── App icon (hicolor scalable + symbolic) ────────────────────────────────
# Main icon (light background) + dark variant (dark background).
# GNOME Shell picks -dark automatically when the system theme is dark.
install -D -m 0644 -o root -g root data/icons/org.amnezia.vpn.svg \
    /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn.svg
install -D -m 0644 -o root -g root data/icons/org.amnezia.vpn-dark.svg \
    /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-dark.svg
# Symbolic icon — recolorable for tray/menus/high-contrast mode.
install -D -m 0644 -o root -g root data/icons/org.amnezia.vpn-symbolic.svg \
    /usr/share/icons/hicolor/symbolic/apps/org.amnezia.vpn-symbolic.svg
# Tray glyph — pure silhouette (no background). Two variants:
#   -tray       = white, shown when connected (bright/active)
#   -tray-dark  = dark grey, shown when disconnected (muted)
install -D -m 0644 -o root -g root data/icons/org.amnezia.vpn-tray.svg \
    /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-tray.svg
install -D -m 0644 -o root -g root data/icons/org.amnezia.vpn-tray-dark.svg \
    /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-tray-dark.svg
gtk-update-icon-cache -f -t /usr/share/icons/hicolor/ 2>/dev/null || true

# ── Desktop entry ──────────────────────────────────────────────────────────
install -D -m 0644 -o root -g root data/org.amnezia.vpn.desktop \
    /usr/share/applications/org.amnezia.vpn.desktop
update-desktop-database /usr/share/applications/ 2>/dev/null || true

echo "Installed:"
echo "  /usr/libexec/amnezia-vpn-helper"
echo "  /usr/share/polkit-1/actions/org.amnezia.vpn.policy"
echo "  /etc/polkit-1/rules.d/50-amnezia-vpn.rules"
echo "  /etc/sudoers.d/amnezia-vpn  (sudo NOPASSWD)"
echo "  /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn.svg"
echo "  /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-dark.svg"
echo "  /usr/share/icons/hicolor/symbolic/apps/org.amnezia.vpn-symbolic.svg"
echo "  /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-tray.svg"
echo "  /usr/share/icons/hicolor/scalable/apps/org.amnezia.vpn-tray-dark.svg"
echo "  /usr/share/applications/org.amnezia.vpn.desktop"
echo
systemctl restart polkit
echo "Done. Amnezia VPN will appear in GNOME launcher after the next login or"
echo "immediately if you run:  killall -SIGUSR2 gnome-shell"
