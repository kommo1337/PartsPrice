# Логический контракт SQLite PartsPrice

**Состояние:** VERIFIED  
**Основание верификации:** ТЗ v0.3, раздел 7 и связанные модели.  
**Назначение:** собственные настройки, снимки и история PartsPrice; не замена `sklad.db`.  
**Связанные требования:** DATA-001…DATA-040, STOCK-014, PRICE-001…PRICE-024, PROP-001…PROP-013, ORD-013…ORD-025, SEC-001, SEC-012.  
**Связанные AT:** AT-13, AT-16, AT-30…AT-41, AT-45, AT-49…AT-52, AT-59…AT-63, AT-70…AT-75.

Контракт фиксирует логические таблицы, типы и ограничения, разрешённые ТЗ. Это не выдуманная физическая раскладка внешнего `sklad.db`. Физические имена SQLite могут уточняться без изменения семантики.

## Общие типы и инварианты

| Тип значения | Представление и ограничение |
|---|---|
| Внутренний ID | 128-битный UUID, компактно, предпочтительно `BLOB(16)` |
| Внешний supplier/offer/line/relation ID | `TEXT`; числовой диапазон не предполагается |
| Деньги | Signed 64-bit целые копейки RUB; диапазон PRICE-002; никакого floating point/строкового вычисления |
| Промежуточная арифметика | Checked `i128`, проверка на `i64` и PRICE-002 перед записью |
| Количество | Signed 64-bit, неотрицательное; UI-границы PRICE-004; checked суммирование |
| Время | Signed 64-bit Unix milliseconds UTC; raw time поставщика отдельно при разборе |
| Отсутствующее необязательное внешнее значение | `NULL`/документированный `UNKNOWN`, не ноль/выдуманная пустая строка |
| Enum | Только значения профильных требований; unknown внешней capability = false |
| Секрет | Только DPAPI CurrentUser ciphertext; plaintext запрещён |

## Соединения и транзакции

Каждое соединение: `foreign_keys=ON`; основная БД `journal_mode=WAL`, `synchronous=FULL`; `cache_size` по DATA-006. Соединения: UI reader, единый writer, временный backup/миграция. Сетевые worker не открывают неограниченные соединения. WAL сетевой файловой системы запрещён.

Все записи через writer; короткие транзакции без сети, ожидания пользователя и PDF. При активной ошибочной транзакции — `ROLLBACK`. `COMMIT` error, disk full, I/O error, `SQLITE_BUSY` не успех. Внешний побочный эффект только после durable commit; результат — отдельная транзакция.

## Логические таблицы

Перечисленные поля обязательны по смыслу; дополнительные технические FK/version поля допускаются без ослабления норм. `UUID` ниже означает общий внутренний тип, `MS_UTC` — общий тип времени, `KOP` — деньги, `QTY` — количество.

