# amneziette

GTK4 + libadwaita клиент для AmneziaWG. Linux-only, тонкая обёртка над `awg-quick`.

## Что умеет (MVP)

- Импорт `vpn://…` ключей из AmneziaVPN-панели
- Список профилей
- Connect / Disconnect (через `pkexec awg-quick`)
- Хранение в `~/.config/amneziette/profiles.json`

Не делает: деплой VPN на сервер, split tunneling по приложениям, трей. Это потом.

## Зависимости (Fedora 44)

```sh
sudo dnf install -y python3-gobject gtk4 libadwaita amneziawg-tools polkit
# опционально, для kernel-модуля (или живи на userspace amneziawg-go)
sudo dnf install -y amneziawg-dkms
```

## Запуск из исходников

```sh
python -m amneziette
```

## Архитектура

- `vpn_url.py` — декодер `vpn://…` (зеркало энкодера из [amneziawg-panel](../amneziawg-panel/internal/awg/amneziavpn.go))
- `tunnel.py` — обёртка над `awg-quick` через `pkexec`
- `store.py` — JSON-хранилище профилей
- `window.py` — главное окно (AdwApplicationWindow)
- `__main__.py` — entry point

## Дорожная карта

- [ ] Adw.ToastOverlay вместо `print("[toast]…")`
- [ ] Polkit policy file → один промпт на сессию вместо каждого toggle
- [ ] Realtime RX/TX в строке профиля (timer + `ip -s link`)
- [ ] AppIndicator-трей
- [ ] Split tunneling: редактор `AllowedIPs` / `PostUp` хуков
- [ ] Autostart профиля при логине
- [ ] Flatpak-сборка
