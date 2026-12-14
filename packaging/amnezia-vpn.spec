# The version literal lives in Cargo.toml alone. Refuse to build rather
# than stamping a placeholder: an RPM labelled 0.0.0 is worse than no RPM.
%{!?appver: %{error:appver is not defined — build via packaging/build-rpm}}

# Cargo already strips release binaries via [profile.release]; skip extra
# -debuginfo/-debugsource subpackages in release builds.
%global debug_package %{nil}

Name:           amnezia-vpn
Version:        %{appver}
Release:        1%{?dist}
Summary:        GTK4 / libadwaita client for AmneziaWG VPN connections
License:        MIT

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  pkgconfig

# No version floor on purpose. AWG 3.1 keys (HeaderProtectionKey,
# RandomTrailers, …) do need tools >= 3.1, but no distribution ships that yet —
# pinning it here would make this package uninstallable everywhere, while
# 1.0.x still runs every 1.0 / 1.5 / 2.0 profile correctly. The floor is
# enforced per profile at runtime by tunnel preflight, which can say which
# binary is too old instead of blocking the install outright.
Requires:       amneziawg-tools
Requires:       gtk4
Requires:       iproute
Requires:       libadwaita
Requires:       polkit
Requires:       sudo

Source0:        %{name}-%{version}.tar.gz

%description
Amnezia VPN is a GTK4 and libadwaita desktop client for AmneziaWG VPN profiles.
It installs a privileged helper, Polkit metadata, and a sudoers rule to manage
the local AmneziaWG tunnel.

%prep
%autosetup

%build
cargo build --release --offline --locked

%install
install -Dpm 0755 target/release/amnezia-vpn \
    %{buildroot}%{_bindir}/amnezia-vpn

install -Dpm 0755 helper/amnezia-vpn-helper \
    %{buildroot}%{_libexecdir}/amnezia-vpn-helper
install -Dpm 0644 data/org.amnezia.vpn.policy \
    %{buildroot}%{_datadir}/polkit-1/actions/org.amnezia.vpn.policy
install -Dpm 0644 polkit/50-amnezia-vpn.rules \
    %{buildroot}%{_sysconfdir}/polkit-1/rules.d/50-amnezia-vpn.rules
install -Dpm 0440 sudoers/amnezia-vpn \
    %{buildroot}%{_sysconfdir}/sudoers.d/amnezia-vpn
install -Dpm 0644 data/org.amnezia.vpn.desktop \
    %{buildroot}%{_datadir}/applications/org.amnezia.vpn.desktop
install -Dpm 0644 data/org.amnezia.vpn.metainfo.xml \
    %{buildroot}%{_datadir}/metainfo/org.amnezia.vpn.metainfo.xml
install -Dpm 0644 data/icons/org.amnezia.vpn.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn.svg
install -Dpm 0644 data/icons/org.amnezia.vpn-dark.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-dark.svg
install -Dpm 0644 data/icons/org.amnezia.vpn-symbolic.svg \
    %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/org.amnezia.vpn-symbolic.svg
install -Dpm 0644 data/icons/org.amnezia.vpn-tray.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-tray.svg
install -Dpm 0644 data/icons/org.amnezia.vpn-tray-dark.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-tray-dark.svg

%files
%license LICENSE
%doc README.md
%{_bindir}/amnezia-vpn
%{_libexecdir}/amnezia-vpn-helper
%{_datadir}/applications/org.amnezia.vpn.desktop
%{_datadir}/metainfo/org.amnezia.vpn.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn.svg
%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-dark.svg
%{_datadir}/icons/hicolor/symbolic/apps/org.amnezia.vpn-symbolic.svg
%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-tray.svg
%{_datadir}/icons/hicolor/scalable/apps/org.amnezia.vpn-tray-dark.svg
%{_datadir}/polkit-1/actions/org.amnezia.vpn.policy
%config(noreplace) %{_sysconfdir}/polkit-1/rules.d/50-amnezia-vpn.rules
%config(noreplace) %{_sysconfdir}/sudoers.d/amnezia-vpn

%preun
if [ $1 -eq 0 ]; then
    # Teardown any active AWG tunnels and cleanup system configuration upon package uninstall
    %{_libexecdir}/amnezia-vpn-helper clean-stale >/dev/null 2>&1 || true
fi

%changelog
* Mon Dec 14 2026 mrcook1e - 0.4.0-1
- Rewrite client in Rust (amneziavpn-adwaita) using gtk4-rs and libadwaita
- Redesign dashboard, routing, details, and logs UI with Tabler symbolic icons
- Replace GTK3 AppIndicator tray with native D-Bus StatusNotifierItem (ksni)
- Read tunnel status and traffic counters directly from sysfs
- Take package version from Cargo.toml via the appver macro

* Sat Aug 29 2026 mrcook1e - 0.3.0-1
- Rework navigation: connection-only window, server settings behind a gear
  button, logs / maintenance / about behind the main menu
- Add About dialog with application version and AmneziaWG stack summary
- Take the package version from pyproject.toml via the appver macro

* Fri Aug 28 2026 mrcook1e - 0.2.1-1
- Fix AWG 3.0 URL-safe Base64 and container format import
- Fix infinite loop bug during .vpn file import
- Add clean-stale AWG interfaces command and GUI button
- Add AppStream metainfo for GNOME Software / AppMarket
- Add preun script to teardown AWG interfaces and clean stale configuration

* Fri Aug 28 2026 mrcook1e - 0.2.0-1
- Add AmneziaWG 3.0 parameters support
- Add AppStream metainfo for GNOME Software / AppMarket
- Add preun script to teardown AWG interfaces and clean stale configuration
- Fix infinite loop bug during .vpn file import

* Thu Jul 30 2026 mrcook1e - 0.1.0-1
- Initial Fedora package