| Таблица | Обязательные поля, связи и ограничения |
|---|---|
| `settings` | Ключ, версионированное несекретное значение, UI/пути/шаблоны; канонический путь склада; размер ограничен по UI-008 |
| `protected_secrets` | UUID, тип, идентификатор, DPAPI ciphertext; уникальная связь с профилем секрета; plaintext отсутствует |
| `sources` | UUID, `source_type`, поставщик, состояние SUP-001, паспорт/версия, credentials profile, последнее успешное время |
| `source_capabilities` | `source_id` FK, capability, boolean, источник подтверждения/дата/протокол; unknown сохраняется как false с причиной |
| `stock_snapshots` | UUID, canonical path, file identity/size/Last Write Time, read UTC, поколение, счётчики, предупреждения, SHA-256, staging/active признак; один активный снимок |
| `stock_items` | UUID, `snapshot_id` FK, `external_id` TEXT, наименование, место NULL, доступный остаток QTY; уникальность `(snapshot_id, external_id)` |
| `stock_numbers` | UUID, `snapshot_id`/`stock_item_id` FK, raw, normalized, `normalization_version`, `number_type`; ровно один владелец; normalized индекс; разные raw с равным normalized сохраняются |
| `analog_links` | UUID, исходные/целевые raw/normalized/type/brand, направление, тип/`UNKNOWN`, `source_id`, relation ID TEXT NULL, observed MS_UTC, reversibility, provenance, основание; обратная связь отдельна |
| `price_rules` | UUID, уровень `GLOBAL/SOURCE/SUPPLIER`, source/supplier FK NULL, `[from_kop;to_kop)`, `M_bp`, `Nmin_kop`, `F_kop`, `round_step_kop`; непересекающиеся диапазоны уровня/владельца |
| `searches` | UUID, `search_id`, start/end MS_UTC, режим, общий лимит/deadline, статус |
| `search_requests` | UUID, `search_id` FK, `request_group_id`, raw, normalized/version, выбранный тип, requested QTY, состояние/ошибка; группа не сливается с повтором |
| `proposals` | UUID, уникальный номер, активная `version_id`, состояние PROP-007, created/updated MS_UTC, необязательные отдельные имя/контакт, `valid_until_utc`, комментарий |
| `proposal_versions` | UUID, `proposal_id` FK, номер версии, issued MS_UTC NULL, `superseded_by` NULL, неизменяемый коммерческий snapshot после выдачи; отдельный контакт допускает только SEC-012 |
| `proposal_groups` | UUID, `version_id`/`request_group_id` FK, исходный raw/normalized, requested QTY, складская отметка; группа принадлежит версии |
| `proposal_lines` | UUID, `group_id` FK, основной не более одного на группу, альтернатива, requested/offered/order QTY, `order_unit`, фактические items, `price_kop`, сумма KOP, basis/package, `price_origin`, срок, источник, снимок закупки/правила, внешняя ссылка |
| `supplier_orders` | UUID, `order_id`, supplier/source FK, версия исходного состава, старые/новые условия, независимые оси ORD-013, local cancel time/comment, внешний ID TEXT NULL |
| `supplier_order_lines` | UUID, `order_id`/исходная `proposal_line_id` FK, исходный brand/number/offer ID, requested/ordered/confirmed/rejected QTY, причина, фактическая цена/срок, external line ID TEXT NULL |
| `order_attempts` | 128-bit `attempt_id`, `order_id` FK, способ, payload SHA-256, created MS_UTC, состояние, профиль источника, external ID TEXT NULL; ограничение одной активной попытки на заказ |
| `order_events` | UUID, `order_id`/`attempt_id` FK, immutable event type/payload, источник `ONLINE_API/OPERATOR/...`, MS_UTC; только append |
| `drafts` | Последний восстановимый UUID/версия, исходные строки/QTY, ручные предложения, основные выборы, ручные цены, контакт/комментарий, autosave MS_UTC; нет открытых секретов |
| `recent_requests` | UUID, исходный запрос, created MS_UTC; ротация до DATA-037; контакты запрещены |
| `export_records` | UUID, `version_id` FK, путь, SHA-256, created MS_UTC; существующий PDF snapshot не перезаписывается |
| `schema_migrations` | Версия схемы, успешная миграция, applied MS_UTC; только успешно завершённые версии |

## Общая модель предложения источника

`proposal_lines` и связанные снимки/рабочие модели сохраняют группы полей DATA-025:

| Группа | Поля |
|---|---|
| Идентичность | UUID, `search_id`, `request_group_id`, `source_id`, `source_type`, поставщик/склад |
| Внешняя ссылка | `supplier_offer_id` TEXT, URL, warehouse ID |
| Исходный запрос | Raw/normalized номер, выбранный тип, режим |
| Предмет | Бренд, offered raw/normalized, наименование, match type NUM-015 |
| Цена | `price_kop`, `currency=RUB`, basis, `package_item_qty`, `order_unit` |
| Наличие | `availability_status`, exact QTY NULL, lower bound NULL только при доказанной семантике, raw строка |
| Срок | `delivery_unit`, min/max, raw строка, признак неполноты |
| Ограничения | MOQ, step, семантика step, maximum QTY NULL |
| Время | `observed_at_utc`, `expires_at_utc` NULL, raw time |
| Происхождение | `ONLINE_API`, `ONLINE_HTML`, `MANUAL`, `OWN_STOCK`; analog provenance |
| Диагностика | Отсутствующие поля, неполная страница, конфликт дубликатов, ошибка валидации |

`OWN_STOCK`: `PER_UNIT/ITEM`, `package_item_qty=1`, `price_origin=MANUAL`, себестоимость NULL, `external_id` обязателен. Ручная строка: `MANUAL`, не recheck/API order. Полный ответ не сохраняется; redacted-фрагмент по DATA-026.

