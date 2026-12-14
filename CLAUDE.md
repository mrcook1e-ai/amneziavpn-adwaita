# CLAUDE.md

See **[AGENTS.md](AGENTS.md)** for the full architecture map, invariants, security rules, GTK4 symbolic icon requirements, and packaging workflow.

## Quick Commands

```bash
# Test & check (warnings denied)
RUSTFLAGS="-D warnings" cargo test --release --workspace

# Lint
cargo clippy --workspace --all-targets -- -D warnings

# Version & script sanity
packaging/check-version 0.4.0
bash -n helper/amnezia-vpn-helper packaging/build-* packaging/check-version packaging/release-notes install-system.sh

# Headless UI screenshot capture (requires gtk4-broadwayd)
gtk4-broadwayd -u /tmp/amz-broadway.sock :11 &
AMZ_SCREENSHOT_DIR=/tmp/amz-shots GDK_BACKEND=broadway BROADWAY_DISPLAY=:11 \
  cargo test -p amneziavpn-adwaita --bin amnezia-vpn screenshot_capture::capture_ui_screenshots \
  -- --ignored --nocapture
```
