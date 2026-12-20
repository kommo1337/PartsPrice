# Технический паспорт «АвтоРусь»

**Состояние:** VERIFIED — авторизованный read-only `profile/me` и точный поиск `product/offers` с явной парой бренд/номер; RUB/PER_UNIT, НДС включён, только `multiplicity=1`  
**Поставщик:** «АвтоРусь»  
**Регион:** параметр региона в `offers` отсутствует; контур текущей учётной записи, фактические склады отгрузки сохранены в evidence  
**Версия паспорта:** 0.3-read-only-verified  
**Дата проверки:** 2026-12-20  
**Проверяющий:** PartsPrice R2-T06, авторизованный read-only probe  
**Состояние источника в приложении:** «Не проверен» до пользовательского включения; связанный DPAPI-профиль `AUTORUS_KEY`; адаптер, выбор бренда и connection check реализованы, сценарный USER_UI ожидается

Пользователь предоставил официальный OpenAPI-документ и сохранил ключ в приложении. `GET /papi/v1/profile/me` и один `POST /papi/v1/product/offers` для LUK `620316600` вернули HTTP 200 и `application/json`. Получена одна точная карточка LUK `620316600` с 16 предложениями. Пользователь подтвердил RUB за штуку и НДС включён; для первой версии разрешено принимать только `multiplicity=1`. `SEARCH_EXACT=true` для явной пары бренд/номер; остальные capability `false`. Персональные значения профиля, секрет и полный сырой ответ в доказательствах не сохраняются.

## Документация и доступ

