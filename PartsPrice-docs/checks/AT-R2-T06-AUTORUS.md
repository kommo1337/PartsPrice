# Протокол R2-T06 / «АвтоРусь» — Специализированный адаптер поставщика

**Состояние:** IMPLEMENTED — общий AUTO_PASS и production AT-72 PASS на общем PE `B420E870…62C7C4`; новый USER_UI NOT_RUN  
**Матрица зафиксирована:** 2026-12-20, до реализации адаптера  
**Поставщик:** «АвтоРусь»  
**Документация пользователя:** https://public.api.autorus.ru/papi/v1/openapi  
**Доступ:** связанный профиль `AUTORUS_KEY`, тип `API_KEY`, DPAPI CurrentUser; значение в протоколе отсутствует  
**Разрешённые пользователем реальные вызовы probe:** один read-only `GET /papi/v1/profile/me`; один `POST /papi/v1/product/offers` LUK `620316600`; один `POST /papi/v1/product/brands` для `620316600`  
**Production AT-72:** пользователь отдельно разрешил `profile/me → brands → offers` только для выбранного LUK на итоговом PE и одноразовой копии БД

## Матрица приёмки

| Проверка | Класс | Состояние и доказательство |
|---|---|---|
| Официальный OpenAPI | AUTO | PASS: OpenAPI 3.1.0, API v1, server `https://public.api.autorus.ru`; сохранённый JSON разобран, SHA-256 зафиксирован |
| DPAPI и внешний connection probe | AUTO | PASS: ключ прочитан из связанного профиля; `profile/me` вернул HTTP 200/`application/json`; certificate/hostname validation, retry/redirect=0 |
| Redaction профиля | AUTO | PASS: сохранены только HTTP/схема/имена известных полей; личные значения и токен не сохраняются |
| `POST /papi/v1/product/offers` LUK 620316600 | AUTO | PASS: HTTP 200, одна точная карточка, 16 предложений, один вызов, redacted mapping |
| Коммерческий mapping | AUTO | PASS для выбранного ограниченного контура: RUB/PER_UNIT и НДС включён подтверждены пользователем; все токены цен валидны, остатки целые, `multiplicity=1`, `unit=шт.` |
| Предварительный AT-72 | AUTO | PASS для auth и `SEARCH_EXACT` с явной парой бренд/номер; остальные capability false |
| Определение бренда | AUTO + USER_UI | AUTO PASS: `brands` LUK/INA, фильтрация/dedup, unique/multiple/cancel selftest и UI-022; сценарный выбор пользователем NOT_RUN |
| Специализированный адаптер | AUTO | IMPLEMENTED: `autorus.rs`, brands/selection/offers, DPAPI, deadline/cancel и restricted commercial mapping; полный selftest PASS |
| Штатная connection check PartsPrice | AUTO + USER_UI | AUTO PASS в production AT-72: `profile/me`, schema validation и DPAPI; запись состояния/`last_success_utc` в сценарии USER_UI NOT_RUN |
| AT-17…AT-26 после адаптера | AUTO | AUTO_PASS: полный regression runner, parser/selection fixtures, loopback TLS/deadline/cancel/retry и «Autorus 503 not retried» |
| AT-72 после адаптера | AUTO | PASS: итоговый PE, 3 запроса, LUK/16 строк, retry/redirect=0; [adapter-real](evidence/R2-T06-AUTORUS/adapter-real.json) |
| USER_UI | USER_UI | NOT_RUN; один общий чек-лист и fixture выданы ниже после AUTO_PASS |
| Order create/status | NOT_APPLICABLE | Относится к релизу 3; вызовы не выполнялись |
| Полные NFR | FINAL_BENCHMARK | NOT_RUN; на финальном release по решению пользователя |

## Итоги реальных проверок

