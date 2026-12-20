# Протокол R2-T06 / Rossko — Специализированный адаптер поставщика

**Состояние задачи:** IMPLEMENTED — production-адаптер, общий AUTO_PASS и повторный AT-72 PASS на PE `B420E870…62C7C4`; USER_UI NOT_RUN  
**Матрица зафиксирована:** 2026-12-20, до реализации адаптера  
**Поставщик:** Rossko  
**Тестовый запрос пользователя:** SUFIX `FB3119`; филиал «Москва»; доставка  
**Доступ:** пользователь подтвердил сохранение KEY1/KEY2 в DPAPI-профилях `ROSSKO_KEY1` и `ROSSKO_KEY2`; значения в протоколе отсутствуют  
**Разрешение пользователя:** авторизованные read-only `GetCheckoutDetails` и `GetSearch` к `api.rossko.ru`

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| Предварительный read-only доступ | AUTO | Два DPAPI-секрета читаются только в текущем пользовательском контексте; HTTPS certificate/hostname validation, host `api.rossko.ru`, отсутствие automatic redirect/cookies/retry и общий monotonic deadline |
| `GetCheckoutDetails` | AUTO | Фактические `success`, HTTP/Content-Type/namespace, выбор delivery/address только по Москве и доставке; street/house/office/company/keys не сохраняются |
| `GetSearch` SUFIX FB3119 | AUTO | Один ограниченный запрос с фактическими delivery/address; redacted mapping `success`, `Part`, `guid`, `stock`, price/count/delivery/multiplicity и непосредственные `crosses` |
| AT-72 до адаптера | AUTO | Сверить реальный ответ с официальной API 2.1/WSDL и паспортом; включить только доказанные capability либо зафиксировать конкретную блокировку |
| Специализированный адаптер | AUTO | IMPLEMENTED: production SOAP checkout/search, DPAPI KEY1/KEY2, delivery/address settings и исходные Part + непосредственные crosses; offline fixtures PASS |
| AT-17…AT-26 после адаптера | AUTO | AUTO_PASS: общий regression runner, XML namespace/DTD/mapping, deadline/cancel/retry, loopback и UI-input regression |
| AT-72 после адаптера | AUTO | PASS: общий PE, checkout + number-only `FB3119`, 2 запроса, 160 строк/56 связей, retry/redirect=0; [adapter-real](evidence/R2-T06-ROSSKO/adapter-real-v2.json) |
| USER_UI | USER_UI | Один общий прогон после полной реализации и AUTO на зафиксированном PE; сейчас NOT_RUN |
| Order create / release 3 | NOT_APPLICABLE | R2-T06 ограничен поиском и прямыми аналогами; тестовый режим учётной записи не является командой на заказ |
| Полные NFR | FINAL_BENCHMARK | На финальном release по решению пользователя |

## Предварительная read-only проверка

**Статус:** PASS. Отдельный `scripts/verify-rossko.py` использовал DPAPI CurrentUser и стандартную TLS certificate/hostname validation, один вызов каждой операции, общий monotonic deadline 15 секунд, без retry, redirect или cookies. Источник в приложении не включался, состояние и `last_success_utc` не изменялись. Probe не является реализованным адаптером.

## Итоги проверки

- `GetCheckoutDetails`: HTTP 200, `text/xml; charset=utf-8`, `success=true`, namespace `https://api.rossko.ru/`, один сетевой вызов. Доступны курьерская доставка `000000002` и единственный адрес `254889`; поле города пустое, поэтому сохранённый JSON имеет исходный статус `SELECTION_REQUIRED`. Для read-only поиска использованы единственные фактические идентификаторы; город не присваивался.
- `GetSearch` SUFIX FB3119: HTTP 200, `text/xml; charset=utf-8`, `success=true`, namespace `https://api.rossko.ru/`, один сетевой вызов. Исходная карточка SUFIX FB-3119, `guid=NSII0026235889`, семь складов; 56 непосредственных `crosses/Part`, все 56 содержат `stocks`. Вложенные связи не расширялись.
- Предварительный AT-72: **PASS** для авторизованного доступа, `SEARCH_EXACT` и `DIRECT_ANALOGS`. `SEARCH_ANALOG_NUMBER=false`, поскольку отдельный запрос аналога не выполнялся. BATCH_SEARCH/PAGINATION/RECHECK/order capabilities остаются false по своим основаниям.
- Паспорт обновлён до **0.3-read-only-verified**. R2-T06 переведён в IN_PROGRESS. Реализация и повторный AT-72 через PartsPrice остаются обязательными.
- Evidence: [checkout](evidence/R2-T06-ROSSKO/checkout.json), SHA-256 `CFED9F072274E8137E6BCE92EF032DF3EE7640E28349A065D746E44C5C1646FE`; [search](evidence/R2-T06-ROSSKO/search.json), SHA-256 `F6EB1FD8BD7E17F1CD775733E3D405779B2926C11B00DBC2EDA600C3FD3F084A`.
- Offline self-test probe: PASS, DTD/namespace/direct-cross mapping и выбор доставки; `network_calls=0`. Открытые ключи, street/house/office/company и полный SOAP-ответ в evidence отсутствуют.