| Поле | Значение | Источник/дата |
|---|---|---|
| Официальный портал | https://b2b.autorus.ru/ | 2026-12-13 |
| Официальная документация | [ARUS API, OpenAPI 3.1.0, версия v1](https://public.api.autorus.ru/papi/v1/openapi); [JSON-схема](https://public.api.autorus.ru/papi/v1/openapi.json) | Предоставлено пользователем и получено по HTTPS 2026-12-20 |
| SHA-256 OpenAPI JSON | `9EEE0FE9DB5305DC50A4976D7D9D5E8E9C457BBAA935043BCAC6844D9B658AAA`; 85 860 байт | [Локальная копия](../../checks/evidence/R2-T06-AUTORUS/openapi.json) |
| Назначение API | Официальный REST API описывает интегрированные решения и автоматизацию получения товаров/остатков/цен; доступ предоставляется персональным менеджером | Разделы 1–3 официального описания |
| Фактический доступ | `GET /papi/v1/profile/me`: HTTP 200, `application/json`, один вызов, 396,216 мс; retry/redirect=0 | [Redacted profile](../../checks/evidence/R2-T06-AUTORUS/profile.json), 2026-12-20 |
| Поисковый тест | `POST /papi/v1/product/offers`, LUK `620316600`: HTTP 200, одна точная карточка, 16 предложений, один вызов, 355,55 мс; retry/redirect=0 | [Redacted offers](../../checks/evidence/R2-T06-AUTORUS/offers-luk-620316600.json), SHA-256 `39912DC9E71C16329470E49A282A8505D38C10557D9E2F389E07AC4E78A9F623` |
| Brand resolution | `product/brands` 620316600: HTTP 200, два точных кандидата LUK и INA; пользователь выбрал диалог перед `offers` | [Redacted brands](../../checks/evidence/R2-T06-AUTORUS/brands-620316600.json), SHA-256 `1E6BB7E6148A60FFC34012C4A7A34B541C0EF08C99E85488BEE01022E75B68F7` |
| Production adapter AT-72 | Общий PE `B420E870…62C7C4`; `profile/me → brands → выбор LUK → offers`, 3 запроса, 16 строк, retry/redirect=0; одноразовая копия БД удалена | [adapter-real-suppliers-v2](../../checks/evidence/R2-T06-AUTORUS/adapter-real-suppliers-v2.json), SHA-256 `39B225A537C7E2089D6A7C774F1D1525D70BE7325CF103C34A4F0E4CA5D9D030` |
| Коммерческие условия | Пользователь подтвердил RUB за штуку и НДС включён; выбрана первая версия только с `multiplicity=1` | 2026-12-20, после фактического ответа |
| Прежний Security Check | Зафиксирован на портале `/` и `/llms.txt` в R0-T08; обход не выполнялся | [AT-R0-T08](../../checks/AT-R0-T08.md) |

Официальный REST endpoint, Bearer-доступ, фактический точный ответ и коммерческие условия подтверждают VERIFIED read-only объём для явной пары бренд/номер. Реальный `product/brands` вернул два точных кандидата LUK и INA; по решению пользователя применяется UI-022: диалог выбора до `offers`, без автоматического выбора первого бренда и без analog-связей.

## Endpoint, протокол и секреты

| Поле | Значение |
|---|---|
| Разрешённый HTTPS host | `public.api.autorus.ru:443`; подтверждён официальным `servers` и реальным TLS-вызовом |
| Connection check | `GET https://public.api.autorus.ru/papi/v1/profile/me`; фактический HTTP 200 |
| Поиск | `POST https://public.api.autorus.ru/papi/v1/product/offers`; read-only получение предложений; реальный LUK 620316600 вернул HTTP 200 |
| Brand resolution | `POST /papi/v1/product/brands`; реальный 620316600 вернул LUK/INA и `SELECTION_REQUIRED` |
| Прочие read-only операции | `GET /papi/v1/profile/clients`, `POST /papi/v1/product/delivery/intervals`, `GET /papi/v1/order/options`; не вызывались |
| Redirect exception | Нет; перенос Bearer на другой host запрещён |
| Протокол/API version | REST, OpenAPI 3.1.0, API v1 |
| Content type/charset | JSON; фактические profile/offers Content-Type `application/json`; запрос `offers` отправлен как `application/json; charset=utf-8` |
| Auth | `Authorization: Bearer <token>` в каждом API-запросе; один активный токен на учётную запись, действует до перевыпуска |
| Хранение | `AUTORUS_KEY`, тип `API_KEY`, DPAPI CurrentUser; открытый токен в паспорте, URL, JSON evidence и журнале отсутствует |
| Пакетность | `ProductOffersRequest.products` допускает массив либо объект пар бренд/артикул; предел числа входных товаров не опубликован, фактическая batch-проверка не выполнена |
| Pagination | Для `product/offers` не документирована; pagination заказов не подтверждает pagination поиска |
| Полнота ответа | Официальное описание ограничивает ответ первыми 100 наименованиями товаров; требуется признак неполноты при достижении предела |
| Максимальный ответ | Поставщиком не опубликован; применяются SUP-029 и SEC-006 |
| Rate limits | Индивидуальные ограничения в секунду/час/сутки отображаются в личном кабинете; числовые значения не получены. Документирован HTTP 429 |
| Временные 5xx | Документирован общий HTTP 500; временные 502/503/504 и правила их retry не подтверждены |
| Ручной HTTPS fallback | `https://b2b.autorus.ru/`, только явное открытие через allowlist |

## Capability matrix

| Capability | Значение | Документация и фактическая проверка |
|---|---|---|
| `SEARCH_EXACT` | true | 2026-12-20, паспорт 0.3, контур текущей учётной записи; один реальный `offers` LUK 620316600 вернул точную карточку и 16 полных предложений; [AT-72 evidence](../../checks/evidence/R2-T06-AUTORUS/offers-luk-620316600.json). Только явная пара бренд/номер; brand resolution для UI ожидается |
| `DIRECT_ANALOGS` | false | `ProductResource` не содержит направленной связи аналога; `product/brands` не вызывался и не считается доказательством связи |
| `SEARCH_ANALOG_NUMBER` | false | Отдельный поиск выбранного аналога не выполнялся |
| `RECHECK` | false | Повторный `product/offers` возможен по документации; идентичность и сравнение выбранного offer не проверены |
| `ORDER_CREATE` | false | `order/create` и флаг `test` документированы; относится к релизу 3, безопасный order-тест не выполнялся |
| `ORDER_STATUS` | false | `order/list`, `order/read`, `order/states` документированы; реальный mapping и отдельная проверка релиза 3 не выполнены |
| `ORDER_CANCEL` | false | Операция отмены в предоставленной OpenAPI отсутствует |
| `IDEMPOTENCY_KEY` | false | Серверный ключ, область, TTL и правила retry создания не документированы |
| `BATCH_SEARCH` | false | Входной массив/объект документирован; пределы и реальный пакетный вызов не проверены |
| `PAGINATION` | false | Продолжение выдачи `product/offers` не документировано; применим предел первой страницы/100 наименований и признак неполноты |

## Коммерческое mapping

| Поле PartsPrice | Внешнее поле/схема | Подтверждённая семантика и ограничение первой версии |
|---|---|---|
| Исходный запрос | `products[*].brand`, `products[*].partNumber` | Обе строки обязательны; реальный одиночный запрос LUK `620316600` успешен. Текущий number-only UI требует отдельного brand resolution |
| Бренд, номер, наименование | `ProductResource.brand`, `partNumber`, `title` | Фактический LUK `620316600`, raw/normalized совпадают с запросом; наименование сцепления сохранено в evidence |
| Налог | `ProductResource.tax` | Фактический токен `22`; пользователь подтвердил, что НДС включён в `price`. Иной способ начисления не поддерживается первой версией |
| Цена | `OfferResource.price`, JSON number | 16 фактических токенов, 7 706,93…13 096,36 RUB; лексический разбор в целые копейки без `double`; exponent и более двух дробных знаков отклонить |
| Валюта/basis/package | Подтверждение пользователя + `unit` | `currency=RUB`, `basis=PER_UNIT`, `package_item_qty=1`, `order_unit=ITEM`; принимать только `unit=шт.` |
| Наличие | `OfferResource.quantity`, JSON number | Все 16 значений неотрицательные целые 1…50 → `IN_STOCK` с точным N. Схема допускает float, поэтому дробные и exponent отклонять; 0 → `OUT_OF_STOCK` |
| Срок до склада отгрузки | `OfferResource.availableInHours`, integer | Фактические 0/72/96 часов → `HOURS`, min=max; не приравнивать к сроку доставки клиенту |
| Кратность | `OfferResource.multiplicity`, integer | Все 16 значений равны 1. По решению пользователя первая версия принимает только 1: `moq=1`, `step=1`; другие значения отклоняются с причиной |
| Склад | `OfferResource.warehouse`, string | 16 фактических наименований; восемь центрального склада и восемь других складов; raw сохраняется |
| Прайс-лист/warehouse ID | `OfferResource.priceListUuid`, string | 16 разных строк сохраняются как opaque `warehouse_id`. Stable offer ID и область уникальности не доказаны; `supplier_offer_id=NULL` |
| Единица/возврат | `OfferResource.unit`, string; `returnable`, boolean | Все 16 `шт.` и `returnable=true`; возврат не изменяет цену/остаток |
| Доставка клиенту | `POST /papi/v1/product/delivery/intervals` | Требует выбранные `brand`, `partNumber`, `quantity`, `priceListUuid` и `clientUuid`; реальный вызов и timezone не проверены |
| Клиент/плательщик | `GET /papi/v1/profile/clients` | Возвращает адрес, координаты, плательщиков и кредитные данные; значения не запрашивались и не сохранялись |
| Время предложения/TTL | В `OfferResource` отсутствуют | Фиксировать время получения PartsPrice; expires не выдумывать |
| Ошибки/пустой результат | 401/404/405/422/429/500, `message`/`errors` | Ошибка auth/прав/таймаута не является пустым успехом; 404 без записей отображать по документации, частичный line mapping не подтверждён |

Поля `OfferResource` не перечислены схемой как обязательные. PartsPrice проверяет все коммерческие обязательные поля по DATA-025/DATA-031 до UI; отсутствующее необязательное значение остаётся `NULL/UNKNOWN`. В фактическом ответе LUK все обязательные поля присутствуют, дополнительных полей Product/Offer нет.

## Прямые аналоги

`ProductResource` содержит только `brand`, `partNumber`, `title`, `tax`, `offers`. Направленная связь, тип замены, обратимость и происхождение аналога в схеме отсутствуют. Реальный `POST /papi/v1/product/brands` для 620316600 вернул LUK и INA с тем же normalized номером; оба используются только как кандидаты выбора бренда по UI-022. `NetworkAnalogLink` из них не создаётся. Все аналоговые capability остаются `false`.

## Recheck и заказ

- Recheck-кандидат: повторный `product/offers` с исходными brand/partNumber и сравнение `priceListUuid`, цены, остатка и условий. Фактическая идентичность выбранного предложения ещё не доказана.
- `order/create` требует `clientUuid`, `contractorUuid`, `paymentId`, `deliveryId`, `slippage`, `products`; для строки сохраняются `price`, `priceListUuid`, `brand`, `partNumber` из выбранного offer.
- Флаг `test` документирован, но не является выполненным безопасным тестом или разрешением на создание заказа.
- Pagination и статусы заказов не подтверждают соответствующие возможности поиска. Серверная идемпотентность и отмена в OpenAPI не описаны.
- Заказные операции относятся к релизу 3 и требуют собственной задачи, нормы, безопасного контура и отдельного разрешения.

## Результаты и следующие проверки

- Официальный REST/OpenAPI: PASS; JSON-схема получена, разобрана и связана с хостом `public.api.autorus.ru`.
- DPAPI/доступ: PASS; `AUTORUS_KEY` связан с «АвтоРусь», расшифровка в текущем пользовательском контексте и `GET /profile/me` успешны.
- Авторизованный read-only `profile/me`: HTTP 200, `application/json`, один вызов, без retry/redirect/cookies; личные значения профиля в evidence отсутствуют.
- Авторизованный read-only `product/offers` LUK 620316600: PASS, HTTP 200, `application/json`, один вызов, 4 684 байта, 355,55 мс. Одна точная карточка, 16 предложений/16 price lists; [redacted evidence](../../checks/evidence/R2-T06-AUTORUS/offers-luk-620316600.json).
- Коммерческий mapping: PASS для ограниченной первой версии — RUB/PER_UNIT, НДС включён, целые quantity, `unit=шт.`, только `multiplicity=1`; остальные значения отклоняются.
- Предварительный AT-72: PASS для auth и `SEARCH_EXACT` с явной парой бренд/номер. Повторный AT-72 после реализации адаптера обязателен.
- Offline self-test probe: PASS, redaction/duplicate keys/malformed/depth/exact match/money/exponent; `network_calls=0`.
- Brand resolution: PASS; `product/brands` вернул LUK/INA, пользователь выбрал диалог UI-022 до `offers`. Реализация диалога и отмены включена в адаптер; сценарный USER_UI ожидается.
- Production AT-72: PASS на общем PE `B420E870…62C7C4`; `profile/me → brands → LUK → offers`, 3 запроса, 16 строк, retry/redirect=0; [evidence](../../checks/evidence/R2-T06-AUTORUS/adapter-real-suppliers-v2.json).
- Регрессия поля номера: прежний USER_UI FAIL с `EM_LIMITTEXT=2` исправлен; recent/full-input AUTO PASS с лимитом 52 000 и полным `620316600;1`.
- Полный AUTO: PASS на общем PE, включая `ui-input`, семь UI-smoke и оба production AT-72. Evidence: `checks/evidence/R2-T06/final-auto-v2/`.
- Следующий этап: один общий USER_UI для connection check, включения, выбора LUK и отмены диалога; чек-лист и fixture выданы в `checks/AT-R2-T06-AUTORUS.md`.
- Внешний probe не изменяет состояние, `passport_version` или `last_success_utc` рабочей БД.

## История

| Версия/дата | Изменение | Повторные AT |
|---|---|---|
| 0.1-obstacle / 2026-12-13 | Зафиксированы Security Check, публичное требование MCP/Bearer и отсутствие доступа; все capability false | AT-72 не применимо на тот момент |
| 0.2-access-verified / 2026-12-20 | Пользователь предоставил официальный REST/OpenAPI и DPAPI-ключ; host, Bearer auth и `profile/me` подтверждены | Доступ PASS; поисковый AT-72 NOT_RUN |
| 0.3-read-only-verified / 2026-12-20 | Реальные `brands`/`offers`, RUB/PER_UNIT, НДС включён и только multiplicity=1; `SEARCH_EXACT=true`, остальные capability false. Специализированный адаптер и UI-022 IMPLEMENTED, полный AUTO и повторный production AT-72 PASS | AUTO/AT-72 PASS; USER_UI NOT_RUN |
