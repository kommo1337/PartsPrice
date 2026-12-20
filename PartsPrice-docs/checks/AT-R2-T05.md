# Протокол R2-T05 — Сетевые прямые аналоги

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-20, до изменения реализации  
**Зависимости:** R1-T04 реализована; R2-T01 и R2-T04 реализованы и имеют AUTO_PASS. Их USER_UI остаются самостоятельными и этой задачей не закрываются. Общий контракт `supplier-capabilities` подтверждает модель fallback, но внешние возможности остаются UNVERIFIED.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| AT-04, NUM-015/017…025, SUP-008 | AUTO | Направленные связи из ответа исходного номера со всеми raw/normalized/type/brand, relation ID/type, source/provenance/reversibility; полный `DIRECT_ANALOG` без повторного запроса; A→B и B→C не дают C; обратная связь только при отдельном явном подтверждении; конфликты не перезаписываются |
| AT-05, NUM-026, SUP-029, UI-019 | AUTO + USER_UI | Не более 32 новых fan-out на исходную строку и 200 на пакет; повторы не расходуют лимит; полученные/точные строки сохраняются; явное «Достигнут лимит аналогов; уточните запрос» и неполнота в View/UI |
| AT-08, NUM-006/007/027, SUP-013 | AUTO | Ключ `source_id + exact raw + selected number type + search mode + credentials profile`; одинаковый raw связывается с независимыми группами; разные raw с равным normalized, режимы и профили не объединяются; batch и одиночная очередь с одним активным запросом на источник |
| NUM-024, SUP-007/008/013/014 | AUTO | Исходная фаза только при SEARCH_EXACT; DIRECT_ANALOGS и SEARCH_ANALOG_NUMBER независимы; без второй capability только полные предложения аналогов; batch/first-page incomplete и существующие transport/parser регрессии |
| AT-18/19, NUM-027 | AUTO + USER_UI | Вторая фаза использует исходный monotonic deadline/source attempt; отмена прекращает постановку; поздние offers/links прежнего search/attempt не попадают в View/UI/БД; очередь и полученные строки видны |
| AT-67/73 | AUTO + USER_UI | PE ≤3 МиБ, imports/resources/notices, воспроизводимость; отсутствие polling и работы после закрытия |
| Полные NFR/AT-64…66 | FINAL_BENCHMARK | Только финальный release и назначенный стенд в конце разработки; функциональные 33/201+ связей и пакетная дедупликация не объявляются NFR-серией |
| AT-72, реальные адаптеры | NOT_APPLICABLE | Rossko/«АвтоРусь»/Armtek не имеют VERIFIED passport и подтверждённого доступа; специализированные адаптеры — R2-T06; mock не засчитывается как реальная интеграция |
| NUM-028, выбор при заказе | NOT_APPLICABLE | Норма относится к релизу 3 и R3-T01; R2-T05 не создаёт заказ и не меняет выбранный номер |
| Пользовательская приёмка | USER_UI | Один общий прогон после полной реализации, AUTO и фиксации PE; до результата NOT_RUN, статус не выше IMPLEMENTED |

## Итоги AUTO

**AUTO: PASS.** `src/coordinator.rs` выполняет исходную фазу и запускает вторую только после сбора прямых связей источника. Полный аналог показан без повторного запроса; ответ второй фазы принимается только для запрошенного номера и не создаёт следующий уровень. Обратная связь не синтезируется, явная reversibility сохраняется без создания обратной записи. `src/analogs.rs` сохраняет ONLINE_API provenance и противоречивые типы отдельными записями схемы 5.

Фактические mock-вызовы подтвердили 32 fan-out на строку и 200 на пакет, сохранение полученных строк и явное сообщение лимита. Повторяющиеся связи не создают лишних запросов. Ключ включает source ID, exact raw, выбранный тип, режим и credentials profile; разные raw с равным normalized и одинаковый raw в AUTO/OEM различаются. Общий ответ связывается с независимыми группами; batch и одиночный режим, SEARCH_EXACT/DIRECT_ANALOGS/SEARCH_ANALOG_NUMBER, общий deadline и отмена второй фазы проверены. `src/response.rs` разбирает связи в JSON/XML, `request_mode`/`request_type` устраняют неоднозначность batch.

