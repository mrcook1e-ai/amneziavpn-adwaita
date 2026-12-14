# План перехода Amnezia VPN (`amneziavpn-adwaita`) на AWG 3.1

Дата: 2026-08-29. Справка по протоколу: `~/Projects/amneziawg-panel/docs/AWG3_COMPAT.md`.

## Текущее состояние (проверено на этой машине)

| Компонент | Сейчас | Нужно | Примечание |
|---|---|---|---|
| amneziawg-go (data plane) | **v0.2.18** (/usr/local/bin) | v3.1.20260828 | ядро 2.0-эры; UAPI-ключи 3.x не знает → tools 3.x падают на set |
| amneziawg-tools | v3.0.20260730 (/usr/bin, поверх RPM 1.0.20240201) | master (3.1) | 3.0 не знает RandomTrailers/DisableCookies и PersistentKeepalive-диапазон |
| amneziawg-dkms | 1.0.20241112, **не собран** для ядра 7.1.10 | удалить или обновить до 3.1 | сейчас безвреден (awg-quick фолбэчит на amneziawg-go), но `modprobe amneziawg` в хелпере подцепит модуль 1.0, если dkms соберётся для будущего ядра → сломает 2.0+/3.x |
| Приложение | режет I1–I5 и все 3.x-ключи из конфига | пропускать | см. этап 1 |

Итог сегодняшнего поведения: импорт 3.1-конфига → HeaderProtectionKey проходит
в awg-quick (он НЕ в стоп-листе), go v0.2.18 его не понимает → туннель не
поднимается. А если бы поднялся — соединения всё равно не было бы: must-match
ключи (HPK, RandomTrailers) вырезаны/не поддержаны.

Ключевой факт: ядро v3 обратно совместимо на 100% — при незаданных 3.x-параметрах
wire-формат идентичен 2.0/1.0. Один бинарь v3.1 обслуживает все поколения
конфигов, деградации для старых профилей нет.

## Этап 0 — системный стек (пререквизит, без него код бессмыслен)

1. Собрать amneziawg-go из тега `v3.1.20260828` (модуль сменился на
   `github.com/amnezia-vpn/amneziawg-go/v3`, go ≥ 1.25) → `/usr/local/bin/amneziawg-go`.
2. Собрать amneziawg-tools из master → `/usr/bin/awg`, `/usr/bin/awg-quick`.
3. `dnf remove amneziawg-dkms` (или обновить до 3.1-модуля). Пока модуль
   не обновлён — убрать `modprobe amneziawg` из `helper/amnezia-vpn-helper:9`
   и/или экспортировать `WG_QUICK_USERSPACE_IMPLEMENTATION=amneziawg-go`,
   чтобы data plane был детерминированно userspace v3.1.
4. packaging/amnezia-vpn.spec: `Requires: amneziawg-tools >= 3.1` (фактически —
   задокументировать в README, что Fedora-пакет 1.0.x непригоден; опционально
   добавить в install-system.sh сборку go+tools из исходников).

Проверка этапа: `awg --version` → v3.1.x; `amneziawg-go --version` → v3.1.x;
существующий 2.0-профиль подключается как раньше (регрессия ядра).

## Этап 1 — перестать резать 3.1-ключи (src/amnezia_vpn/vpn_url.py)

1. `_UNSUPPORTED_AWG_QUICK` (строка ~132): оставить в стоп-листе только
   мёртвые параметры `J1|J2|J3|ITime` (их нет ни в go, ни в tools — выпилены
   окончательно). Убрать из него I1–I5 (поддерживаются tools с 2.0) и все
   3.x-ключи: RandomTrailers, DisableCookies, RekeyAfterTime, RekeyTimeout,
   RejectAfterTime, KeepaliveTimeout, MaxHandshakeAttempts.
2. Убрать удаление `PersistentKeepalive = lo-hi` (строка ~140) — tools 3.1
   принимают диапазон. Учесть в `_set_peer_field`/`_KEEP`: пользовательский
   оверрайд `persistent_keepalive: int` должен заменять и диапазонную форму.
3. `_EMPTY_OPTIONAL` (строка ~89): расширить на пустые 3.x-ключи —
   официальные экспорты могут содержать `RandomTrailers = ` и т.п.
4. `_OBF_LINE` (строка ~223): добавить `KeepaliveTimeout|RandomTrailers|DisableCookies`
   (используется для позиционирования при перезаписи — должен знать все ключи).

