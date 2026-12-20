# Фактическое состояние PartsPrice

**Комплект документации:** ACCEPTED  
**Базовая версия:** `docs-baseline-1.0` + принятые дополнения `stock-sqlite-1.0`, `development-flow-1.0` и `pe-budget-3mib-1.0`  
**Репозиторий исходного кода:** создан в корне `PartsPrice`; toolchain и `Cargo.lock` закреплены  
**Последнее обновление:** R2-T06 — IMPLEMENTED для «АвтоРуси» и Rossko. Production-адаптеры, DPAPI, checkout/brand selection, exact search и прямые связи реализованы. На общем PE `B420E870…62C7C4` полный AUTO_PASS, включая `ui-input`, семь UI-smoke и регрессии; AT-72 обоих поставщиков PASS: Rossko 160 предложений/56 связей за 2 запроса, АвтоРусь 16 предложений за 3 запроса. Disabled-flow исправлен: проверка соединения сохраняет «Отключён» до отдельного включения. USER_UI обоих поставщиков NOT_RUN; выданы два чек-листа и изолированные fixtures. Финальный benchmark и ACCEPTED NOT_RUN

## Этапы документации

| Этап | Состояние | Факт |
|---|---|---|
| D0 | IMPLEMENTED | Архив, SHA-256, карта пунктов/AT и внешние блокировки зафиксированы |
| D1 | IMPLEMENTED | Навигация, AGENTS, governance, glossary и правила проверок созданы |
| D2 | IMPLEMENTED | Все нормативные области и AT-01…AT-75 перенесены |
| D3 | IMPLEMENTED | 323 уникальных requirement ID и производная трассируемость созданы |
| D4 | IMPLEMENTED | Пять контрактов, шаблон паспорта и четыре ADR созданы |
| D5 | IMPLEMENTED | Roadmap, планы релизов и начальные статусы созданы; каждый ID связан с задачей |
| D6 | IMPLEMENTED | Автоматические, смысловые и пять сценарных проверок пройдены |
| D7 | ACCEPTED | Пользователь принял `docs-baseline-1.0`; итоговый отчёт и SHA-256 зафиксированы |

## Задачи реализации

