# Фактический протокол R0-T06 — эталонный read-only SQLite склад

**Состояние задачи:** TESTED в прототипном объёме  
**Release exe:** `artifacts/r0-t08/PartsPrice.exe`  
**SHA-256 exe:** `316614860F4DB73E2D3E270DA1B93E82651BBB2736CA137D06BB4E7EE53B46BA`  
**Реализация:** `src/stock.rs`, `src/numbers.rs`, `src/db.rs`, `src/schema.sql`, `src/sha256.rs`  
**Проверки:** `scripts/verify-stock.py`, `scripts/verify-v1-migration.py`, `scripts/verify-storage.ps1`  
**Evidence:** [stock-report.json](evidence/R0-T06/stock-report.json), [migration-v1-v2.json](evidence/R0-T06/migration-v1-v2.json), [reference inspection](evidence/R0-T06/sklad-db-inspection.json)

## Эталон и read-only граница

Исходный `PartsPrice-docs/sklad.db` имеет 49 152 байта и SHA-256 `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5`. До и после всех сценариев совпали содержимое, размер, Last Write Time и атрибуты; `-wal`/`-shm` рядом не созданы.

`CreateFileW` использует GENERIC_READ и READ/WRITE/DELETE sharing. Исходный handle сохраняется для identity/hash, но не блокирует атомарную замену. Данные порциями по 64 КиБ копируются во временный файл собственного DataDirectory с одновременным SHA-256; SQLite открывает только проверенную копию через `mode=ro&immutable=1`. Полный файл в память не загружается. После чтения повторяются hash, VolumeSerialNumber/FileIndex, size/write time и read-only reopen пути. Временная копия и DB staging удаляются после ошибки либо recovery.

Проверены точные DDL/columns/PK/FK/indexes, три EF-миграции 8.0.22, `user_version=0`, `application_id=0`, `journal_mode=delete`, `quick_check=ok` и пустой `foreign_key_check`. Неизвестная схема, миграция, enum, единица или live WAL отклоняются.

## Позиции, номера и журнал

Эталон активирован как 7 позиций, 43 номера и 7 операций. Остатки: `OFL0011=3`, `JL19-0=5`, `OM37910=10`, `KLF1256=0`, `FL1233=0`, `FL79821=3`, `MA4770=2`; контрольная сумма 23 не объединяет независимые остатки.

`external_id=Items.Code`, место NULL/«Не указано», `PER_UNIT/ITEM`, package=1, себестоимость/продажная цена отсутствуют. Журнал применяется по `Operations.Id`; ID/type/quantity/CreatedAt raw сохраняются в metadata снимка. Количества и счётчики checked. Порции staging по 256 строк ограничены; в памяти остаются только source ID → UUID, остатки и счётчики.

Номера нормализуются заново из raw по `parts-number-v1` через invariant `LCMapStringW`; внешний `NumberNormalized` не доверен. Проверены lowercase, удаление только ASCII space/U+002D, сохранение slash/NBSP/Unicode-дефиса и смешанной кириллицы/латиницы. Полностью одинаковые номера дедуплицируются с предупреждением; разные raw с равным normalized сохраняются. Один OEM в режиме «Авто» нашёл `MA4770=2`, `OFL0011=3`, `OM37910=10` без слияния; явный тип фильтрует type+normalized.

Складская строка показывает «Маржа неизвестна» и «Цена не задана», принимает проверяемую ручную цену 123,45 RUB, отклоняет отрицательную и не допускается в supplier order. API складских операций записи отсутствует.

## Отклонения, staging и recovery

[Отчёт](evidence/R0-T06/stock-report.json) содержит все команды, stdout/stderr, elapsed и private bytes. Максимум наблюдаемых private bytes в функциональном наборе — 6 381 568 байт; это не итоговый NFR benchmark.

23 отклонённых сценария: повреждённый header; неизвестная/неверная миграция; missing/extra table/column; битая FK; неизвестные NumberType/OperationType/Unit; нулевое/отрицательное/переполняющее Quantity; ведущий ноль Code; пустой/длинный/control номер; 128 МиБ+1; live WAL; превышение лимитов items/numbers/operations; отсутствующий файл. Во всех случаях прежний активный снимок сохранён.

Атомарная замена копии во время чтения отклонена как unstable/replaced. Контролируемый exit 73 после части staging оставил прежний active snapshot; при следующем открытии удалены только собственные staging rows и `.partsprice-*.tmp`, FK check пуст.

## Собственная схема и миграция

Собственная схема обновлена до версии 2: технические `source_item_id`, `brand`, `metadata_json`, `source_number_id` и индекс supplier history. Внешняя схема не меняется. Все 23 таблицы и 69 объектов прошли independent `quick_check`/FK/schema inspection.

Реальная копия БД R0-T03 обновлена 1→2: шесть settings сохранены, migration history содержит 1 и 2, pre-migration backup остаётся схемой 1, quick/FK checks PASS, исходная v1 БД не изменена. Общий rollback/commit failure/backup rotation/corrupt restore self-test также PASS; пик 4 583 424 байта.

## AT и границы

| AT | Результат в объёме R0-T06 |
|---|---|
| AT-09 | PASS: read-only, стабильность, замена, отсутствие записи и независимый адаптер |
| AT-10 | PASS: точная схема/миграции/integrity/FK, эталонные позиции/номера/остатки |
| AT-11 | PASS прототипа: malformed/границы отклонены без паники, прежний snapshot сохранён |
| AT-12 | PASS: изменение identity/замена во время чтения не активируется |
| AT-13 | PASS: staging атомарен, crash recovery очищает собственные rows/temp |
| AT-14 | PASS: журнал по ID, checked quantities, отсутствие умножения на номера |
| AT-15 | PASS адаптера: missing file не является пустым успехом, прежний snapshot сохранён; production UI/продолжение поставщиков относятся к следующим задачам |
| AT-16 | PASS складской строки: PER_UNIT/ITEM, ручная цена, неизвестная маржа, запрет supplier order; production proposal states вне объёма |
| AT-65/AT-66 | NOT_RUN как финальные серии; измерительный контур и отложенный benchmark — R0-T07 |

Постоянный watcher, production refresh-before-search, полный production UI и коммерческие состояния не входили в доказательный адаптер. Эталон и malformed fixtures не конвертировались на месте; все повреждения создавались только на копиях.