- Публичный OpenAPI JSON: 85 860 байт, SHA-256 `9EEE0FE9DB5305DC50A4976D7D9D5E8E9C457BBAA935043BCAC6844D9B658AAA`; [копия](evidence/R2-T06-AUTORUS/openapi.json).
- `profile/me`: HTTP 200, `application/json`, `network_calls=1`, `retries=0`, `redirects=0`, 396,216 мс. Сохранены только технические поля; [redacted evidence](evidence/R2-T06-AUTORUS/profile.json), SHA-256 `956771641EA0E17608ABD794253B605C7BB6A96EBD435A081A1A39B6E08BF976`.
- `product/offers`: HTTP 200, `application/json`, один запрос, 4 684 байта, 355,55 мс. `data` — массив с одной карточкой LUK `620316600`; brand/raw/normalized номер совпадают с запросом. [Redacted mapping](evidence/R2-T06-AUTORUS/offers-luk-620316600.json), SHA-256 `39912DC9E71C16329470E49A282A8505D38C10557D9E2F389E07AC4E78A9F623`.
- `product/brands` 620316600: HTTP 200, один запрос, 408 байт, 318,148 мс. Два точных кандидата LUK и INA, `SELECTION_REQUIRED`; [redacted evidence](evidence/R2-T06-AUTORUS/brands-620316600.json), SHA-256 `1E6BB7E6148A60FFC34012C4A7A34B541C0EF08C99E85488BEE01022E75B68F7`.
- Пользователь выбрал UI-022: при нескольких кандидатах диалог до `offers`; отмена диалога отменяет источник без запроса предложений.
- В карточке 16 предложений и 16 разных `priceListUuid`; восемь центрального склада и восемь складов с `availableInHours=0`. Все сроки — 0/72/96 часов; это доступность на складе отгрузки.
- Цены 7 706,93…13 096,36 RUB; все лексические токены преобразованы в копейки без `double`. `tax=22`; пользователь подтвердил, что НДС включён в `price`.
- Остатки целые 1…50, `unit=шт.`, все `multiplicity=1`, `returnable=true`. Первая версия принимает только `multiplicity=1`; другие значения отклоняются до отдельной проверки.
- Обязательные поля присутствуют, дополнительных полей Product/Offer в фактическом ответе нет. Признак неполноты не требуется для этого ответа: предел 100 карточек не достигнут.
- Production AT-72 на общем PE `B420E8706EF56D517661EC683014E05C04B3647D3FA2D96E95BB37D29562C7C4`: `profile/me` 200/1 запрос, `brands` 200/1 запрос, выбор LUK, `offers` 200/1 запрос; 16 строк, retry/redirect=0. [Evidence](evidence/R2-T06-AUTORUS/adapter-real-suppliers-v2.json), SHA-256 `39B225A537C7E2089D6A7C774F1D1525D70BE7325CF103C34A4F0E4CA5D9D030`.
- `python scripts/verify-autorus.py --self-test`: PASS, включая redaction, duplicate keys, malformed profile, depth, exact/normalized match, money и exponent; `network_calls=0`.
- Паспорт: [0.3-read-only-verified](../docs/suppliers/AUTORUS.md). `SEARCH_EXACT=true` только для явной пары бренд/номер; остальные capability false. Probe не изменяет рабочую БД.

## Условия реализации

- Реализованный number-only контур UI-022: `product/brands` → автоматический единственный кандидат либо клавиатурный диалог при нескольких → `offers` только для выбранной пары. Реальный номер 620316600 возвращает LUK/INA; до ответа пользователя `offers` не вызывается, отмена завершает источник.
- Одиночный `offers` использует `products` с одним элементом. `BATCH_SEARCH=false` до проверки пределов; один активный запрос на источник и общий monotonic deadline сохраняются.
- `priceListUuid` сохраняется как `warehouse_id`/opaque string; stable `supplier_offer_id` не предполагается. Дедупликация использует DATA-032 без stable offer ID.
- `quantity` принимается только как неотрицательное целое в пределах модели; дробное/экспоненциальное значение отклоняется. `availableInHours` → `HOURS`, min=max; срок доставки клиенту не выдумывается.
- `currency=RUB`, `basis=PER_UNIT`, `package_item_qty=1`, `moq=1`, `step=1` только для `unit=шт.` и `multiplicity=1`.
- Ответ ограничен первыми 100 наименованиями; при достижении предела `Completion.incomplete=true`. Поисковая pagination отсутствует.
- Документирован 429; retry ограничен общей нормой и `Retry-After`. Автоматический retry 500/502/503/504 для этого паспорта запрещён; временные сетевые ошибки остаются в общем read-only контуре.
- Другие карточки не считаются аналогами. `DIRECT_ANALOGS`, `SEARCH_ANALOG_NUMBER`, recheck и order capability остаются false.

