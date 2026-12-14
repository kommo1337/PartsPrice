# Отчёт о миграции ТЗ v0.3

**Состояние:** ACCEPTED — `docs-baseline-1.0` принята пользователем и зафиксирована  
**Действующие дополнения:** `stock-sqlite-1.0` ([склад](../checks/CHANGE_STOCK_SQLITE.md)) и `development-flow-1.0` ([порядок разработки и приёмки](acceptance/WORKFLOW.md)) приняты пользователем  
**Исходный файл:** `TZCarPrice.md`  
**Название:** «Техническое задание: “Проценка запчастей”»  
**Версия:** 0.3 от 13.12.2026  
**Размер:** 203044 байта  
**SHA-256:** `90253eeb58556e78df096d837432bd89a6d17abe01a1367359ae5ff1d0d4b0db`  
**Архив:** `../archive/TZ_v0.3.md` — побайтовая копия без редакционных изменений.

## Исходные ограничения

- На момент исходной `docs-baseline-1.0` образец `sklad.dat` и побайтовая спецификация отсутствовали. Логическая часть была перенесена; прежний физический контракт имел `UNVERIFIED`. Последующее решение `stock-sqlite-1.0` описано ниже.
- API, доступы, региональные endpoint, лимиты, идемпотентность и безопасные процедуры заказа Rossko, «АвтоРусь» и Armtek не подтверждены. Создаётся только шаблон паспорта; конкретные возможности остаются неизвестными.
- Mock подтверждает только внутренний контракт и не заменяет AT-72.
- Источником миграции является только ТЗ v0.3; удалённые требования прежних версий не восстанавливаются.

## Последующее изменение `stock-sqlite-1.0`

После исходной миграции пользователь предоставил реальный `sklad.db` и подтвердил его как источник всех товаров склада автосервиса. Принятое изменение зафиксировано в [../checks/CHANGE_STOCK_SQLITE.md](../checks/CHANGE_STOCK_SQLITE.md). Действующий [sklad-sqlite-v1.md](contracts/sklad-sqlite-v1.md) имеет `VERIFIED` на основании реального файла, точной SQLite-схемы/EF-миграций, read-only inspection и ожидаемых остатков.

SHA-256 эталона — `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5`. В нём 7 позиций, 43 номера и 7 операций `Приход`; `quick_check=ok`, FK-ошибок нет. Прежний `sklad-dat-v1.md` сохранён только как историческая запись. R0-T06 допущена как `NOT_STARTED`; реализация и её AT ещё не выполнялись.

AT-09/10/11/14/15 и результат AT-58 изменены через явный реестр `APPROVED_AT_OVERRIDES` в `../checks/check_docs.py`. Утверждения ниже о побайтовом совпадении AT и блокировке склада относятся к завершённому этапу `docs-baseline-1.0`. Архив `TZ_v0.3.md` и его SHA-256 не изменены.

## Последующее изменение `development-flow-1.0`

Пользователь принял ускоренный порядок выполнения без изменения ожидаемых результатов AT: матрица проверок до кода, быстрые автоматические проверки логики, один финальный автоматический контур кандидата и один объединённый пользовательский UI-прогон после полной реализации задачи. Несколько UI-пунктов одной задачи не требуют нескольких пользовательских прогонов. Полные NFR-серии остаются в конце разработки. Действующая норма и шаблон протокола находятся в [acceptance/WORKFLOW.md](acceptance/WORKFLOW.md); исходные AT и архив не изменены, прежние протоколы не переписываются.

## Карта разделов и пунктов

Диапазоны включают обе границы. После D2–D6 каждый исходный пункт имеет фактический нормативный или производный документ. Атомарные ID, контракты, AT и задачи каждого требования разрешаются через [TRACEABILITY.md](TRACEABILITY.md); таблица ниже фиксирует ответственность документов и не дублирует 323 отдельные связи.

