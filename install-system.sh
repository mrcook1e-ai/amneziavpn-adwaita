#!/bin/bash
# One-shot system install: helper binary + polkit policy.
# Run once with sudo. After this the GUI works without password prompts.
set -e

cd "$(dirname "$0")"

install -D -m 0755 -o root -g root helper/amneziette-helper /usr/local/bin/amneziette-helper
install -D -m 0644 -o root -g root data/org.mrcook1e.amneziette.policy /usr/share/polkit-1/actions/org.mrcook1e.amneziette.policy
install -D -m 0644 -o root -g root polkit/50-amneziette.rules /etc/polkit-1/rules.d/50-amneziette.rules
# sudoers: NOPASSWD for the helper — visudo-safe 0440 permissions
install -D -m 0440 -o root -g root sudoers/amneziette /etc/sudoers.d/amneziette

echo "Installed:"
echo "  /usr/local/bin/amneziette-helper"
echo "  /usr/share/polkit-1/actions/org.mrcook1e.amneziette.policy"
echo "  /etc/polkit-1/rules.d/50-amneziette.rules"
echo "  /etc/sudoers.d/amneziette  (sudo NOPASSWD)"
echo
systemctl restart polkit
echo "Done."