**PE:** `artifacts/r2-t05/PartsPrice.exe`, **2 353 664 байта** при пределе 3 145 728; SHA-256 `D5B56FD05E1020C540168FA7B31219C9509C77B867241A38762CFA61AD6E7921`. Две release-сборки совпали, AT-67/imports/resources/notices — PASS. Полный runner выполнил R2/R1 regressions, loopback HTTPS, пять create-close smoke, Clippy/fmt и docs. Схема 5/26 таблиц и v1/v2/v3/v4→v5 — PASS, `sklad.db` не изменён, внешние вызовы поставщиков равны нулю. Sampled private bytes: selftest **22 495 232**, loopback **55 287 808**; полный NFR benchmark не выполнялся.

Доказательства: [сводный AUTO](evidence/R2-T05/r2-acceptance-report.json), [selftest](evidence/R2-T05/r2-selftest.stdout.txt), [network](evidence/R2-T05/network-report.json), [commercial](evidence/R2-T05/commercial/r1-commercial-report.json), [UI-smoke](evidence/R2-T05/ui-smoke/ui-smoke-report.json), [PE](evidence/R2-T05/pe-report.json), [команды](evidence/R2-T05/commands.txt). AT-04/05/08/18/19 — AUTO_PASS в назначенном mock-объёме; AT-72 для каждого поставщика — NOT_APPLICABLE. USER_UI остаётся NOT_RUN, поэтому задача — IMPLEMENTED.

## Единый USER_UI-протокол

**Покрытые пункты:** направленные прямые связи и provenance, запрет транзитивного расширения, лимит/неполнота и очередь второй фазы, отмена и сохранение полученных строк.  
**PE / SHA-256:** `C:\PartsPrice\artifacts\r2-t05\PartsPrice.exe`; `D5B56FD05E1020C540168FA7B31219C9509C77B867241A38762CFA61AD6E7921`.  
**Fixture:** `user-ui\R2-T05\partsprice.db`; SHA-256 `1826B4FB392425DA2A0063F7E423E0507A477E3B7C1219D8992DBAD0781A5E1B`; quick_check=ok, foreign_key_check=[], схема 5; [независимая проверка](evidence/R2-T05/user-ui/R2-T05/sqlite-inspection.json).  
**Склад для read-only выбора:** `C:\PartsPrice\PartsPrice-docs\sklad.db`; SHA-256 `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5`.  
**Windows / DPI / условия:** NOT_RUN.

```powershell
& "C:\PartsPrice\artifacts\r2-t05\PartsPrice.exe" --r2-t05-ui "C:\PartsPrice\PartsPrice-docs\checks\evidence\R2-T05\user-ui\R2-T05"
```

В режиме поиска выбрать аналоги. `TEST_ONLY_R2_T05_NOT_A_SUPPLIER` является локальным mock без внешних вызовов и не подтверждает реального поставщика.

- **UI-R2-T05-01 — NOT_RUN.** Выбрать read-only `sklad.db`, ввести `A-1` и запустить поиск, затем открыть список прямых связей. Ожидание: точная строка и `UI-FULL-1` обозначены корректно; полный аналог имеет `DIRECT_ANALOG` и provenance `ONLINE_API` с направлением, типом и основанием; отображаются 32 результата второй фазы и сообщение лимита; `UI-TRANSITIVE` и автоматическая обратная связь отсутствуют.
- **UI-R2-T05-02 — NOT_RUN.** Выполнить новый поиск семи независимых строк `BATCH-1`…`BATCH-7`. Ожидание: группы не сливаются, во время работы видны очередь и fan-out, итоговый fan-out равен 200/200; полученные точные/полные строки сохранены, отображаются «Достигнут лимит аналогов; уточните запрос» и неполнота.
- **UI-R2-T05-03 — NOT_RUN.** Снова запустить `A-1` и во время второй фазы нажать Esc, затем закрыть окно. Ожидание: новые задания прекращаются, полученные строки остаются, поздние связи/строки не появляются, процесс и фоновая работа завершаются.

**Скриншоты/замечания пользователя:** NOT_RUN.  
**Итог USER_UI:** NOT_RUN.  
**Итог пользовательской приёмки ACCEPTED:** NOT_RUN.  
**PE изменился после прогона:** NO на момент матрицы; прогон не выполнялся.
