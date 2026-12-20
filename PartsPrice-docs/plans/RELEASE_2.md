# Релиз 2 — онлайн-поиск

Каждый реальный адаптер принимается отдельно по PRD-028/PRD-032/PRD-034. Mock не заменяет AT-72.

### R2-T01 — Координатор и постепенные результаты
**Статус:** IMPLEMENTED  
**Зависимости:** R1-T14  
**Читаемые документы:** `SUPPLIERS.md`, `NUMBERS_AND_ANALOGS.md`, `UI_UX.md`, `ARCHITECTURE.md`, `AT-NETWORK.md`  
**Требования:** PRD-015, PRD-028, PRD-036…PRD-038, ARCH-009, ARCH-012, ARCH-013, SUP-028, SUP-031…SUP-034, UI-001, UI-002, UI-009, UI-017…UI-019  
**Объём:** `search_id`, очереди/workers, batch UI, cancel/late callback и новый поиск.  
**Вне объёма:** смешение search ID и фоновая сеть после закрытия.  
**Ожидаемые результаты:** постепенные независимые результаты с отзывчивым UI.  
**AT и измерения:** AT-17…AT-21, AT-64, AT-73.  
**Критерий завершения:** coordinator/cancel/retry source и бюджеты пройдены.  
**Обновить:** `STATE.md`, AT-NETWORK, `TRACEABILITY.md`.

### R2-T02 — Deadline и retry
**Статус:** IMPLEMENTED  
**Зависимости:** R0-T04, R2-T01  
**Читаемые документы:** `SUPPLIERS.md`, `ARCHITECTURE.md`, `SECURITY.md`, `AT-NETWORK.md`  
**Требования:** SUP-023…SUP-027, ARCH-011, ARCH-013, SEC-014, NFR-011  
**Объём:** monotonic deadline всех стадий, read-only retry, `Retry-After`, учёт WinHTTP retry.  
**Вне объёма:** order create retry и превышение фактических попыток.  
**Ожидаемые результаты:** ограниченное по времени/числу выполнение источника.  
**AT и измерения:** AT-18, AT-26; фактические вызовы/время.  
**Критерий завершения:** все задержки/retry укладываются в контрактные AT.  
**Обновить:** `STATE.md`, AT-NETWORK, transport protocol.

### R2-T03 — Безопасный разбор ответов
**Статус:** IMPLEMENTED  
**Зависимости:** R0-T04, R2-T01  
**Читаемые документы:** `SUPPLIERS.md`, `SECURITY.md`, `DATA_MODEL.md`, `PRICING.md`, `RELIABILITY.md`, `AT-NETWORK.md`  
**Требования:** SUP-029…SUP-031, SEC-004…SEC-010, SEC-014, DATA-025…DATA-033, PRICE-001…PRICE-005, OPS-001…OPS-006  
**Объём:** schema validation, response limits, JSON/XML safety, money lexical parsing и redaction.  
**Вне объёма:** DTD/external entities/script, угадывание случайных цен/номеров.  
**Ожидаемые результаты:** проверенные предложения либо изолированная ошибка.  
**AT и измерения:** AT-20, AT-22…AT-26, AT-28…AT-32, AT-37, AT-59.  
**Критерий завершения:** malformed/limits/TLS/redirect и валидные строки проверены.  
**Обновить:** `STATE.md`, AT-NETWORK, diagnostics protocol.

### R2-T04 — Capability и настройки источников
**Статус:** IMPLEMENTED  
**Зависимости:** R0-T08, R1-T02  
**Читаемые документы:** `SUPPLIERS.md`, `supplier-capabilities.md`, `SECURITY.md`, `DATA_MODEL.md`, `AT-NETWORK.md`  
**Требования:** PRD-008, PRD-015, PRD-031…PRD-034, SUP-001…SUP-018, SUP-035, DATA-038, SEC-001…SEC-005  
**Объём:** состояния, доступы/DPAPI, connection check, per-capability включение и ручной fallback.  
**Вне объёма:** unknown=true, демонстрационные данные и постоянный polling.  
**Ожидаемые результаты:** источник включается только при подтверждённом контуре.  
**AT и измерения:** AT-20, AT-24, AT-59, AT-70, AT-72.  
**Критерий завершения:** unknown=false и состояния/доступы проверены.  
**Обновить:** `STATE.md`, паспорта, AT-72.

