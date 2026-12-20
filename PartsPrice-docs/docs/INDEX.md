# Карта документации

## Порядок чтения

1. [../AGENTS.md](../AGENTS.md) — маршрут к профильному контуру.
2. [../STATE.md](../STATE.md) — готовность, статусы и внешние блокировки.
3. Профильное требование → связанный контракт → AT → задача релиза.
4. [TRACEABILITY.md](TRACEABILITY.md) — поиск связей по ID, без самостоятельных норм.

Архив запрещено использовать для реализации и приёмки. `../archive/TZ_v0.3.md` нужен только для аудита миграции.

## Нормативные требования

| Область | Документ |
|---|---|
| Продукт, сценарии, границы | [requirements/PRODUCT.md](requirements/PRODUCT.md) |
| Платформа, модули, потоки | [requirements/ARCHITECTURE.md](requirements/ARCHITECTURE.md) |
| Предложения, SQLite, история, backup | [requirements/DATA_MODEL.md](requirements/DATA_MODEL.md) |
| Собственный склад | [requirements/LOCAL_STOCK.md](requirements/LOCAL_STOCK.md) |
| Ввод, номера, прямые аналоги | [requirements/NUMBERS_AND_ANALOGS.md](requirements/NUMBERS_AND_ANALOGS.md) |
| Источники, capability, сеть | [requirements/SUPPLIERS.md](requirements/SUPPLIERS.md) |
| Деньги, наценка, ручные цены | [requirements/PRICING.md](requirements/PRICING.md) |
| Предложения клиентам, версии, PDF | [requirements/PROPOSALS.md](requirements/PROPOSALS.md) |
| Заказы и отправка | [requirements/ORDERS.md](requirements/ORDERS.md) |
| UI и UX | [requirements/UI_UX.md](requirements/UI_UX.md) |
| Секреты, HTTPS, персональные данные | [requirements/SECURITY.md](requirements/SECURITY.md) |
| Ошибки и восстановление | [requirements/RELIABILITY.md](requirements/RELIABILITY.md) |
| Объёмы, память, скорость, размер, стенд | [requirements/NONFUNCTIONAL.md](requirements/NONFUNCTIONAL.md) |

## Контракты

- [contracts/sklad-sqlite-v1.md](contracts/sklad-sqlite-v1.md) — `VERIFIED` контракт внешнего read-only SQLite-склада и его эталон.
- [contracts/sqlite-schema.md](contracts/sqlite-schema.md) — собственные данные приложения.
- [contracts/proposal-states.md](contracts/proposal-states.md) — состояния предложения.
- [contracts/order-states.md](contracts/order-states.md) — независимые оси заказа.
- [contracts/supplier-capabilities.md](contracts/supplier-capabilities.md) — capability и неизвестные внешние возможности.
- [suppliers/TEMPLATE.md](suppliers/TEMPLATE.md) — шаблон паспорта.
- Паспорта поставщиков: [Rossko](suppliers/ROSSKO.md) — VERIFIED read-only поиск/прямые аналоги, [«АвтоРусь»](suppliers/AUTORUS.md) — VERIFIED точный поиск с явным брендом, [Armtek](suppliers/ARMTEK.md) — запись препятствий; источники в приложении ещё не включены.

## Приёмка

- [acceptance/WORKFLOW.md](acceptance/WORKFLOW.md) — обязательная матрица проверок, быстрый автоматический цикл и один общий пользовательский UI-прогон на полностью реализованную задачу.

- [acceptance/AT-LOCAL.md](acceptance/AT-LOCAL.md) — ввод, номера, аналоги, склад.
- [acceptance/AT-NETWORK.md](acceptance/AT-NETWORK.md) — сеть, адаптеры, реальная интеграция.
- [acceptance/AT-COMMERCIAL.md](acceptance/AT-COMMERCIAL.md) — коммерческая модель, предложения, PDF.
- [acceptance/AT-ORDERS.md](acceptance/AT-ORDERS.md) — заказы.
- [acceptance/AT-PERFORMANCE.md](acceptance/AT-PERFORMANCE.md) — безопасность, хранение, ресурсы, UX.
- [../checks/AT-67-R0-T01.md](../checks/AT-67-R0-T01.md) — фактический протокол toolchain и PE для R0-T01.
- [../checks/AT-R0-T02.md](../checks/AT-R0-T02.md), [../checks/AT-R0-T03.md](../checks/AT-R0-T03.md), [../checks/AT-R0-T04.md](../checks/AT-R0-T04.md) — протоколы нативного окна, SQLite и ограниченного HTTPS с evidence и границами прототипного объёма.
- [../checks/AT-R0-T05.md](../checks/AT-R0-T05.md), [../checks/AT-R0-T06.md](../checks/AT-R0-T06.md), [../checks/AT-R0-T07.md](../checks/AT-R0-T07.md), [../checks/AT-R0-T08.md](../checks/AT-R0-T08.md) — Unicode PDF, read-only SQLite склад, development-измерения/блокировка стенда и паспорта-препятствия поставщиков.
- [../checks/AT-R1-T01.md](../checks/AT-R1-T01.md), [../checks/AT-R1-T02.md](../checks/AT-R1-T02.md), [../checks/AT-R1-T03.md](../checks/AT-R1-T03.md) — фактические протоколы ввода/нормализации, схемы 3/миграций и production-складского поиска; выполнены до введения `development-flow-1.0`.

## Решения, планы и управление

- [adr/0001-rust-native-win32.md](adr/0001-rust-native-win32.md), [adr/0002-sqlite-for-application-data.md](adr/0002-sqlite-for-application-data.md), [adr/0003-independent-read-only-stock-reader.md](adr/0003-independent-read-only-stock-reader.md), [adr/0004-safe-order-submission.md](adr/0004-safe-order-submission.md).
- [../plans/ROADMAP.md](../plans/ROADMAP.md) и планы релизов в `../plans/`.
- [GOVERNANCE.md](GOVERNANCE.md), [GLOSSARY.md](GLOSSARY.md), [MIGRATION_REPORT.md](MIGRATION_REPORT.md), [TRACEABILITY.md](TRACEABILITY.md).
- [../checks/CHANGE_STOCK_SQLITE.md](../checks/CHANGE_STOCK_SQLITE.md) — принятое пользователем изменение внешнего склада на `sklad.db`.
- [DEPENDENCY_INVENTORY.md](DEPENDENCY_INVENTORY.md) — фактический белый список зависимостей, features, лицензий и встроенных ресурсов.
- [../checks/DOCUMENTATION_CHECKS.md](../checks/DOCUMENTATION_CHECKS.md) — автоматические и ручные проверки.
- [../checks/inspect_stock_reference.py](../checks/inspect_stock_reference.py) — read-only проверка эталонного `sklad.db` и его ожидаемых остатков.