| Задачи | Состояние | Конкретная причина/результат |
|---|---|---|
| R0-T01 | TESTED | Rust 1.95.0, MSVC, static CRT и воспроизводимый release PE проверены; протокол `checks/AT-67-R0-T01.md` |
| R0-T02 | TESTED | Нативное окно, keyboard/DPI, виртуальный список и worker проверены; протокол `checks/AT-R0-T02.md`; регрессия на итоговом PE PASS |
| R0-T03 | TESTED | SQLite, writer, rollback, backup/recovery и migrations проверены; протокол `checks/AT-R0-T03.md`; текущая схема 2 повторно проверена в R0-T06 |
| R0-T04 | TESTED | Ограниченный WinHTTP HTTPS и AT-24…AT-26 контрольного контура проверены; протокол `checks/AT-R0-T04.md` |
| R0-T05 | TESTED | 3/10-страничный Unicode PDF, embedded Noto subset/OFL, ToUnicode, layout, atomic publish и SHA registration проверены; протокол `checks/AT-R0-T05.md`; второй ПК NOT_RUN |
| R0-T06 | TESTED | Read-only SQLite склад, точная схема/миграции/integrity, streaming staging, журнал, 23 отклонения и crash recovery проверены; исходный SHA-256/атрибуты не изменены; протокол `checks/AT-R0-T06.md` |
| R0-T07 | BLOCKED | Контур полных данных/серий реализован; по решению пользователя финальный benchmark выполняется в конце разработки; дополнительно нужен физический HDD-стенд и пять холодных перезапусков; протокол `checks/AT-R0-T07.md` |
| R0-T08 | TESTED | Для Rossko, «АвтоРусь» и Armtek созданы отдельные проверенные записи препятствий; все capability false, реальных интеграций нет; протокол `checks/AT-R0-T08.md` |
| R1-T01 | TESTED | Пакетный ввод, raw/`parts-number-v1`, типы, ошибки/статистика, независимые UUID групп, Ctrl+Enter и HID Enter проверены; протокол `checks/AT-R1-T01.md` |
| R1-T02 | TESTED | Полная схема 3, constraints, single-writer, rollback/recovery и реальные миграции v1/v2→v3 проверены; протокол `checks/AT-R1-T02.md` |
| R1-T03 | TESTED | Явный выбор/refresh склада, production-поиск, группы, fallback, ручная цена и виртуальный UI проверены; 23 malformed/recovery PASS; финальные AT-65/66 отложены с benchmark; протокол `checks/AT-R1-T03.md` |
| R1-T04 | IMPLEMENTED | Прямые OPERATOR/LOCAL_STOCK связи, provenance/conflicts и одношаговый складской поиск реализованы; AUTO PASS на PE `E208ACC0…C4DB`; USER_UI NOT_RUN; протокол `checks/AT-R1-T04.md` |
| R1-T05 | IMPLEMENTED | Общая модель, ручная форма, availability/delivery/dedup/conflicts и фильтры реализованы; AUTO PASS на PE `E208ACC0…C4DB`; USER_UI NOT_RUN; протокол `checks/AT-R1-T05.md` |
| R1-T06 | IMPLEMENTED | Integer money, rules/fallback, package/MOQ/partial и MANUAL/RULE пересчёт реализованы; AUTO PASS на PE `E208ACC0…C4DB`; USER_UI NOT_RUN; протокол `checks/AT-R1-T06.md` |
| R1-T07 | IMPLEMENTED | Группы/итоги, draft/issue, immutable versions, state machine и складская ось реализованы; AUTO PASS на PE `E208ACC0…C4DB`; USER_UI NOT_RUN; протокол `checks/AT-R1-T07.md` |
| R1-T08 | IMPLEMENTED | Клиентская модель, PDF/text/clipboard, atomic publish/export SHA и immutable versions реализованы; AUTO PASS на PE `80E1A352…F7D6D`; USER_UI/второй ПК NOT_RUN; протокол `checks/AT-R1-T08.md` |
| R1-T09 | IMPLEMENTED | Versioned recovery, debounce/focus/close, recovery/decline, recent 20 и явный repeat реализованы; AUTO PASS; USER_UI NOT_RUN; протокол `checks/AT-R1-T09.md` |
| R1-T10 | IMPLEMENTED | Keyset-история, пять indexed filters, backup/rotation/restore/disk-full и подтверждённое удаление реализованы; AUTO и v1/v2/v3/v4→v5 PASS; USER_UI и полные серии NOT_RUN; протокол `checks/AT-R1-T10.md` |
| R1-T11 | IMPLEMENTED | Нативные экраны, collapsible virtual groups, shortcuts/HID modes, accessibility/DPI и UI settings реализованы; model AUTO/create-close PASS; сценарный USER_UI/HID/DPI NOT_RUN; протокол `checks/AT-R1-T11.md` |
| R1-T12 | IMPLEMENTED | DPAPI CurrentUser, zeroization, redaction/diagnostics и контактное обезличивание с immutable commerce реализованы; AUTO PASS; USER_UI/другой пользователь NOT_RUN; протокол `checks/AT-R1-T12.md` |
| R1-T13 | IMPLEMENTED | Каталог из 10 классов ошибок с причиной/действием, redaction, recovery/PDF/backup isolation, log rotation и offline OPS self-test реализованы; 17/17 фаз и UI-smoke PASS; USER_UI NOT_RUN; протокол `checks/AT-R1-T13.md` |
| R1-T14 | IMPLEMENTED | Единый автономный пакет всех локальных AT сформирован: AUTO_PASS, network_calls=0, PE/БД/доказательства зафиксированы; USER_UI зависимостей, второй ПК/пользователь и FINAL_BENCHMARK NOT_RUN; протокол `checks/AT-R1-T14.md` |
| R2-T01 | IMPLEMENTED | Координатор search/attempt, четыре worker/один запрос на источник, progressive UI, cancel/late callback и retry source с прежними строками/выбором реализованы; AUTO и UI-smoke PASS; USER_UI NOT_RUN; протокол `checks/AT-R2-T01.md` |
| R2-T02 | IMPLEMENTED | Monotonic deadline всех стадий, read-only retry/Retry-After, фактические попытки и отмена WinHTTP проверены loopback; AUTO PASS; отдельный USER_UI не назначен; протокол `checks/AT-R2-T02.md` |
| R2-T03 | IMPLEMENTED | Потоковые JSON/XML, schema/money/limits/dedup/redaction реализованы; malformed/5 000 строк/DPAPI и sampled private bytes 21 864 448 PASS; полные NFR-серии NOT_RUN; протокол `checks/AT-R2-T03.md` |
| R2-T04 | IMPLEMENTED | Три источника/30 false capability, настройки timeout, DPAPI/reentry, запрет enable без VERIFIED и ручной HTTPS fallback реализованы; AUTO/UI-smoke PASS; USER_UI/другой пользователь NOT_RUN; протокол `checks/AT-R2-T04.md` |
| R2-T05 | IMPLEMENTED | Сетевые направленные связи, вторая фаза, fan-out 32/200, exact-raw/type/mode/profile дедупликация, provenance/conflicts и общий deadline/cancel реализованы; AUTO/UI-smoke PASS на PE `D5B56FD0…7921`; USER_UI NOT_RUN; AT-72 NOT_APPLICABLE; протокол `checks/AT-R2-T05.md` |
| R2-T06 | IMPLEMENTED | «АвтоРусь» и Rossko production-адаптеры реализованы; общий AUTO_PASS на PE `B420E870…62C7C4`, включая ui-input и 7 UI-smoke. Rossko AT-72: 160 строк/56 связей, 2 запроса; АвтоРусь: 16 строк, 3 запроса. Disabled-flow и лимит поля 52 000 исправлены. USER_UI обоих NOT_RUN; протоколы `checks/AT-R2-T06-AUTORUS.md`, `checks/AT-R2-T06-ROSSKO.md` |
| Задачи релизов 0–3 вне списка выше | NOT_STARTED | Для начала нужна отдельная команда пользователя |
| Все задачи R4 | NOT_STARTED | Только backlog; нужны отдельное решение и проверка ограничений |

