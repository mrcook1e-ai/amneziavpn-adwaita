<h1 align="center">
  <img src="assets/brand/header.svg" alt="Amnezia VPN — Нативный GTK4 / libadwaita клиент для AmneziaWG" width="100%">
</h1>

<p><a href="README.md">English</a> · <strong>Русский</strong></p>

<p>
  <a href="https://github.com/mrcook1e-ai/amneziavpn-adwaita/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/mrcook1e-ai/amneziavpn-adwaita/ci.yml?branch=master&style=flat-square&label=ci&labelColor=2A2A2A" alt="Статус CI"></a>
  <a href="https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases"><img src="https://img.shields.io/badge/packages-RPM%20%7C%20DEB%20%7C%20Arch-050505?style=flat-square&labelColor=2A2A2A" alt="Пакеты: RPM, DEB, Arch"></a>
  <img src="https://img.shields.io/badge/stack-Rust%20%7C%20GTK4%20%7C%20libadwaita-050505?style=flat-square&labelColor=2A2A2A" alt="Rust, GTK4, libadwaita">
  <img src="https://img.shields.io/badge/protocol-AWG%201.0%E2%80%933.1-050505?style=flat-square&labelColor=2A2A2A" alt="AWG 1.0–3.1">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-050505?style=flat-square&labelColor=2A2A2A" alt="Лицензия MIT"></a>
</p>

<p>
  <a href="docs/README.md">Документация</a> ·
  <a href="docs/ARCHITECTURE.md">Архитектура</a> ·
  <a href="DESIGN.md">Дизайн</a> ·
  <a href="AGENTS.md">Гайд для LLM</a> ·
  <a href="docs/PACKAGING.md">Сборка пакетов</a> ·
  <a href="CONTRIBUTING.md">Участие в разработке</a>
</p>

---

**Amnezia VPN** (`amneziavpn-adwaita`) — быстрый и лёгкий нативный клиент **AmneziaWG (AWG 1.0–3.1)** и **WireGuard** для Linux (Wayland и X11) на **Rust + GTK4 / libadwaita**. Нативная альтернатива тяжёлым Qt/Electron VPN-клиентам для GNOME, KDE и тайлинговых WM: импорт ссылок `vpn://` и `.conf`, раздельное туннелирование `O(1)`, Kill Switch (IPv4/IPv6), телеметрия из `sysfs`, нативный D-Bus трей и готовые пакеты для **Fedora (RPM)**, **Ubuntu и Debian (DEB)** и **Arch Linux**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/main-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/main-light.png">
    <img src="assets/screenshots/main-dark.png" alt="Главный экран Amnezia VPN" width="100%">
  </picture>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/main-light.png" alt="Адаптивная светлая тема" width="100%">
      <p align="center"><sub>Адаптивная светлая и тёмная тема Libadwaita</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/routing-dark.png" alt="Маршрутизация, DNS и Kill Switch" width="100%">
      <p align="center"><sub>Раздельное туннелирование, пресеты DNS и Kill Switch</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/screenshots/details-dark.png" alt="Детали профиля со скрытыми ключами" width="100%">
      <p align="center"><sub>Параметры профиля, маскировка ключей и копирование .conf</sub></p>
    </td>
    <td width="50%">
      <img src="assets/screenshots/logs-dark.png" alt="Просмотр логов и journald" width="100%">
      <p align="center"><sub>Живые логи JSONL + journald с фильтрацией по уровням</sub></p>
    </td>
  </tr>
</table>

---

## Возможности

- **Нативный Rust + GTK4 / libadwaita**: Мгновенный запуск, минимальное потребление RAM, без Python и GTK3.
- **Полная поддержка AmneziaWG 1.0 – 3.1**: Автоопределение версии протокола (`WG`, `AWG 1.0`, `1.5`, `2.0`, `3.1`) и preflight-проверка `amneziawg-go` / `awg-quick`.
- **Импорт в один клик**: Вставка ссылок `vpn://` или выбор `.conf`-файлов во встроенной панели без лишних модальных окон.
- **Раздельное туннелирование и Kill Switch**: Режимы «Весь трафик», «Белый список» и «Чёрный список» через быстрый пакетный `ip -batch` (`ip rule` с приоритетом 50), пресеты DNS (`Cloudflare`, `Quad9`, `Google`, `AdGuard`, свой) и защита от утечек `AMZ_KILLSWITCH`.
- **Живая телеметрия**: Счётчики трафика напрямую из `/sys/class/net` без форков, время последнего handshake, аптайм и плавный Bézier-график скорости.
- **Нативный D-Bus трей**: Реализован через `ksni` (`StatusNotifierItem`) — работает в GNOME (AppIndicator), KDE Plasma, Hyprland/Waybar и Sway (`amnezia-vpn --minimized`).
- **Безопасность по умолчанию**: Атомарное сохранение профилей с правами `0600`, маскировка приватных ключей в интерфейсе и изолированный хелпер `/usr/libexec/amnezia-vpn-helper` через `sudo -n`.