## Ключевые ограничения вычислений

- `price_basis`: `PER_UNIT/PER_PACKAGE/UNKNOWN`; package требует положительный `package_item_qty` и `PACKAGE`; unit использует `ITEM`.
- MOQ/step в `order_unit`; default `order_qty >= MOQ`, `order_qty mod step=0`; step по умолчанию 1.
- Наличие и срок используют DATA-027…DATA-031, без выдуманного exact N или неизвестного нулевого срока.
- Основной итог — checked-сумма только основных строк. Альтернативы не суммируются.
- Дедупликация только внутри source + `source_attempt_id`; конфликт одного offer ID не склеивается.
- `order_attempts` и события заказа сохраняют исходный payload/состав; последующий ответ создаёт новые записи.
- Обезличивание меняет только отдельные контактные поля, не коммерческие snapshot.

## Индексы и постраничность

Обязательны индексы для stock `(normalization_version, normalized, number_type)` и `(snapshot_id, stock_item_id)`; истории по дате, normalized, имени клиента, состоянию, поставщику; активным заказам/попыткам и событиям по заказу/времени. Страница истории — по DATA-015, позиции только выбранной версии. Создание индексов учитывает NFR-003 и выполняется до сети с индикатором.

## Миграции и backup

Перед миграцией — согласованная копия; миграция в транзакции; ошибка сохраняет прежнюю схему. Более новая неизвестная версия read-only только для диагностики.

Backup после открытия окна при изменении БД, Online Backup API/`VACUUM INTO`, временный файл, `quick_check`, schema version, `foreign_key_check`, затем ротация DATA-020/DATA-021. Не копировать `db/wal/shm` как рабочую копию. Включаются БД/история/ciphertext, не PDF/text/logs и не `sklad.db`.

Restore: проверка копии, safety-copy читаемой текущей БД, отсутствие второго экземпляра, атомарная замена после проверки; другой DPAPI контекст требует секреты повторно, история доступна. Disk full сохраняет прежнее состояние.

Физическая схема 5 добавляет versioned binary `drafts.payload` с checked decode и ссылками proposal/version, append-only `proposal_events` для события обезличивания без контактного значения, `maintenance_state` для revision/last_backup_revision и keyset-индексы истории. `history_deletions` существует только внутри транзакции явно подтверждённого удаления конкретного proposal и разрешает защищённым триггерам удалить связанные внутренние записи; внешние PDF/backup не удаляются. Для выданной версии триггер допускает либо однократный `superseded_by`, либо перевод только `contact_name/contact_value` в NULL по SEC-013; остальные поля остаются неизменными. Backup после окна сравнивает revision, поэтому неизменённая БД не создаёт новую копию.

## Примеры

**Допустимо:** два предложения имеют одинаковый raw в разных `request_group_id`; `PER_PACKAGE` хранит packages и фактические items; попытка с hash видна до create; backup прошёл все checks до ротации.

**Недопустимо:** money REAL; один активный заказ имеет две `SUBMITTING`; ответ перезаписывает исходную строку; неизвестная capability хранится как true; вся история загружается при старте; простое копирование WAL называется backup.

## История изменений

| Версия | Изменение |
|---|---|
| 1.0-candidate | Логические сущности, типы, ограничения, индексы, миграции и backup перенесены из ТЗ v0.3 |
| stock-sqlite-1.0 | Имя внешнего источника изменено на `sklad.db`; собственная схема и граница backup не изменены |
| R1-T02 | Физическая схема 3 добавляет enforcement уже принятых ограничений: requested QTY 1–9999, причину disabled capability и запрет пересечения price rules при UPDATE; логические сущности и нормы не изменены |
| R1-T04…R1-T07 | Физическая схема 4 добавляет normalization version/provenance и lookup аналогов, source attempt/dedup/conflict и подтверждения количества, operational stock axis, validity/totals версий и immutability triggers; неизвестные sale/total хранятся NULL, `round_step=0` допустим, пересоздание `proposal_lines` мигрирует прежние значения и FK; логические нормы не изменены |
| R1-T08…R1-T12 | Физическая схема 5 добавляет durable recovery payload, proposal events, revision backup и keyset-индексы; транзакционно ограничивает SEC-013 и явное удаление истории; v1/v2/v3/v4→v5 сохраняют прежние сущности и pre-migration backup, логические нормы не изменены |
