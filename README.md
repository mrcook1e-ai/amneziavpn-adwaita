# AmneziaVPN (amnezia-adwaita)

GTK4 + libadwaita клиент для AmneziaWG на Rust. Linux-only, тонкая обёртка над `awg-quick`.

## Что умеет

- Импорт `vpn://…` ключей и `.conf` профилей AmneziaWG (1.0 / 1.5 / 2.0 / 3.1)
- Список профилей и настройки сервера (split tunneling, DNS, Kill Switch)
- Connect / Disconnect через privileged helper (`sudo -n` / Polkit)
- Прямой опрос статуса туннеля и счётчиков трафика из sysfs
- Нативный D-Bus трей (`StatusNotifierItem` через `ksni`, без GTK3 и `libayatana-appindicator`)
- Хранение профилей в `~/.config/amnezia-adwaita/profiles.json` (с автоматическим чтением legacy `~/.config/amneziette/profiles.json` при отсутствии нового файла)

## Установка (Fedora RPM)

```sh
# собрать из исходников
packaging/build-rpm

# поставить
sudo dnf install ./dist/rpm/$(uname -m)/amnezia-vpn-*.rpm
```

### Требования к AmneziaWG-стеку (AWG 3.1)

Нужны **только для профилей AWG 3.1**. С пакетами Fedora (`amneziawg-tools`
1.0.x) клиент работает — просто без 3.1: профили 1.0 / 1.5 / 2.0 поднимаются
как обычно, а 3.1 отклоняется до запуска туннеля с указанием, какой бинарь
устарел. Поэтому RPM не требует `>= 3.1` жёстко: такой пакет было бы
невозможно установить, ведь 3.1 не собирает ни один дистрибутив.

Для 3.1 пакеты Fedora **непригодны**: `amneziawg-tools` 1.0.x не знает ключей
`HeaderProtectionKey`, `RandomTrailers`, `DisableCookies` и диапазонного
`PersistentKeepalive`, а `amneziawg-dkms` 1.0.x — это ядро AWG 1.0-эры.
Ставьте стек из исходников:

```sh
# data plane: amneziawg-go v3.1 (go >= 1.25)
git clone --branch v3.1.20260828 https://github.com/amnezia-vpn/amneziawg-go
cd amneziawg-go && make && sudo install -m0755 amneziawg-go /usr/local/bin/

# control plane: amneziawg-tools master (awg / awg-quick)
git clone https://github.com/amnezia-vpn/amneziawg-tools
cd amneziawg-tools/src && make && sudo make install PREFIX=/usr

# убрать 1.0-модуль, иначе awg-quick предпочтёт его userspace-ядру
sudo dnf remove -y amneziawg-dkms
```

Проверка: `awg --version` и `amneziawg-go --version` должны показать `v3.1.x`.
Ядро v3 обратно совместимо — один бинарь обслуживает конфиги 1.0 / 1.5 / 2.0 / 3.1.
Helper пинит data plane через `WG_QUICK_USERSPACE_IMPLEMENTATION=amneziawg-go`
и намеренно не делает `modprobe amneziawg`.

Пакет ставит:

- GUI: `/usr/bin/amnezia-vpn`
- helper: `/usr/libexec/amnezia-vpn-helper`
- polkit + sudoers
- desktop entry + icons + AppStream metainfo

## Запуск из исходников

```sh
sudo dnf install -y cargo rust gtk4-devel libadwaita-devel pkgconf-pkg-config polkit sudo
# amneziawg-tools/amneziawg-go — из исходников, см. раздел выше
sudo ./install-system.sh   # helper + polkit + sudoers + icons + desktop entry
cargo build --release
cargo run --release
```

## Сборка RPM

```sh
packaging/build-rpm
# артефакты: dist/rpm/<arch>/*.rpm и dist/rpm/*.src.rpm
```

## Архитектура

- `crates/amnezia-adwaita-core` — декодер `vpn://…`, парсер конфигов, хранилище профилей, логирование, preflight и управление туннелем через helper/sysfs
- `crates/amnezia-adwaita` — GTK4 / libadwaita GUI и нативный D-Bus трей (`ksni`)
- `helper/amnezia-vpn-helper` — privileged root helper для `awg-quick` и маршрутизации
- `packaging/amnezia-vpn.spec` — Fedora RPM spec