### R2-T05 — Сетевые прямые аналоги
**Статус:** IMPLEMENTED  
**Зависимости:** R1-T04, R2-T01, R2-T04  
**Читаемые документы:** `NUMBERS_AND_ANALOGS.md`, `SUPPLIERS.md`, `supplier-capabilities.md`, `AT-LOCAL.md`, `AT-NETWORK.md`  
**Требования:** NUM-007, NUM-017…NUM-028, SUP-007, SUP-008, SUP-013, SUP-014  
**Объём:** связи исходного ответа, вторая фаза, fan-out limits, дедупликация и provenance.  
**Вне объёма:** расширение из ответа аналога и неподтверждённая normalized-дедупликация.  
**Ожидаемые результаты:** только прямые аналоги в общем deadline.  
**AT и измерения:** AT-04, AT-05, AT-08, AT-18, AT-19.  
**Критерий завершения:** транзитивности нет; лимиты/очередь/результаты видны.  
**Обновить:** `STATE.md`, AT-LOCAL/AT-NETWORK, `TRACEABILITY.md`.

### R2-T06 — Специализированный адаптер поставщика
**Статус:** IMPLEMENTED — «АвтоРусь» и Rossko реализованы, общий AUTO и оба AT-72 PASS; USER_UI обоих NOT_RUN  
**Зависимости:** R2-T01…R2-T05; `VERIFIED` паспорт и доступ конкретного поставщика  
**Читаемые документы:** `SUPPLIERS.md`, `supplier-capabilities.md`, паспорт поставщика, `SECURITY.md`, `DATA_MODEL.md`, `AT-NETWORK.md`  
**Требования:** PRD-016, PRD-028, PRD-032…PRD-035, SUP-002…SUP-018, SUP-023…SUP-035, UI-022  
**Объём:** повторить задачу отдельно для каждого готового источника; реальные mapping/capability и контрактные тесты. Для «АвтоРуси» — выбор бренда перед `offers` при нескольких кандидатах. Для Rossko — production SOAP `GetCheckoutDetails`/`GetSearch`, DPAPI KEY1/KEY2, сохранённые delivery/address и только непосредственные `crosses/Part`.  
**Вне объёма:** универсальный JSON для SOAP, обход Security Check, фиктивный адаптер и order create.  
**Ожидаемые результаты:** отдельно принятый реальный адаптер либо конкретная блокировка.  
**AT и измерения:** AT-17…AT-26, AT-68, AT-72 для включённого источника.  
**Критерий завершения:** реальный поиск совпадает с паспортом; mock не засчитан как AT-72. Для «АвтоРуси» множественный выбор бренда проходит UI-022 без запроса `offers` до ответа пользователя.  
**Обновить:** паспорт/capability, `STATE.md`, AT-72, release protocol.

### R2-T07 — Приёмка онлайн-релиза
**Статус:** NOT_STARTED  
**Зависимости:** R2-T01…R2-T05; для каждого заявленного адаптера — R2-T06  
**Читаемые документы:** `PRODUCT.md`, `SUPPLIERS.md`, `SECURITY.md`, `NONFUNCTIONAL.md`, все acceptance  
**Требования:** PRD-028, PRD-032, PRD-034, NFR-001…NFR-020  
**Объём:** контрактные/реальные проверки, регрессия локального MVP и протокол по каждому источнику.  
**Вне объёма:** обязательный универсальный JSON и удаление AT недоступного поставщика.  
**Ожидаемые результаты:** принятые адаптеры и явные неприменимые внешние проверки.  
**AT и измерения:** AT-17…AT-26, AT-64…AT-67, AT-72, AT-73; связанные регрессии.  
**Критерий завершения:** применимые AT пройдены без ослабления релиза 1.  
**Обновить:** `STATE.md`, полный release protocol, `TRACEABILITY.md`.
