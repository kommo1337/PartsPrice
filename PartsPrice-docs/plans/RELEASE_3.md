# Релиз 3 — заказы

API order включается только при подтверждённой capability; ручной сценарий не имитирует отправку. Реальные побочные вызовы требуют PRD-034.

### R3-T01 — Состав заказа и recheck
**Статус:** NOT_STARTED  
**Зависимости:** R1-T07; для API — R2-T06  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `PROPOSALS.md`, `PRICING.md`, `SUPPLIERS.md`, `AT-ORDERS.md`  
**Требования:** ORD-001…ORD-009, NUM-028, PRICE-010…PRICE-012, PROP-010…PROP-012, SUP-009, SUP-010  
**Объём:** основные варианты по поставщикам, исключение склада, recheck и сравнение условий.  
**Вне объёма:** автоматическая замена и create на этапе recheck.  
**Ожидаемые результаты:** валидный исходный состав и экран старых/новых условий.  
**AT и измерения:** AT-16, AT-31, AT-46…AT-48, AT-53.  
**Критерий завершения:** состав/recheck/структурные блокировки проверены.  
**Обновить:** `STATE.md`, AT-ORDERS, `TRACEABILITY.md`.

### R3-T02 — Явное подтверждение
**Статус:** NOT_STARTED  
**Зависимости:** R3-T01  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `UI_UX.md`, `SECURITY.md`, `AT-ORDERS.md`  
**Требования:** PRD-017, ORD-007…ORD-012, UI-003, UI-004, UI-006, UI-007  
**Объём:** именная кнопка, `order_id`/version/hash, invalidation, keyboard/focus/double events.  
**Вне объёма:** нейтральная кнопка, отправка по Esc/закрытию/потере фокуса.  
**Ожидаемые результаты:** подтверждение только актуального состава.  
**AT и измерения:** AT-46…AT-48, AT-51, AT-68.  
**Критерий завершения:** без явной активации ни один create не отправляется.  
**Обновить:** `STATE.md`, AT-ORDERS, UI protocol.

### R3-T03 — Durable attempt и double-submit lock
**Статус:** NOT_STARTED  
**Зависимости:** R1-T02, R3-T02  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `sqlite-schema.md`, `DATA_MODEL.md`, `adr/0004`, `AT-ORDERS.md`  
**Требования:** ORD-013, ORD-016…ORD-019, ORD-024, DATA-003, DATA-005, DATA-007…DATA-009  
**Объём:** UUID/payload hash, одна активная попытка, durable commit до сети и отдельный ответ.  
**Вне объёма:** сеть внутри/до транзакции и вторая попытка по queued event.  
**Ожидаемые результаты:** доказуемая граница перед create.  
**AT и измерения:** AT-49, AT-51, AT-62, AT-63.  
**Критерий завершения:** read connection видит attempt до вызова; failed commit запрещает сеть.  
**Обновить:** `STATE.md`, AT-ORDERS, schema/attempt protocol.

### R3-T04 — UNKNOWN, retry и восстановление
**Статус:** NOT_STARTED  
**Зависимости:** R3-T03  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `RELIABILITY.md`, `supplier-capabilities.md`, `AT-ORDERS.md`  
**Требования:** ORD-014, ORD-015, ORD-020…ORD-023, ORD-030, OPS-004, OPS-009, SUP-012, SUP-027  
**Объём:** timeout/connection/response failures, persisted recovery, ручная сверка и подтверждённый idempotent retry.  
**Вне объёма:** автоматический resend/refresh, новый ключ при retry, «точно не отправлено» после commit.  
**Ожидаемые результаты:** неизвестный результат и история попыток без дублей.  
**AT и измерения:** AT-26, AT-50, AT-55, AT-56, AT-73.  
**Критерий завершения:** crash/timeout/найден/отсутствует сценарии пройдены.  
**Обновить:** `STATE.md`, AT-ORDERS, capability passport.

### R3-T05 — Ответ и частичный заказ
**Статус:** NOT_STARTED  
**Зависимости:** R3-T03  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `proposal-states.md`, `DATA_MODEL.md`, `AT-ORDERS.md`  
**Требования:** PRD-020, ORD-009, ORD-013…ORD-015, ORD-019, ORD-025…ORD-027, PROP-007…PROP-010  
**Объём:** line-level mapping, accepted/rejected/quantity, фактический итог, незапрошенные позиции и производное предложение.  
**Вне объёма:** угадывание occurrence и автоматический заказ другому поставщику.  
**Ожидаемые результаты:** исходный состав и новые события с корректными осями.  
**AT и измерения:** AT-52, AT-53, AT-16.  
**Критерий завершения:** частичный/неоднозначный ответ и proposal transitions проверены.  
**Обновить:** `STATE.md`, AT-ORDERS, order/proposal protocol.

### R3-T06 — Ручной сайт
**Статус:** NOT_STARTED  
**Зависимости:** R1-T07, R3-T01  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `SECURITY.md`, `ARCHITECTURE.md`, `AT-ORDERS.md`  
**Требования:** PRD-033, ORD-004, ORD-014, ORD-028…ORD-030, SUP-010, SUP-020, ARCH-004, SEC-005  
**Объём:** согласованный текст, проверенный HTTPS-сайт, ручное подтверждение/внешний номер.  
**Вне объёма:** автоматическое заполнение произвольной корзины и API create ручного предложения.  
**Ожидаемые результаты:** честный manual state machine без утверждения проверки сайта.  
**AT и измерения:** AT-46, AT-54, AT-70.  
**Критерий завершения:** ручной сценарий и OPERATOR событие пройдены.  
**Обновить:** `STATE.md`, AT-ORDERS, supplier fallback.

### R3-T07 — Статусы и отмена
**Статус:** NOT_STARTED  
**Зависимости:** R3-T04…R3-T06; для remote capability — R2-T06  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `SUPPLIERS.md`, `SECURITY.md`, `AT-ORDERS.md`  
**Требования:** ORD-014, ORD-015, ORD-025, ORD-031…ORD-033, SUP-011, SUP-035, STOCK-018  
**Объём:** ручной refresh/отметки, local/remote cancel, получение без прихода.  
**Вне объёма:** timer polling, сеть после закрытия и запись `sklad.db`.  
**Ожидаемые результаты:** события с фактическим источником и сохранённым remote status.  
**AT и измерения:** AT-56…AT-58, AT-73.  
**Критерий завершения:** status/cancel/received и складская граница проверены.  
**Обновить:** `STATE.md`, AT-ORDERS, события/provenance protocol.

### R3-T08 — Приёмка заказов
**Статус:** NOT_STARTED  
**Зависимости:** R3-T01…R3-T07; для API поставщика — подтверждённый безопасный контур  
**Читаемые документы:** `ORDERS.md`, `order-states.md`, `SECURITY.md`, `NONFUNCTIONAL.md`, все acceptance  
**Требования:** PRD-029, PRD-033, PRD-034, ORD-001…ORD-033, NFR-001…NFR-020  
**Объём:** AT-46…AT-58, связанные security/performance и регрессия предыдущих релизов.  
**Вне объёма:** автоматический реальный заказ без разрешения и ослабление пройденных AT.  
**Ожидаемые результаты:** отдельный API/manual протокол по каждому способу.  
**AT и измерения:** AT-46…AT-58, AT-59…AT-69, AT-72…AT-74 в применимом объёме.  
**Критерий завершения:** PRD-029/PRD-034 и NFR-020 выполнены без дублей/скрытых заказов.  
**Обновить:** `STATE.md`, полный release protocol, `TRACEABILITY.md`.