## Итоговый AUTO

**AUTO_PASS** на неизменном общем PE `artifacts/r2-t06-suppliers-v2/PartsPrice.exe`:

- размер **2 499 072 байта**, предел 3 145 728; SHA-256 `B420E8706EF56D517661EC683014E05C04B3647D3FA2D96E95BB37D29562C7C4`;
- две release-сборки совпали; AT-67, imports/static CRT/resources и runtime smoke PASS;
- selftest coordinator/deadline/parser/sources/Autorus/direct analogs PASS, `external_supplier_calls=0`;
- отдельная фаза `ui-input` PASS: после recent со строкой длиной 1 лимит остаётся 52 000, полный `620316600;1` записан/прочитан, exit=0;
- полный loopback TLS/redirect/deadline/cancel/retry PASS, включая `Autorus 503 not retried`: один запрос, retry=0;
- R1 commercial/OPS/migrations и схема 5/26 таблиц PASS; семь create-close UI-smoke PASS, exit=0/quick_check/FK/drafts=0;
- `cargo fmt --check`, Clippy `-D warnings` и docs PASS: 324 requirements, 75 AT, 42 задачи, 350/350 пунктов;
- sampled private bytes: selftest **22 487 040**, loopback **21 684 224** при пределе 96 МиБ; полный NFR benchmark не выполнялся;
- production AT-72 на этом же PE PASS: `profile/me → brands → LUK selection → offers`, 3 запроса, 16 строк, retry/redirect=0;
- сводный отчёт: [r2-acceptance-report.json](evidence/R2-T06/final-auto-v2/r2-acceptance-report.json); [runner-status.json](evidence/R2-T06/final-auto-v2/runner-status.json); [ui-input-report.json](evidence/R2-T06/final-auto-v2/ui-input-report.json).

## Регрессия поля номера после первого USER_UI

- Пользователь сообщил FAIL UI-04: доступны только две цифры. На прежнем PE `61D0A167…B0EFD4` воспроизведено через recent со строкой длиной 1: `set_editor_text` устанавливал лимит `текущая длина + 1 = 2`. [Before evidence](evidence/R2-T06-AUTORUS/input-limit-regression-before.json), SHA-256 `5286DC830E932793FFE1C8D5C6A39F54FD97467804C8469E874DD2A72C02DA51`.
- Исправление в `src/ui.rs`: программная установка текста сохраняет лимит не менее 52 000; длинный read-only текст по-прежнему получает больший предел при необходимости.
- Новый PE `artifacts/r2-t06-autorus-ui2/PartsPrice.exe`, SHA-256 `0B05AC16A28CFDD3C42DC95F3DB3954F5FE1B3024076AD978CD77A11B0B846C3`. Тот же recent-сценарий: `EM_GETLIMITTEXT=52000`, полный `620316600;1` записан/прочитан, exit=0. [After evidence](evidence/R2-T06-AUTORUS/input-limit-regression-after.json), SHA-256 `F4F9358D065EE9ED6DE45859A6BC8D6AE5B995AF0B51AAC077A0606A5C4E9055`.
- Regression добавлен в обязательный AUTO-runner как фаза `ui-input`. Повторный production AT-72 на новом PE PASS: 3 запроса, LUK/16 строк, retry/redirect=0; [adapter-real-ui2](evidence/R2-T06-AUTORUS/adapter-real-ui2.json), SHA-256 `18F3B71E87F9D14211D50F315600B8F524381752A534638B434CAD814345FC16`.