| Исходные пункты | Фактическое назначение | Статус |
|---|---|---|
| 1.1–1.9 | `requirements/PRODUCT.md` | MIGRATED |
| 2, все термины таблицы | `GLOSSARY.md` | MIGRATED |
| 3.1–3.16 | `requirements/PRODUCT.md`; профильные ссылки после D3 | MIGRATED |
| 4.1, таблица релизов | `requirements/PRODUCT.md`; производный состав в `plans/ROADMAP.md` | MIGRATED |
| 4.2.1–4.2.4 | `requirements/PRODUCT.md`; `plans/ROADMAP.md` | MIGRATED |
| 4.3, пункты 1–10 | `requirements/PRODUCT.md` | MIGRATED |
| 5.1.1–5.1.8 | `requirements/NUMBERS_AND_ANALOGS.md` | MIGRATED |
| 5.2, шаги 1–14 | `requirements/PRODUCT.md`; профильные ссылки | MIGRATED |
| 5.3.1–5.3.3 | `requirements/PRODUCT.md`; `ORDERS.md` по единственной ответственности | MIGRATED |
| 5.4.1–5.4.2 | `requirements/PRODUCT.md`; `SUPPLIERS.md` по единственной ответственности | MIGRATED |
| 5.5.1–5.5.3 | `requirements/DATA_MODEL.md`; `UI_UX.md` по единственной ответственности | MIGRATED |
| 5.6.1–5.6.2 | `requirements/UI_UX.md`; `DATA_MODEL.md` по единственной ответственности | MIGRATED |
| 6.1–6.12 | `requirements/ARCHITECTURE.md`; `ADR/0001` | MIGRATED |
| 7.1.1–7.1.3 | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 7.2.1–7.2.6 | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 7.3.1–7.3.4, таблица сущностей | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 7.4.1–7.4.4 | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 7.5.1–7.5.7 | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 8.1.1–8.1.5 | `requirements/LOCAL_STOCK.md`; `contracts/sklad-dat-v1.md` | MIGRATED |
| 8.2.1–8.2.6 | `requirements/LOCAL_STOCK.md`; `contracts/sklad-dat-v1.md` | MIGRATED |
| 8.3.1–8.3.8 | `requirements/LOCAL_STOCK.md`; `contracts/sklad-dat-v1.md` | MIGRATED |
| 9.1.1–9.1.4 | `requirements/NUMBERS_AND_ANALOGS.md` | MIGRATED |
| 9.2.1–9.2.4 | `requirements/NUMBERS_AND_ANALOGS.md` | MIGRATED |
| 9.3.1–9.3.6 | `requirements/NUMBERS_AND_ANALOGS.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 9.4.1–9.4.6 | `requirements/NUMBERS_AND_ANALOGS.md`; `SUPPLIERS.md` по единственной ответственности | MIGRATED |
| 10.1.1–10.1.4 | `requirements/SUPPLIERS.md`; `contracts/supplier-capabilities.md` | MIGRATED |
| 10.2.1–10.2.2 | `requirements/SUPPLIERS.md`; `suppliers/TEMPLATE.md` | MIGRATED |
| 10.3, вся capability matrix | `requirements/SUPPLIERS.md`; `contracts/supplier-capabilities.md` | MIGRATED |
| 10.4.1–10.4.4 | `requirements/SUPPLIERS.md`; факты реестра в `contracts/supplier-capabilities.md` | MIGRATED |
| 10.5.1–10.5.4 | `requirements/SUPPLIERS.md`; ручные поля в `DATA_MODEL.md` | MIGRATED |
| 10.6.1–10.6.4 | `requirements/SECURITY.md`; `SUPPLIERS.md` ссылками | MIGRATED |
| 10.7.1–10.7.5 | `requirements/SUPPLIERS.md` | MIGRATED |
| 10.8, таблица; 10.8.1–10.8.2 | `requirements/SUPPLIERS.md`; `SECURITY.md` ссылками | MIGRATED |
| 10.9.1–10.9.4 | `requirements/SUPPLIERS.md` | MIGRATED |
| 11.1.1–11.1.2 | `requirements/DATA_MODEL.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 11.2.1–11.2.5 | `requirements/PRICING.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 11.3, таблица; 11.3.1–11.3.2 | `requirements/DATA_MODEL.md` | MIGRATED |
| 11.4.1–11.4.4 | `requirements/DATA_MODEL.md` | MIGRATED |
| 11.5.1–11.5.4 | `requirements/PRICING.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 11.6.1–11.6.3 | `requirements/PRICING.md`; `ORDERS.md` ссылками | MIGRATED |
| 11.7.1–11.7.4 | `requirements/DATA_MODEL.md`; `PRICING.md` по единственной ответственности | MIGRATED |
| 12.1–12.12 | `requirements/UI_UX.md`; профильные ссылки на `NUMBERS_AND_ANALOGS.md` | MIGRATED |
| 13.1.1–13.1.5 | `requirements/PRICING.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 13.2.1–13.2.4 | `requirements/PRICING.md` | MIGRATED |
| 13.3.1–13.3.5 | `requirements/PRICING.md`; `PROPOSALS.md` ссылками | MIGRATED |
| 14.1.1–14.1.6 | `requirements/PROPOSALS.md`; `contracts/sqlite-schema.md` | MIGRATED |
| 14.2.1–14.2.5 | `requirements/PROPOSALS.md`; `contracts/proposal-states.md` | MIGRATED |
| 14.3.1–14.3.3 | `requirements/PROPOSALS.md`; `DATA_MODEL.md` ссылками | MIGRATED |
| 14.4.1–14.4.5 | `requirements/PROPOSALS.md` | MIGRATED |
| 14.5.1–14.5.3 | `requirements/PROPOSALS.md` | MIGRATED |
| 15.1.1–15.1.5 | `requirements/ORDERS.md` | MIGRATED |
| 15.2.1–15.2.4 | `requirements/ORDERS.md` | MIGRATED |
| 15.3.1–15.3.3 | `requirements/ORDERS.md` | MIGRATED |
| 15.4.1–15.4.5 | `requirements/ORDERS.md`; `contracts/order-states.md` | MIGRATED |
| 15.5.1–15.5.7 | `requirements/ORDERS.md`; `contracts/order-states.md` | MIGRATED |
| 15.6.1–15.6.3 | `requirements/ORDERS.md` | MIGRATED |
| 15.7.1–15.7.5 | `requirements/ORDERS.md` | MIGRATED |
| 15.8.1–15.8.7 | `requirements/ORDERS.md`; `contracts/order-states.md` | MIGRATED |
| 16.1–16.11, включая 16.3.1 и таблицу shortcuts | `requirements/UI_UX.md` | MIGRATED |
| 17.1–17.12 | `requirements/SECURITY.md` | MIGRATED |
| 18.1–18.10 | `requirements/RELIABILITY.md` | MIGRATED |
| 19.1, расчётный набор | `requirements/NONFUNCTIONAL.md` | MIGRATED |
| 19.2.1–19.2.3 | `requirements/NONFUNCTIONAL.md` | MIGRATED |
| 19.3.1–19.3.7 | `requirements/NONFUNCTIONAL.md` | MIGRATED |
| 19.4.1–19.4.3 | `requirements/NONFUNCTIONAL.md` | MIGRATED |
| 19.5.1–19.5.6 | `requirements/NONFUNCTIONAL.md`; `acceptance/AT-PERFORMANCE.md` | MIGRATED |
| 20.0.1–20.0.3 | Общие правила в пяти `acceptance/AT-*.md` ссылкой на `AT-PERFORMANCE.md` | MIGRATED |
| 20.1, AT-01–AT-08 | `acceptance/AT-LOCAL.md` | MIGRATED |
| 20.2, AT-09–AT-16 | `acceptance/AT-LOCAL.md` | MIGRATED |
| 20.3, AT-17–AT-27 | `acceptance/AT-NETWORK.md`; AT-27 — backlog | MIGRATED |
| 20.4, AT-28–AT-37 | `acceptance/AT-COMMERCIAL.md` | MIGRATED |
| 20.5, AT-38–AT-45 | `acceptance/AT-COMMERCIAL.md` | MIGRATED |
| 20.6, AT-46–AT-58 | `acceptance/AT-ORDERS.md` | MIGRATED |
| 20.7, AT-59–AT-71 | `acceptance/AT-PERFORMANCE.md` | MIGRATED |
| 20.7, AT-72 | `acceptance/AT-NETWORK.md` | MIGRATED |
| 20.7, AT-73–AT-75 | `acceptance/AT-PERFORMANCE.md` | MIGRATED |
| 21.1.1–21.1.4 | `plans/RELEASE_0.md`; производная дорожная карта | MIGRATED |
| 21.2.1–21.2.3 | `plans/RELEASE_1.md`; производная дорожная карта | MIGRATED |
| 21.3.1–21.3.3 | `plans/RELEASE_2.md`; производная дорожная карта | MIGRATED |
| 21.4.1–21.4.3 | `plans/RELEASE_3.md`; производная дорожная карта | MIGRATED |
| 21.5.1–21.5.3 | `plans/RELEASE_4_BACKLOG.md` | MIGRATED |
| 21.6.1–21.6.3 | `plans/ROADMAP.md`; профильные ссылки | MIGRATED |
| 22.1–22.6 | `requirements/ARCHITECTURE.md` и `LOCAL_STOCK.md` по ответственности | MIGRATED |
| 23.1–23.6 | `GOVERNANCE.md` | MIGRATED |

## Реестр AT

Все AT-01…AT-75 присутствуют ровно один раз без изменения номеров: AT-01…16 → `acceptance/AT-LOCAL.md`; AT-17…27 и AT-72 → `acceptance/AT-NETWORK.md`; AT-28…45 → `acceptance/AT-COMMERCIAL.md`; AT-46…58 → `acceptance/AT-ORDERS.md`; AT-59…71 и AT-73…75 → `acceptance/AT-PERFORMANCE.md`. Каждый AT оформлен отдельным блоком. Автоматическая сверка подтвердила совпадение релиза, шагов и ожидаемого результата с исходными таблицами.

## Редакционные исправления

- В PRD-016 опечатка источника «отстутсвие» исправлена на «отсутствии» без изменения смысла п. 3.7.
- Составные пункты разделены на атомарные проверяемые требования; источник каждого ID сохранён. Нормативные слова и ограничения не ослаблялись.
- Архивный источник не редактировался; SHA-256 после миграции совпадает с исходным.

## Противоречия

При миграции и смысловом ревью противоречия, требующие решения пользователя, не выявлены. Внешние ограничения не классифицировались как противоречия и не разрешались выдуманными данными.

## Автоматическая проверка D6

Команда `python checks/check_docs.py` завершилась успешно.

| Проверка | Результат |
|---|---|
| Уникальные requirement ID с источником, релизом и проверкой | 323 |
| AT с полным форматом и исходными шагами/результатами | 75 |
| Задачи с требованиями, зависимостями, AT/измерениями и критериями | 42 |
| Requirement ID, связанные хотя бы с одной задачей | 323/323 |
| Нумерованные пункты источника, покрытые картой/требованиями | 350/350 |
| Обратные связи requirement ↔ AT | Пройдены |
| Относительные файловые ссылки и Markdown-таблицы | Пройдены |
| SHA-256 архива | Совпадает с исходным |
| `src/`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `*.rs` | Отсутствуют |

## Ручное смысловое ревью D6

| Область | Подтверждение |
|---|---|
| Независимость и read-only | PRD-003/PRD-024, STOCK-001…STOCK-003/STOCK-018/STOCK-020 |
| Нормализация и аналоги | NUM-009…NUM-012/NUM-021…NUM-028; транзитивность запрещена |
| Деньги и округление | PRICE-001…PRICE-027; формулы PRICE-020/PRICE-021 и пример PRICE-022 совпадают |
| Состояния предложения | PROP-007…PROP-010 и полная таблица `proposal-states.md` |
| Оси заказа и durable/UNKNOWN | ORD-013…ORD-023 и `order-states.md`; commit предшествует сети, recovery не повторяет вызов |
| HTTPS и секреты | SEC-001…SEC-014; unknown capability=false |
| Бюджеты и стенд | NFR-001…NFR-020; значения/серии/HDD-стенд сохранены |
| Релизы | PRD-026…PRD-034 и планы; локальный MVP независим от API |
| Mock/неприменимость | PRD-034 и AT-72; mock не является реальной интеграцией |
| Внешние неизвестные | Физическая часть склада не заполнена предположениями; реальные паспорта не созданы |

Потерянных или самостоятельно разрешённых противоречивых требований в проверенных контурах не обнаружено.

## Пять документационных сценариев

Прогоны выполнены по активным документам без архивного ТЗ и без кода.

| Сценарий | Маршрут и результат |
|---|---|
| «Чтение склада» | `AGENTS.md` → `LOCAL_STOCK.md`/STOCK-006 → `sklad-dat-v1.md` → `AT-LOCAL.md`; видны `UNVERIFIED` и `BLOCKED` в R0-T06/R1-T03 — PASS |
| «Ручная цена склада» | `AGENTS.md` → `PRICING.md`/PRICE-015/PRICE-024 → STOCK-019 → AT-16/AT-36; сетевые документы не нужны — PASS |
| «Повторная отправка заказа» | `ORDERS.md`/ORD-015/ORD-020…ORD-023/ORD-030 → `order-states.md` → AT-50/AT-51/AT-55; новый attempt только после сверки/подтверждения — PASS |
| «Подключение поставщика» | `SUPPLIERS.md`/SUP-002/SUP-005/SUP-006 → `supplier-capabilities.md` → `suppliers/TEMPLATE.md` → AT-72; unknown=false и блокировка R2-T06 — PASS |
| «Изменение лимита памяти» | `NONFUNCTIONAL.md`/NFR-002/NFR-020 → PRD-006 → `GOVERNANCE.md`; требуется отдельное изменение нормы после измерений, код/план не меняется — PASS |

## Итог `docs-baseline-1.0`

- Требованиям присвоены постоянные ID; [TRACEABILITY.md](TRACEABILITY.md) обновлена после планов и содержит все 323 связи с задачами.
- `sqlite-schema.md`, `proposal-states.md`, `order-states.md` имеют `VERIFIED`; `sklad-dat-v1.md` и `supplier-capabilities.md` — `UNVERIFIED` с конкретными условиями снятия.
- Созданы только четыре заданных ADR и шаблон поставщика; реальных паспортов нет.
- Проект исходного кода не создавался.
- Пользователь принял `docs-baseline-1.0`. Перечень и SHA-256 файлов: [../checks/BASELINE_1.0.md](../checks/BASELINE_1.0.md).
- Документационный этап завершён со статусом `ACCEPTED`. Разрешённые следующие направления: верификация склада, паспорта поставщиков либо независимая задача релиза 0 после отдельной команды пользователя.


## Фактическая проверка реализации R0-T07 — 2026-12-13

Реализован воспроизводимый измерительный контур для расчётного склада, 100 000 предложений/1 000 000 позиций, связанных заказов, warm-up/итераций, p95/max, private bytes и циклов PDF/backup. Финальный PE R0-T08 прошёл AT-67; функциональный UI prototype также PASS.

По решению пользователя финальный benchmark перенесён на окончание разработки. Он остаётся обязательным для R0-T07 вместе с физическим HDD-стендом NFR-015…NFR-019, пятью холодными перезапусками и полным протоколом. Preliminary development-прогоны не изменяют итоговый статус и не засчитываются как приёмка. Числовые бюджеты и исходные нормы не изменялись. Факт и блокировка: [AT-R0-T07](../checks/AT-R0-T07.md).
