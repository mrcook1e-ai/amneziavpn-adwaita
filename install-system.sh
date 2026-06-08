#!/bin/bash
# One-shot system install: helper binary + polkit policy.
# Run once with sudo. After this the GUI works without password prompts.
set -e

cd "$(dirname "$0")"

install -D -m 0755 -o root -g root helper/amneziette-helper /usr/local/bin/amneziette-helper
install -D -m 0644 -o root -g root data/org.mrcook1e.amneziette.policy /usr/share/polkit-1/actions/org.mrcook1e.amneziette.policy
install -D -m 0644 -o root -g root polkit/50-amneziette.rules /etc/polkit-1/rules.d/50-amneziette.rules

echo "Installed:"
echo "  /usr/local/bin/amneziette-helper"
echo "  /usr/share/polkit-1/actions/org.mrcook1e.amneziette.policy"
echo "  /etc/polkit-1/rules.d/50-amneziette.rules"
echo
echo "Restarting polkit to pick up new rules..."
systemctl restart polkit
echo "Done."