`IMPLEMENTED`, `TESTED` и `ACCEPTED` остаются разными фактами. Пользовательское `ACCEPTED` задачам R0-T01…R0-T08 и R1-T01…R1-T14 не присваивалось. Статус R0-T05 ограничен доступным локальным прототипным объёмом; R0-T07 не назван пройденным. Финальные числовые серии R1-T03 отложены вместе с R0-T07 по явному решению пользователя.

Для задач, начатых после `development-flow-1.0`, обязательный `USER_UI` выполняет пользователь один общим прогоном после полной реализации задачи и успешного `AUTO` на зафиксированном PE. До результата такая задача остаётся не выше `IMPLEMENTED`. Несколько UI-пунктов одной задачи объединяются в один чек-лист. Прежние протоколы сохраняются как факт и не переписываются под новый процесс.

## Итоговый PE текущего этапа

`artifacts/r2-t06-suppliers-v2/PartsPrice.exe`:

- размер **2 499 072 байта** при пределе **3 145 728**, свободно **646 656 байт**;
- SHA-256 `B420E8706EF56D517661EC683014E05C04B3647D3FA2D96E95BB37D29562C7C4`;
- две release-сборки с `cargo clean --release` между ними совпали; AT-67, static CRT, imports, resources и runtime notices/smoke — PASS;
- imports: `ADVAPI32.dll`, `api-ms-win-core-synch-l1-2-0.dll`, `bcrypt.dll`, `bcryptprimitives.dll`, `Cabinet.dll`, `COMCTL32.dll`, `COMDLG32.dll`, `CRYPT32.dll`, `GDI32.dll`, `KERNEL32.dll`, `ntdll.dll`, `ole32.dll`, `SHELL32.dll`, `USER32.dll`, `WINHTTP.dll`;
- unexpected/dynamic CRT imports отсутствуют.

