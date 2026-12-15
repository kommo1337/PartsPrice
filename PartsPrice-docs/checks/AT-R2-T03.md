# Протокол R2-T03 — Безопасный разбор ответов

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-14, до изменения реализации  
**Граница:** `partsprice-contract-v1` — тестовый envelope для проверки parser/validator, не универсальный адаптер и не схема поставщика. Обязательны `schema`, `search_id`, `incomplete`, `offers`; каждый offer содержит `brand`, `offered_raw`, `offered_type`, `name`, `match_type`, `price`, `currency`, `basis`, `package_item_qty`, `availability`, `delivery_unit`, `delivery_min`, `delivery_max`, `delivery_raw`, `moq`, `step`, `observed_utc`; nullable/optional — `brand`, `offer_id`, `warehouse`, `external_url`, `observed_raw`, `expires_utc`, `maximum_qty`, `analog_provenance`, `request_raw`, `diagnostic`. Для потокового JSON порядок envelope фиксирован: `schema`, `search_id`, `incomplete`, `offers`. `request_raw` обязателен при batch-группировке больше одной строки; `analog_provenance` обязателен для `DIRECT_ANALOG`. Любые иные mapping/capability определяет будущий VERIFIED паспорт.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| AT-22/31, SUP-030/031, DATA-025/026, PRICE-001…005 | AUTO | Строгая schema и `search_id`; обязательные поля, конкретные enums, RUB и lexical money без double/exponent; отрицательные/нулевые/overflow значения изолированы от auto/API; чужой `search_id` отклоняется |
| AT-23/29, SUP-029, SEC-006, NFR-003 | AUTO | Ответ после decompress ≤16 МиБ, JSON/XML depth ≤64, текст ≤16 КиБ, ≤5 000 offers с явной неполнотой, DTD/external entity/foreign schema запрещены; паника/внешняя загрузка отсутствует; sampled private bytes фиксируются, полный NFR не переносится в AUTO |
| AT-20/22, OPS-001…006 | AUTO | Ошибка одного envelope/строки не отменяет другие источники/валидные строки; стабильный код, безопасная причина и действие; ошибка доступа не превращается в пустой успех |
| AT-24…26, SEC-004/005/008/009/014 | AUTO | TLS/redirect/retry regression R2-T02; URL host allowlist; redacted diagnostic fragment ≤4 КиБ без Authorization/cookie/query секрета/контакта; полный response не сохраняется |
| AT-28…32/37 | AUTO | Перенос валидных данных в общую модель: exact/lower bound/unknown наличия, единицы/min/max срока, basis/package, MOQ/step, dedup только source+attempt, конфликт offer ID; подтверждение количества — существующая UI-модель |
| AT-59/70 | AUTO + USER_UI | DPAPI/re-entry и ручной fallback; UI видит только проверенные ошибки либо валидные строки |
| AT-67 | AUTO | PE, отсутствие новых зависимостей/внешних runtime parser DLL |
| Реальные JSON/SOAP mapping поставщиков, AT-72 | NOT_APPLICABLE | Нет VERIFIED passport; случайный HTML/JSON/Security Check не разбирается как предложения; DTD/script не выполняется |
| Полные серии памяти | FINAL_BENCHMARK | Расчётный набор и физический стенд в конце разработки |

## Итоги AUTO

**AUTO: PASS.** `src/response.rs` потоково разбирает test-only JSON/XML envelope без полного DOM. Проверены обязательные поля, `search_id`, changed schema, UTF-8/Unicode, RUB/целочисленные копейки без exponent/double, availability/delivery/basis/MOQ, нулевая и не-RUB цена, переполнение, duplicate/conflict offer ID. Другие валидные строки и источники сохраняются; ошибки содержат машинный код и действие.

16 МиБ+1, JSON/XML depth 65, текст 16 КиБ+1, DTD/external entity/foreign schema и 5 001-я строка отклонены либо ограничены с явной неполнотой. Первые 5 000 строк не дедуплицируются между разными attempt. Полные ответы не сохраняются; диагностика редактируется до 4 КиБ без тестовых секретов и контакта. Sampled private bytes selftest — **21 864 448 байт** при пределе 96 МиБ; это AUTO-контур, не полный NFR benchmark.

**PE / SHA-256:** `artifacts/r2-t01-t04/PartsPrice.exe`, 2 252 288 байта; `44397F73C0071D59F1800EFEAC24F31BA39A2FEF0BF207BB956E27FC50F018C3`. Доказательства: [parser/selftest](evidence/R2-T01-T04/r2-selftest.stdout.txt), [сводный AUTO](evidence/R2-T01-T04/r2-acceptance-report.json), [PE](evidence/R2-T01-T04/pe-report.json). Реальные SOAP/JSON mapping и AT-72 остаются NOT_APPLICABLE до VERIFIED паспорта.

## Пользовательский интерфейс

Сценарный `USER_UI=NOT_APPLICABLE`: новых самостоятельных UI-действий нет; отображение ошибок/валидных строк и ручной fallback проверяются общими чек-листами R2-T01/R2-T04. Parser и отсутствие внешних сущностей обязательно проверяются AUTO, не ручным UI.
