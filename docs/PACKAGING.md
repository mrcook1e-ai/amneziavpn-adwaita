# Packaging & Releases

**Amnezia VPN** ships native system packages for **Fedora (`.rpm`)**, **Ubuntu 24.04 & Debian 13 (`.deb`)**, and **Arch Linux (`.pkg.tar.zst` / `PKGBUILD`)**.

All packages install the same file layout:

| Installed path | Mode | Purpose |
| --- | --- | --- |
| `/usr/bin/amnezia-vpn` | `0755` | Rust GTK4 / libadwaita binary |
| `/usr/libexec/amnezia-vpn-helper` | `0755` | Root tunnel helper (`awg-quick` + `amneziawg-go`) |
| `/etc/sudoers.d/amnezia-vpn` | `0440` | `NOPASSWD` rule limited to the helper |
| `/etc/polkit-1/rules.d/50-amnezia-vpn.rules` | `0644` | Polkit rule for `%wheel` / `%sudo` |
| `/usr/share/polkit-1/actions/org.amnezia.vpn.policy` | `0644` | Polkit action definition |
| `/usr/share/applications/org.amnezia.vpn.desktop` | `0644` | Desktop launcher |
| `/usr/share/metainfo/org.amnezia.vpn.metainfo.xml` | `0644` | AppStream metadata & changelog |
| `/usr/share/icons/hicolor/*/apps/org.amnezia.vpn*.svg` | `0644` | App, dark, symbolic, and tray icons |

---

## 1. Building Locally

### Fedora (`.rpm`)

```bash
sudo dnf install -y rpm-build rust cargo gtk4-devel libadwaita-devel pkgconf-pkg-config
packaging/build-rpm
# Output: dist/rpm/x86_64/amnezia-vpn-<version>-1.fc*.x86_64.rpm
```

`packaging/build-rpm` vendors Rust dependencies via `cargo vendor --locked` into a staged tarball and invokes `rpmbuild -ba packaging/amnezia-vpn.spec`. If you use a local `rustup` toolchain without Fedora's `rust`/`cargo` RPMs, it verifies GTK4/libadwaita headers via `pkg-config` and passes `--nodeps` automatically.

### Ubuntu 24.04 LTS / Debian 13 Trixie (`.deb`)

> **Rust version note**: The workspace uses Rust `edition = "2024"` (requires Rust >= 1.85). On Ubuntu 24.04, install stable Rust via `rustup` instead of the older `apt` `rustc` package.

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config dpkg-dev libgtk-4-dev libadwaita-1-dev
# Ensure Rust >= 1.85 via rustup is on PATH
packaging/build-deb ubuntu24.04   # or: packaging/build-deb debian13
# Output: dist/deb/amnezia-vpn_<version>-1~ubuntu24.04_amd64.deb
```

### Arch Linux (`.pkg.tar.zst` / `PKGBUILD`)

```bash
sudo pacman -S --needed base-devel rust gtk4 libadwaita pkgconf
packaging/build-arch
# Output: dist/arch/amnezia-vpn-<version>-1-x86_64.pkg.tar.zst
```

Or build directly from a tagged release using `packaging/arch/PKGBUILD`:

```bash
cd packaging/arch
makepkg -si
```

---

## 2. Cutting a Release

1. Update the version in **all three** files:
   - `Cargo.toml` (`[workspace.package] version`)
   - `data/org.amnezia.vpn.metainfo.xml` (add a `<release version="X.Y.Z" date="YYYY-MM-DD">` block — its `<p>` elements become the GitHub Release body via `packaging/release-notes`)
   - `packaging/arch/PKGBUILD` (`pkgver=X.Y.Z`)
2. Verify consistency and tests:
   ```bash
   packaging/check-version X.Y.Z
   packaging/release-notes X.Y.Z
   RUSTFLAGS="-D warnings" cargo test --release --workspace
   ```
3. Commit, tag, and push:
   ```bash
   git tag -a vX.Y.Z -m "Release vX.Y.Z"
   git push origin master --tags
   ```

The [`.github/workflows/release.yml`](../.github/workflows/release.yml) workflow automatically:
- Verifies tag/version consistency, runs `cargo test` and `cargo clippy -- -D warnings`.
- Builds Fedora `.rpm`, Ubuntu 24.04 `.deb`, Debian 13 `.deb`, and Arch `.pkg.tar.zst` in parallel.
- Publishes a GitHub Release containing all binary packages, `PKGBUILD`, `amnezia-vpn.install`, and `SHA256SUMS.txt`.