`cargo fmt --check` и Clippy `-D warnings` PASS. Единый runner выполнил PE, R2 selftest/deadline, Autorus brands/selection/offers, Rossko checkout/search/direct crosses, native `ui-input` recent/limit и direct analog regressions, loopback HTTPS, commercial/OPS и миграции, семь UI-smoke, quality и docs. Production AT-72 АвтоРуси: `profile/me → brands → LUK → offers`, 3 запроса/16 строк. Rossko: `GetCheckoutDetails → GetSearch FB3119`, 2 запроса, 7 исходных + 153 аналоговых предложения и 56 направленных связей. Retry/redirect=0. `SEARCH_EXACT` подтверждена у обоих; Rossko дополнительно `DIRECT_ANALOGS=true`, вторая фаза и order false.

Для обоих адаптеров 503 не повторяется; 429 и временные сетевые ошибки ограничены общей retry-нормой. Disabled-flow исправлен: явная проверка соединения разрешена для disabled-источника и сохраняет «Отключён» до отдельного включения. Поле номера сохраняет лимит 52 000 после короткого программного текста. Общий coordinator сохраняет четыре worker/один запрос на источник, fan-out 32/200, exact raw/type/mode/profile дедупликацию и общий deadline/cancel.

Схема 5 содержит 26 таблиц; v1/v2/v3/v4→v5 PASS. Offline MVP/OPS/selftest имеют `network_calls=0`; реальные AT-72 выполнены только по явным разрешениям на одноразовых БД. `sklad.db` SHA-256 `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5` не изменился. Семь create-close smoke завершились кодом 0 с quick_check/FK и `drafts=0`. Docs: 324 requirements, 75 AT, 42 задачи, 350/350 пунктов. Evidence: `checks/evidence/R2-T06/final-auto-v2/r2-acceptance-report.json`, `network-report.json`, `commercial/r1-commercial-report.json`, `ui-smoke/ui-smoke-report.json`, `pe-report.json`, `autorus-real.json`, `rossko-real.json`.

Sampled private bytes: R2 parser/selftest **22 487 040**, loopback HTTPS **21 684 224** байт; предел 96 МиБ соблюдён в AUTO-контуре. Это не полный NFR benchmark и не сценарный USER_UI. Во время разработки повторялись известные прерывистые `0xc0000005` и `R2_STAGE_DEADLINE`; окончательный полный runner завершился AUTO_PASS на неизменном PE. R2-T06 остаётся `IMPLEMENTED` до пользовательских USER_UI для обоих поставщиков; ACCEPTED отдельно не присваивалось. Прежние задачи R1-T04…R1-T14 и R2-T01…R2-T05 остаются IMPLEMENTED до назначенных USER_UI.

## Повторный автоматический контур R1-T04…R1-T12

По запросу пользователя выполнен повторный AUTO на прежнем PE `E208ACC0…C4DB` и текущем PE `80E1A352…F7D6D`; содержимое обоих PE и исходного `sklad.db` не изменилось. Для R1-T04…R1-T07 пройдены 12 фаз, включая commercial/storage, v1/v2/v3→v4 и local/stock/PDF регрессии. Для R1-T08…R1-T12 пройдены 16 фаз, включая client/PDF, recovery/recent/history/security и v1/v2/v3/v4→v5. Клиентский 13-страничный PDF снова проверен pypdf, PyMuPDF и Xpdf; наложений нет.

Для каждой из девяти задач отдельный неинтерактивный smoke подтвердил создание нативного окна и контролов, закрытие с кодом 0, quick_check/FK и отсутствие пустого recovery. Четыре stateful fixture R1-T08/T10/T11/T12 содержали ожидающий recovery; перед create-close он удалён только из одноразовых копий, исходные fixtures сохранены по SHA-256. Сценарные действия, HID, визуальный DPI, второй ПК и другой пользовательский контекст этим контуром не проверялись.