## Production-реализация и повторный AT-72

- Общий PE `artifacts/r2-t06-suppliers-v2/PartsPrice.exe`, размер 2 499 072 байта, SHA-256 `B420E8706EF56D517661EC683014E05C04B3647D3FA2D96E95BB37D29562C7C4`; AT-67 и две совпавшие release-сборки подтверждены.
- Production `GetCheckoutDetails`: HTTP 200, один запрос; сохранены `delivery_id=000000002`, `address_id=254889`, курьерская доставка. Production `GetSearch` с number-only `FB3119`: HTTP 200, один запрос. Retry/redirect=0.
- Получены 7 исходных складских предложений SUFIX FB-3119, 153 полных предложения прямых аналогов и 56 направленных связей; всего 160 строк. Вложенные crosses и вторая фаза не вызывались.
- RUB/PER_UNIT и целые остатки подтверждены mapping; `multiplicity=1`. Сроки сохранены raw с `DeliveryUnit::Unknown`, без выдумывания календарных/рабочих дней.
- [Production evidence](evidence/R2-T06-ROSSKO/adapter-real-v2.json), SHA-256 `F53B144A3EF5EBFAD040E277EA5FAEF8A5CC98C1A1E00052F72F3F88EF7BDC3E`; секреты, персональный профиль и полный SOAP не сохраняются.
- Offline `rossko_selftest`: checkout, namespace/success/DTD, exact mapping, direct links, duplicate groups, nested block, 4 invalid cases и 80 Part limit PASS; `network_calls=0`.
- Общий AUTO_PASS с AT-72 АвтоРуси и Rossko: PE/selftest/deadline/ui-input/network/commercial/7 UI-smoke/quality/docs; sampled private bytes selftest 22 487 040, loopback 21 684 224. [Сводный отчёт](evidence/R2-T06/final-auto-v2/r2-acceptance-report.json). USER_UI NOT_RUN; изолированная fixture подготовлена.

## Единый USER_UI-протокол

**Итог USER_UI:** NOT_RUN. Все шаги выполняет пользователь одним прогоном на общем PE `B420E870…62C7C4` после AUTO_PASS.

**Fixture:** `PartsPrice-docs/checks/evidence/R2-T06-ROSSKO/user-ui/fixture/partsprice.db`  
**SHA-256:** `D0C27827021A99F1A70F10E403EBA7316F11DEF52D4FFF96192EE75FB65C9A5B`  
**Начальное состояние:** Rossko «Отключён»; schema 5, quick_check=ok, FK=0, drafts=0, capabilities=0; только DPAPI-шифротексты KEY1/KEY2. Метаданные: [fixture.json](evidence/R2-T06-ROSSKO/user-ui/fixture.json).

```powershell
& "C:\PartsPrice\artifacts\r2-t06-suppliers-v2\PartsPrice.exe" --r1-ui-smoke "C:\PartsPrice\PartsPrice-docs\checks\evidence\R2-T06-ROSSKO\user-ui\fixture"
```

| ID | Действие и ожидаемый результат | Результат |
|---|---|---|
| UI-R2-T06-ROSSKO-01 | Открыть настройки Rossko. Видны `ROSSKO_KEY1`/`ROSSKO_KEY2`, паспорт 0.3 и состояние «Отключён»; открытые секреты отсутствуют. Сохранить настройки без повторного ввода ключей | NOT_RUN |
| UI-R2-T06-ROSSKO-02 | Нажать «Проверить соединение». Ожидание: checkout успешен, один запрос, delivery `000000002` и address `254889` сохранены; источник остаётся «Отключён» до отдельного включения | NOT_RUN |
| UI-R2-T06-ROSSKO-03 | Разрешить `SEARCH_EXACT` и `DIRECT_ANALOGS`, затем включить источник. Ожидание: «Готово»; `SEARCH_ANALOG_NUMBER` и order capability false | NOT_RUN |
| UI-R2-T06-ROSSKO-04 | Ввести `FB3119`, тип «Авто», запустить поиск. Ожидание: исходная SUFIX FB-3119 и прямые аналоги; при текущем ответе 7 исходных + 153 аналоговых предложения, всего 160 | NOT_RUN |
| UI-R2-T06-ROSSKO-05 | Проверить RUB/остатки/склады и метку прямого аналога. Вложенные crosses и вторая фаза не появляются; числовой срок не выдаётся за подтверждённые календарные/рабочие дни | NOT_RUN |
| UI-R2-T06-ROSSKO-06 | Проверить клавиатурный ввод полного номера, фокус, статусы и отсутствие обрезания на используемом DPI; зафиксировать Windows/DPI | NOT_RUN |

Ожидаемые реальные вызовы: checkout 1, исходный search 1, вторая фаза 0, order 0. Пользователь возвращает PASS/FAIL по каждому ID, Windows/DPI и подтверждение SHA-256 PE. До результата задача IMPLEMENTED, TESTED/ACCEPTED не присваиваются.

## Дальнейшая реализация и приёмка

Production-адаптер IMPLEMENTED; повторный AT-72 и общий AUTO PASS. Выдан один USER_UI-чек-лист из начального состояния «Отключён». FINAL_BENCHMARK и order create относятся к отдельным этапам.