Инвариант: конфиги 1.0/2.0 проходят sanitize без изменений (кроме прежних
фиксов ::/0 и пустых строк).

## Этап 2 — детекция версии и preflight-проверка стека

1. `detect_awg_version(conf) -> "1.0" | "1.5" | "2" | "3.1"` в vpn_url.py —
   маркеры те же, что в официальном клиенте 5.x (порядок важен):
   - 3.1: непуст любой из HeaderProtectionKey/ContentPaddingAddition/Rekey*/
     RejectAfterTime/KeepaliveTimeout/MaxHandshakeAttempts, ИЛИ
     RandomTrailers/DisableCookies == on;
   - 2: задан S3/S4 или любой H1–H4 содержит `-`;
   - 1.5: только I1–I5;
   - иначе 1.0.
2. Preflight в tunnel.py (перед `up`): если версия конфига 3.x —
   проверить `awg --version` (≥ v3.1) и `amneziawg-go --version` (≥ v3.1);
   при несоответствии — понятная ошибка в UI («Профиль требует AWG 3.1,
   установлен …; обновите amneziawg-tools/amneziawg-go») вместо крипто-лога
   awg-quick. Кэшировать результат probe на сессию.
   Graceful degrade НЕ делать: вырезание must-match ключей (HPK,
   RandomTrailers) всё равно не даст подключиться к 3.1-серверу.

## Этап 3 — UI (src/amnezia_vpn/details.py, window.py)

1. details.py `_OBFUSCATION_FIELDS`: удалить блок J1/J2/J3/ITime/Itime
   (мёртвые), добавить `KeepaliveTimeout`, `RandomTrailers`, `DisableCookies`.
2. **`Interface.HeaderProtectionKey` → в `_SECRET_KEYS`** — это ключ,
   маскировать как PrivateKey/PresharedKey.
3. Бейдж версии протокола в details/списке профилей: «AWG 3.1» / «AWG 2.0» /
   «AWG 1.5» / «AWG 1.0» из `detect_awg_version` — пользователю сразу видно,
   какой профиль какого поколения.
4. Оверрайды Profile.h1–h4 объявлены как `int | None`, но H с 2.0 — диапазон
   `lo-hi`: сменить тип на `str | int | None` (UI для оверрайдов пока нет,
   так что это только тип + build_conf). Если UI оверрайдов появится:
   валидация S1–S4 ≥ 12 при наличии HeaderProtectionKey и запрет
   пересечения H-диапазонов.

## Этап 4 — тесты (tests/test_vpn_url.py)

1. sanitize_conf сохраняет все 3.1-ключи; режет только J1–J3/ITime и пустые.
2. `PersistentKeepalive = 25-35` проходит; int-оверрайд корректно заменяет диапазон.
3. `detect_awg_version` на 4 фикстурах (1.0 / 1.5 / 2 / 3.1, включая кейс
   «RandomTrailers = on при пустых остальных» → 3.1).
4. build_conf с оверрайдами Jc/S/H не дублирует и не ломает 3.x-строки.
5. preflight: мок версий tools/go, проверка текста ошибки.
6. Регрессионная фикстура: реальный (анонимизированный) 2.0-экспорт
   официальной Amnezia проходит без изменений.

## Этап 5 — живая проверка

1. Поднять тестовый 3.1-сервер (официальный self-hosted контейнер Amnezia
   или вручную: awg master на VPS; панель научится позже — см. её TODO).
2. Импорт vpn:// → connect → handshake → rx/tx растут; проверить split-tunnel
   whitelist/blacklist и kill switch на 3.1-профиле (PostUp/PostDown-путь
   не зависит от obfuscation-ключей, но прогнать надо).
3. Регрессия: текущий рабочий 2.0-профиль подключается после всех изменений.

## Порядок и оценка

Этап 0 (стек) → 1+2 (vpn_url + preflight, ядро работы) → 4 (тесты) → 3 (UI) → 5 (живая).
Кодовая часть компактна: правки сосредоточены в vpn_url.py (4 регекса + 1 функция),
details.py (список полей + секрет), tunnel.py (preflight), helper (1 строка modprobe).

Риски:
- Апгрейд go v0.2.18 → v3.1 меняет data plane и для старых профилей —
  митигация: wire-формат идентичен + регрессионный прогон 2.0-профиля.
- Забытый dkms-модуль 1.0 всплывёт на будущем ядре — митигация: удалить пакет
  сейчас (этап 0.3).
- Пользователи со старыми tools получат непонятные ошибки — митигация: preflight (этап 2.2).
