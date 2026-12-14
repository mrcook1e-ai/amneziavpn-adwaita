# Amnezia VPN — навигация, версионирование, релизный CI

Дата: 2026-08-29. Статус: утверждено, готово к планированию.

## Проблема

Правая панель окна — `Adw.ViewStack` с четырьмя вкладками: Dashboard, Details,
Routing, Logs. Вкладки разного уровня: первые три относятся к **выбранному
серверу**, а Logs — глобальный журнал приложения. Кнопка «Clean stale
interfaces» висит отдельной иконкой в шапке, хотя тоже глобальная. Версии
приложения не видно нигде, а сама версия продублирована в `pyproject.toml`
и в `packaging/amnezia-vpn.spec` и может разъехаться. Релизы собираются
только вручную через `packaging/build-rpm`.

Три независимых подсистемы, делаются последовательно: навигация → версия и
About → CI.

---

## 1. Навигация

### Целевая структура

```
┌──────────────┬──────────────────────────────────────┐
│ +  Amnezia VPN│  Oleg · Ноутбук              ⚙   ☰   │
├──────────────┼──────────────────────────────────────┤
│ ● Финляндия  │  vpn.4ch.me:51824        AWG 2.0     │
│ ● Oleg·Ноутб.│  Online            [ Disconnect ]    │
│              │  ┌ Received ┐┌ Sent ┐┌ Handshake ┐   │
│              │  └──────────┘└──────┘└───────────┘   │
│              │  ╱╲╱╲── график RX/TX ──╱╲╱╲─────     │
└──────────────┴──────────────────────────────────────┘
```

Главное окно показывает только состояние соединения. Всё настраиваемое —
за ⚙, всё глобальное — за ☰.

### Изменения в `window.py`

`_build_content()` переписывается:

- `Adw.ViewStack`, `Adw.ViewSwitcherTitle`, `Adw.ViewSwitcherBar` и обработчик
  `_on_view_stack_changed` удаляются.
- Остаётся внешний `Gtk.Stack` с двумя состояниями: `empty` (`Adw.StatusPage`
  «No server selected») и `profile` (`Cockpit` в `Gtk.ScrolledWindow`).
- Шапка: `Adw.HeaderBar` с `Adw.WindowTitle` (title = имя профиля,
  subtitle = `host:port`; при отсутствии выбора — «Amnezia VPN» без subtitle).
- `pack_end` в порядке: сначала `Gtk.MenuButton` (☰, `open-menu-symbolic`,
  `primary=True`) — он окажется крайним справа по HIG, затем `Gtk.Button`
  (⚙, `emblem-system-symbolic`, tooltip «Server settings»).
- Кнопка ⚙ и действие `win.server-settings` неактивны, пока
  `self.selected is None`.

Действия объявляются как `Gio.SimpleAction` на окне и переиспользуют
существующие обработчики:

| Действие | Что делает |
|---|---|
| `win.server-settings` | `ServerSettingsDialog.present(self)` |
| `win.logs` | `LogsDialog.present(self)` + `LogPage.refresh()` |
| `win.clean-stale` | существующий `_on_clean_stale_clicked` |
| `win.about` | `about.present_about(self)` |
| `win.quit` | `self.get_application().quit()` |

Меню (`Gio.Menu`) двумя секциями: `Logs` / `Clean stale interfaces` —
затем `About Amnezia VPN` / `Quit`.

### Новый `settings_dialog.py`

```python
class ServerSettingsDialog(Adw.PreferencesDialog):
    def __init__(self, routing: RoutingPage, details: DetailsPage) -> None
```

Диалог создаётся **один раз** в `MainWindow.__init__` и при каждом открытии
переоткрывается через `present(parent)` — страницы живут дольше диалога и
повторно в него не добавляются.

По сигналу `closed`:

1. `routing.flush_pending()` — отложенное сохранение настроек routing должно
   лечь на диск сразу при закрытии, а не ждать следующей операции с туннелем;
2. `details.remask_secrets()` — раскрытые `PrivateKey` / `PresharedKey` /
   `HeaderProtectionKey` не должны остаться видимыми при следующем открытии.

Существующий вызов `routing.flush_pending()` перед `build_conf`
в `_run_tunnel_operation` сохраняется — он страхует случай, когда пользователь
жмёт Connect, не закрыв диалог.

### Смена базового класса страниц