## Единый USER_UI-протокол

**Итог нового USER_UI:** NOT_RUN. Прежний FAIL UI-04 зафиксирован выше и не засчитывается. Все шаги выполняет пользователь одним новым прогоном на общем PE `B420E870…62C7C4`.

**Fixture:** `PartsPrice-docs/checks/evidence/R2-T06-AUTORUS/user-ui-suppliers/fixture/partsprice.db`  
**SHA-256:** `9BEEFE955D20BA9EB7E7D127EE6F2DD8AF8FFC23A27847942D924EA4254F68DB`  
**Состояние:** schema 5, quick_check=ok, FK=0, drafts=0, capabilities=0; только DPAPI-шифротекст `AUTORUS_KEY`, рабочий черновик и персональные данные не копировались. Метаданные: [fixture.json](evidence/R2-T06-AUTORUS/user-ui-suppliers/fixture.json).

Запуск из PowerShell:

```powershell
& "C:\PartsPrice\artifacts\r2-t06-suppliers-v2\PartsPrice.exe" --r1-ui-smoke "C:\PartsPrice\PartsPrice-docs\checks\evidence\R2-T06-AUTORUS\user-ui-suppliers\fixture"
```

| ID | Действие и ожидаемый результат | Результат |
|---|---|---|
| UI-R2-T06-AUTORUS-01 | Открыть «Настройки → Источники поставщиков», выбрать «АвтоРусь». Видны паспорт `0.3-read-only-verified`, профиль `AUTORUS_KEY`, timeout; открытый секрет отсутствует | NOT_RUN |
| UI-R2-T06-AUTORUS-02 | Нажать «Проверить соединение». Ожидание: `SOURCE_CONNECTION_VERIFIED`, HTTP/read-only проверка успешна, сетевых вызовов 1, появляется последнее успешное время | NOT_RUN |
| UI-R2-T06-AUTORUS-03 | В capability разрешить только `SEARCH_EXACT`, затем включить источник. Ожидание: состояние «Готово»; остальные capability false | NOT_RUN |
| UI-R2-T06-AUTORUS-04 | Ввести `620316600;1`: поле должно принять все 11 символов, без остановки на двух цифрах. Тип «Авто», запустить поиск. До предложений появляется диалог LUK/INA; клавишами Tab/стрелками выбрать LUK и подтвердить Enter | NOT_RUN |
| UI-R2-T06-AUTORUS-05 | Проверить строки: только LUK `620316600`, INA отсутствует; при текущем ответе 16 предложений, видны RUB, остатки, склады и сроки 0/72/96 ч. Тип — совпадение номера, без утверждения OEM и без analog-связи | NOT_RUN |
| UI-R2-T06-AUTORUS-06 | Повторить поиск того же номера; в диалоге нажать Esc/«Отмена». Ожидание: `offers` для второй попытки не выполняется, источник «Отменено», локальные результаты сохраняются, поздних строк/диалогов нет | NOT_RUN |
| UI-R2-T06-AUTORUS-07 | Проверить клавиатурный фокус, читаемость статусов и отсутствие обрезания диалога на используемом DPI. Зафиксировать Windows/DPI; при ошибке приложить screenshot | NOT_RUN |

Ожидаемые реальные вызовы прогона: `profile/me` 1, `brands` 2, выбранный LUK `offers` 1; INA `offers` 0, order calls 0. Пользователь возвращает PASS/FAIL по каждому ID, Windows/DPI, замечания и подтверждение SHA-256 PE. До результата задача остаётся `IMPLEMENTED`, `TESTED` и `ACCEPTED` не присваиваются.

## Дальнейшие действия

Получить от пользователя результат единого чек-листа. При PASS обновить USER_UI/TESTED; при FAIL вернуть задачу в IN_PROGRESS, исправить и заново сформировать кандидат. Полные NFR и ACCEPTED остаются отдельными этапами.
