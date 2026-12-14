# Фактический протокол R1-T03 — складской снимок и поиск

**Состояние задачи:** TESTED  
**Release exe:** `artifacts/r1-t03/PartsPrice.exe`  
**SHA-256 exe:** `2D0BB121B060E6F3FE0B7DB240E437FCA7951A07762E2858C902952FCBE88DD6`  
**Реализация:** `src/stock.rs`, `src/input.rs`, `src/numbers.rs`, `src/db.rs`, `src/ui.rs`  
**Проверки:** `scripts/verify-r1-local.py`, `scripts/verify-stock.py`, `scripts/verify-ui.ps1`  
**Evidence:** [R1 functional](evidence/R1-T03/r1-local-report.json), [stock malformed/recovery](evidence/R1-T03/stock-report.json), [UI](evidence/R1-T03/ui-report.json), [limit UI](evidence/R1-T03/ui-limit-report.json), [скриншот результатов](evidence/R1-T03/window-stock-results.png)

## Production-контур

Главное окно содержит многострочный редактор, тип номера, явный нативный выбор `sklad.db`, запуск/отмену, виртуальный ListView и ручную цену. Импорт и обновление выполняются в worker, не в UI-потоке. Storage доступен worker через синхронизированное владение; единый writer и instance mutex сохранены.

Перед каждым новым поиском `refresh` сравнивает canonical path и `VolumeSerialNumber + FileIndex + size + Last Write Time + attributes` с активным снимком. Неизменённый файл не импортируется повторно. Изменённый файл проходит прежний независимый read-only контур: SHA-проверенная порционная копия, точная SQLite/EF-схема, integrity/FK, enum/limits, staging и атомарная активация.

Каждая корректная исходная строка сохраняется в `search_requests` со своим UUID группы, raw/normalized/version/type/QTY. Повторные normalized используют общий локальный lookup, но результаты и количества остаются независимыми. Общий результат ограничен 5000 строк; превышение — ошибка, не обрезание.

## Реальный эталон и fallback

Эталон `PartsPrice-docs/sklad.db`: 49 152 байта, SHA-256 `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5`, 7 позиций, 43 номера, 7 операций. Содержимое, размер, Last Write Time и атрибуты после проверок не изменились.

Два запроса одного normalized с QTY 1 и 2 создали две сохранённые группы и шесть строк: в каждой группе `MA4770=2`, `OFL0011=3`, `OM37910=10`. Остатки не суммируются между позициями и не умножаются на номера. AUTO показывает фактический тип; явный `ANALOG` отфильтровал OEM-строки; одиночный Enter и многострочный Ctrl+Enter проверены.

При недоступности тестовой копии после успешного импорта поиск вернул три строки прежнего снимка с `fallback=true` и ошибкой нового чтения. Без прежнего снимка возвращается `STOCK_NOT_CONFIGURED`, а не пустой успех. Активных согласованных снимков остаётся ровно один.

Полный R0-набор повторно прошёл на этом PE: 23 malformed/limit отклонения, replacement/crash recovery, журнал по `Operations.Id`, read-only исходник. Максимум наблюдаемых private bytes функционального набора — 6 565 888 байт.

## UI, коммерческая строка и регрессии

Две группы/шесть строк отображены одним виртуальным ListView. Ручная цена 123,45 RUB сохранена в конкретной несохранённой строке; остальные показывают «Цена не задана». Контракт `PER_UNIT/ITEM`, package=1, маржа неизвестна, `supplier_order_eligible=false`; резерв и списание отсутствуют.

UI PASS: 30 сортировок с сохранением стабильного ID выбора, p95 18,1653 мс; Tab/Shift+Tab, Esc, DPI 100/125/150%, accessibility names, 5000 технических строк, второй instance, отсутствие сети/службы/autorun и clean exit. Пик выборки — 6 627 328 байт. Эти числа не заменяют итоговый HDD/benchmark-стенд.

PDF 3/10 страниц, Unicode тремя reader, layout, hash registration и collision protection повторно PASS. Четыре PDF UI-цикла завершились с четырьмя файлами/регистрациями при закрытии; пик 5 402 624 байта. Монотонного роста after-private-bytes в итоговой серии из трёх циклов не наблюдалось; расширенные серии остаются в R0-T07.

## AT

| AT | Результат |
|---|---|
| AT-03 | PASS: AUTO, type+normalized и отсутствие автоматической analog-связи |
| AT-09…AT-14 | PASS: read-only/identity/schema/malformed/stability/staging/journal на финальном PE |
| AT-15 | PASS: «Нет данных» без снимка и прежний снимок с явной ошибкой нового чтения |
| AT-16 | PASS складской строки и ручной цены; смешанные proposal states/выдача относятся к R1-T07 и заказам |
| AT-65/AT-66 | NOT_RUN как финальные серии по решению пользователя; benchmark выполняется в конце разработки на физическом HDD-стенде |

## PE и качество

Две release-сборки с `cargo clean --release` между ними совпали. PE — 1 993 216 байт при пределе 2 097 152, свободно 103 936 байт. Static CRT, notices/font/manifest/resources и imports PASS; добавлен системный `COMDLG32.dll`. `cargo fmt --check`, Clippy `-D warnings` и independent SQLite inspection PASS.

Протоколы: [PE](evidence/R1-T03/pe-report.json), [PDF](evidence/R1-T03/pdf-report.json), [PDF UI](evidence/R1-T03/pdf-ui-report.json). Полный benchmark не запускался. Пользовательское `ACCEPTED` не присваивалось.