---

## Установка (`x86_64` / `amd64`)

Готовые пакеты для Fedora, Ubuntu, Debian и Arch Linux публикуются в каждом [GitHub Release](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases) вместе с контрольными суммами `SHA256SUMS.txt`.

### Fedora (41+)

Скачайте `amnezia-vpn-<версия>-1.fc*.x86_64.rpm` со страницы [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo dnf install ./amnezia-vpn-*.x86_64.rpm
```

### Ubuntu 24.04 LTS / Debian 13 (Trixie)

Скачайте соответствующий `.deb` (`ubuntu24.04` или `debian13`) со страницы [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo apt install ./amnezia-vpn_*_amd64.deb
```

### Arch Linux

Скачайте `amnezia-vpn-<версия>-1-x86_64.pkg.tar.zst` со страницы [Releases](https://github.com/mrcook1e-ai/amneziavpn-adwaita/releases):

```bash
sudo pacman -U ./amnezia-vpn-*.pkg.tar.zst
```

Или соберите локально из готового `PKGBUILD`:

```bash
cd packaging/arch
makepkg -si
```

### Зависимости AmneziaWG (AWG 1.0 – 3.1)

Amnezia VPN поднимает туннели через `awg-quick` с принудительным использованием userspace **`amneziawg-go`** (чтобы устаревшие модули ядра `amneziawg-dkms` не отбрасывали параметры AWG 2.0/3.1). Убедитесь, что в системе установлены:

- **Fedora**: `amneziawg-tools` + `amneziawg-go` (v3.1+) из [amnezia-vpn/amneziawg-tools](https://github.com/amnezia-vpn/amneziawg-tools) / [amnezia-vpn/amneziawg-go](https://github.com/amnezia-vpn/amneziawg-go) или COPR.
- **Ubuntu / Debian**: `amneziawg-tools` + `amneziawg-go` из PPA или собранные из исходников.
- **Arch Linux**: `amneziawg-tools` и `amneziawg-go` из AUR.

Проверка стека:

```bash
awg --version && amneziawg-go --version
```

### Удаление

```bash
# Fedora
sudo dnf remove amnezia-vpn

# Ubuntu / Debian
sudo apt remove amnezia-vpn

# Arch Linux
sudo pacman -R amnezia-vpn
```

---

## Сборка из исходников

Требуются **Rust >= 1.85** (`edition = "2024"`), **GTK4 >= 4.14** и **libadwaita >= 1.5**.

```bash
cargo build --release --locked
sudo ./install-system.sh
```

Инструкции по локальной сборке пакетов (`.rpm`, `.deb`, `.pkg.tar.zst`) — в [docs/PACKAGING.md](docs/PACKAGING.md).

---

## Документация и развитие с помощью LLM

Репозиторий подготовлен для независимого развития как людьми, так и ИИ-агентами:

| Документ | Назначение |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Главный справочник для AI-агентов (инварианты, подводные камни, команды проверки) |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Архитектура крейтов, парсер `vpn://`, preflight AWG 3.1, протокол хелпера, split-tunneling и Kill Switch |
| [DESIGN.md](DESIGN.md) | Дизайн-контракт GTK4 / libadwaita, семантические токены, правила filled-outline иконок |
| [docs/PACKAGING.md](docs/PACKAGING.md) | Сборка RPM, DEB и Arch-пакетов и публикация релизов |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Настройка окружения, тесты и снятие скриншотов через `gtk4-broadwayd` |

---

## Частые вопросы (FAQ)

- **Совместим ли клиент с ключами из официального AmneziaVPN?**
  Да. Поддерживаются стандартные ссылки `vpn://` из официального клиента AmneziaVPN и обычные `.conf`-файлы для всех версий протокола — **AWG 1.0, 1.5, 2.0 и 3.1**.
- **Работает ли на Wayland, GNOME, KDE Plasma, Hyprland и Sway?**
  Да. Интерфейс написан на нативном GTK4 / libadwaita (Wayland и X11), а системный трей использует современный протокол D-Bus `StatusNotifierItem` (`ksni`) без GTK3 и X11-костылей.
- **Как работает раздельное туннелирование на больших списках подсетей (10 000+ CIDR)?**
  Режим Blacklist загружает подсети в выделенную таблицу маршрутизации ядра (`table 51821`, LC-trie) с одним `ip rule`, а Whitelist использует пакетный `ip -batch` `route replace`. Отключение в обоих режимах выполняется за **O(1)** (< 5 мс) без зависаний и «мёртвых» интерфейсов `awg*`.

---

## Лицензия

MIT — подробнее в [LICENSE](LICENSE).