Обе проверки AT-67, зафиксированная воспроизводимость, `cargo fmt` и Clippy `-D warnings` — PASS. Проверочный runner получил явный параметр ожидаемой схемы и режим существующего PE; прикладной код и схема не менялись. Полный benchmark не запускался. Доказательства: [сводный отчёт](checks/evidence/R1-T04-T12/auto-summary.json), [команды](checks/evidence/R1-T04-T12/commands.txt), [AUTO прежней группы](checks/evidence/R1-T04-T12/final-r1-t04-t07/r1-commercial-report.json), [AUTO текущей группы](checks/evidence/R1-T04-T12/final-r1-t08-t12/r1-commercial-report.json).

## Контракты и внешние зависимости

| Контракт | Состояние | Основание/последствие |
|---|---|---|
| `contracts/sklad-sqlite-v1.md` | VERIFIED | Реальный `sklad.db`, схема/EF-миграции, integrity, enum и остатки подтверждены; адаптер использует собственную SHA-проверенную временную копию и не изменяет источник |
| `contracts/sqlite-schema.md` | VERIFIED | Логическая схема и ограничения; физическая собственная схема обновлена до 5: durable recovery payload, proposal events, backup revision, keyset/history indexes и ограниченные SEC-013/history-delete триггеры; v1/v2/v3/v4→v5 и pre-migration backup проверены |
| `contracts/proposal-states.md` | VERIFIED | State machine принята ТЗ |
| `contracts/order-states.md` | VERIFIED | Оси и durable/UNKNOWN алгоритм приняты ТЗ |
| `contracts/supplier-capabilities.md` | UNVERIFIED | Модель принята; unknown=false для неподтверждённых возможностей; Rossko и «АвтоРусь» имеют отдельные VERIFIED read-only объёмы, не распространяющиеся на другие capability/источники |
| Rossko | VERIFIED | `docs/suppliers/ROSSKO.md` 0.3-read-only-verified: production-адаптер IMPLEMENTED; number-only AT-72 PASS, `SEARCH_EXACT=true`, `DIRECT_ANALOGS=true`, 160 предложений/56 связей; вторая фаза/order false; USER_UI NOT_RUN |
| «АвтоРусь» | VERIFIED | `docs/suppliers/AUTORUS.md` 0.3-read-only-verified: REST-адаптер и UI-022 IMPLEMENTED; production AT-72 PASS на общем PE; `SEARCH_EXACT=true`, остальные capability false; USER_UI NOT_RUN |
| Armtek | UNVERIFIED | `docs/suppliers/ARMTEK.md` содержит конкретные препятствия; все capability false |

## Следующее действие

Для R2-T01 и R2-T04 пользователь выполняет по одному объединённому USER_UI-прогону по `checks/AT-R2-T01.md` и `checks/AT-R2-T04.md` на PE `44397F73…18C3`; для R2-T05 — один общий прогон по `checks/AT-R2-T05.md` на PE `D5B56FD0…7921` с выданной fixture и зафиксированными SHA-256. Для R2-T02/R2-T03 назначен только AUTO-контур; связанные отображения ошибок и fallback входят в общие чек-листы соседних задач. Автоматические create-close smoke пользовательские результаты не заменяют. Прежние USER_UI R1-T04…R1-T14 остаются NOT_RUN и не считаются закрытыми новым AUTO. После полного AUTO+USER_UI PASS статусы обновляются до TESTED; ACCEPTED остаётся отдельным решением. Для R2-T06/Rossko пользователь выполняет USER_UI по `checks/AT-R2-T06-ROSSKO.md` на PE `B420E870…62C7C4` из начального состояния «Отключён», fixture SHA-256 `D0C27827…C9A5B`. Для R2-T06/«АвтоРусь» пользователь выполняет один новый общий USER_UI по `checks/AT-R2-T06-AUTORUS.md` на PE `B420E870…62C7C4` с fixture SHA-256 `9BEEFE95…F68DB`; прежний UI-04 FAIL сохранён как регрессия, новый USER_UI NOT_RUN и задача IMPLEMENTED. Для Armtek требуются собственные VERIFIED паспорт и доступ. Финальный benchmark R0-T07 и числовые серии AT-64…AT-66 выполняются в конце разработки на финальном release и физическом HDD-стенде; для PDF остаётся проверка на втором Windows-ПК без установленного шрифта.