`RoutingPage` и `DetailsPage` переводятся с `Gtk.Box` на `Adw.PreferencesPage`.
Обе уже целиком собраны из `Adw.PreferencesGroup`, поэтому меняется контейнер,
а не содержимое: группы, которые сейчас добавляются в `Gtk.Box` через
`append()`, добавляются в страницу через `add()`.

- `DetailsPage`: `_placeholder` (`Adw.StatusPage` «No profile selected») и
  внешний `_content` удаляются — диалог открывается только при выбранном
  профиле, пустого состояния у него не бывает.
- `RoutingPage`: `_build_dns_section` / `_build_mode_section` /
  `_build_killswitch_section` / `_build_list_section` уже возвращают
  `Adw.PreferencesGroup` — меняется только способ их сборки.
- У обеих страниц выставляются `title` и `icon_name` — их показывает
  `Adw.PreferencesDialog` в своей навигации.

Публичные атрибуты и методы, на которые опираются существующие тесты
(`_iface_rows`, `_obf_rows`, `_meta_rows`, `_peer_rows`, `_obf_expander`,
`_raw_values`, `set_profile`, `remask_secrets`, `_toggle_secret`,
`_copy_field`, `flush_pending`), сохраняются без изменений.

**Это самая рискованная часть работы** — тесты `test_details_page.py`,
`test_details_awg31.py` и `test_routing_flush.py` должны остаться зелёными
без правок; если какой-то из них требует правки, это сигнал, что изменение
вышло за рамки смены контейнера.

### Новый `logs_dialog.py`

```python
class LogsDialog(Adw.Dialog):
    def __init__(self, log_page: LogPage) -> None
```

`Adw.ToolbarView` с `Adw.HeaderBar` и `LogPage` в `Gtk.ScrolledWindow`,
`content_width=800`, `content_height=600`. Создаётся один раз, переоткрывается
через `present`.

### Горячие клавиши

`_on_key_pressed` сохраняется как механизм, набор расширяется:

| Клавиши | Действие |
|---|---|
| Ctrl+I | импорт (как было) |
| Ctrl+T | toggle активного VPN (как было) |
| Ctrl+F | открыть Logs и сфокусировать поиск (было: переключить вкладку Logs) |
| Ctrl+L | открыть Logs |
| Ctrl+, | настройки сервера |
| Ctrl+Q | выход |

Ctrl+F сохраняет прежний смысл «искать в логах», поэтому мышечная память
не ломается.

### Тесты раздела 1

Новый `tests/test_window_navigation.py`:

- у окна больше нет `_view_stack`; в шапке есть кнопка настроек и меню;
- `win.server-settings` выключено при `selected is None` и включается после
  выбора профиля;
- закрытие `ServerSettingsDialog` вызывает `flush_pending()` и
  `remask_secrets()`;
- Ctrl+L и Ctrl+, приводят к открытию соответствующих диалогов.

Существующие GUI-тесты правок не требуют.

---

## 2. Версия и About

### Единый источник версии

Литерал версии остаётся только в `pyproject.toml`.

Новый `src/amnezia_vpn/_version.py`:

```python
def get_version() -> str:
    """Версия дистрибутива; при запуске из дерева — из pyproject.toml."""
```

Порядок: `importlib.metadata.version("amnezia-vpn")` → при
`PackageNotFoundError` разбор `pyproject.toml` из корня дерева через
`tomllib` (stdlib, `requires-python >= 3.11`) → `"0.0.0+unknown"`, если и его
нет. `__init__.py` экспортирует `__version__ = get_version()`.

`packaging/amnezia-vpn.spec`: `Version: 0.2.1` заменяется на `Version: %{appver}`,
а в начале спеки — явный отказ собираться без макроса:

```
%{!?appver: %{error:appver is not defined — build via packaging/build-rpm}}
```

Молчаливого фолбэка на `0.0.0` нет намеренно: собранный «никакой» RPM хуже,
чем упавшая сборка. `packaging/build-rpm` уже вытаскивает версию из
`pyproject.toml` — добавляется `--define "appver $version"`.

`data/org.amnezia.vpn.metainfo.xml` остаётся источником changelog: на каждую
версию должен быть `<release version="…">`.

### Новый `packaging/check-version`

Скрипт-проверка, чтобы логика релиза жила в репозитории, а не в YAML:

```
packaging/check-version <expected-version>
```

Проверяет, что версия в `pyproject.toml` равна ожидаемой и что в
`metainfo.xml` есть `<release version="<expected>">`. Ненулевой код возврата
и внятное сообщение при расхождении. Вызывается и из CI, и вручную.

### About

Новый `src/amnezia_vpn/about.py`:

```python
def collect_debug_info() -> str
def present_about(parent: Gtk.Window) -> None
```

`Adw.AboutDialog`: `application_name="Amnezia VPN"`,
`application_icon="org.amnezia.vpn"`, `version=__version__`,
`developer_name="mrcook1e"`, `license_type=Gtk.License.MIT`,
`website="https://github.com/mrcook1e-ai/amneziavpn-adwaita"`,
`issue_url="https://github.com/mrcook1e-ai/amneziavpn-adwaita/issues"`.

`set_debug_info()` — сводка окружения, у диалога для неё есть встроенная
кнопка копирования:

```
Amnezia VPN 0.2.1
Python 3.14.7
GTK 4.x.y / libadwaita 1.x.y
amneziawg-tools: v3.1.20260812  (или "not found")
amneziawg-go:    v3.1.20260828  (или "not found")
amneziawg kernel module: absent
OS: Fedora Linux 44 (Workstation Edition)
```

Версии бинарников `about.py` запрашивает сам, с таймаутом 2 с и без
кэширования — About открывают редко, а расширять API `tunnel.py` (там кэш
хранит только `(major, minor)`, а здесь нужна полная строка) ради этого
не нужно.

Именно этой сводки не хватало при разборе «почему 3.1-профиль не поднимается».

### Тесты раздела 2

`tests/test_version.py`:

- `amnezia_vpn.__version__` совпадает с версией в `pyproject.toml`;
- `metainfo.xml` содержит `<release>` для текущей версии;
- в спеке нет литеральной версии — только `%{appver}`;
- `build-rpm` передаёт `appver`;
- `packaging/check-version` возвращает 0 на текущей версии и ≠ 0 на выдуманной.

`tests/test_about.py`:

- `collect_debug_info()` содержит версию приложения и обе строки
  `amneziawg-tools` / `amneziawg-go`;
- при отсутствующих бинарниках (мок `subprocess.run`) выводит `not found`,
  а не падает.

---

## 3. CI

### `.github/workflows/ci.yml`

Триггеры: `push` в `master` и `pull_request`.

- Job `test`: контейнер `fedora:44`; ставит `python3-pytest python3-gobject
  gtk4 libadwaita xorg-x11-server-Xvfb git`; запускает
  `xvfb-run -a python3 -m pytest -q`.
- Job `rpm`: контейнер `fedora:44`; ставит `rpm-build pyproject-rpm-macros
  python3-devel python3-setuptools git tar`; запускает `packaging/build-rpm`;
  выкладывает `dist/rpm/**/*.rpm` артефактом.

### `.github/workflows/release.yml`

Триггер: тег `v*`. `permissions: contents: write`.

1. `packaging/check-version "${GITHUB_REF_NAME#v}"` — тег, `pyproject.toml`
   и `metainfo.xml` должны сходиться, иначе релиз падает здесь.
2. Тесты под `xvfb-run`.
3. `packaging/build-rpm`.
4. `gh release create` с `.rpm` и `.src.rpm`; тело релиза — текст
   `<description>` соответствующего `<release>` из `metainfo.xml`.

### Риск: GTK-тесты без дисплея

`Adw.init()` и конструирование виджетов требуют дисплея. План — `xvfb-run`.
Если в контейнере это не заведётся, тесты делятся маркером `gui`
(`[tool.pytest.ini_options]` → `markers` в `pyproject.toml`), headless-часть (`vpn_url`, `tunnel`, `version`)
гоняется напрямую, а `-m gui` — только под xvfb. Решение принимается по
факту первого прогона, а не заранее.

---

## Порядок работ

1. Навигация — самостоятельна, даёт видимый результат сразу.
2. Версия и About — About встраивается в уже готовое меню ☰.
3. CI — прогоняет уже написанные тесты разделов 1 и 2.

## Вне объёма

- Kill switch не пропускает трафик к VPN-серверу (держится на conntrack
  `ESTABLISHED`) — известная проблема, решается отдельно.
- Fedora-пакет `amneziawg-tools` 1.0 остаётся установленным и владеет
  `/usr/bin/awg`; задокументировано в README.
- Трей, локализация, редактирование obfuscation-параметров в UI.
