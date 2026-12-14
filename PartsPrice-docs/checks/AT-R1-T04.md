# Протокол R1-T04 — локальные прямые аналоги

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-14, до изменения реализации  
**Нормативный объём:** NUM-013…NUM-025, PRD-014; локальная часть AT-03/AT-04 и применимая дедупликация AT-05/AT-08.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| AT-03 | AUTO | Регрессия AUTO/type+normalized; складские `LOCAL_STOCK` прямые совпадения; отсутствие связи из одной строки номера |
| AT-04, локальная фаза | AUTO | A→B и B→C не дают A→C; отдельная обратная связь; raw/normalized/type/brand, направление, observed UTC, `OPERATOR`, основание; конфликтующие типы/бренды сохраняются |
| AT-04, mock API и ответ на аналог | NOT_APPLICABLE | Сетевая фаза относится к релизу 2 и явно исключена планом R1-T04; полный сетевой AT-04 этим протоколом не закрывается |
| AT-05/AT-08 | NOT_APPLICABLE | Сетевые fan-out и request dedup относятся к релизу 2; локальная независимость групп проверяется в AT-03/AT-04 |
| Форма и отображение связей | USER_UI | Один чек-лист: создать A→B и B→C, увидеть `OPERATOR`/«Указано оператором», основание/время/конфликт, отсутствие C и автоматической B→A |
| Складские совпадения | AUTO | Равные type+normalized разных позиций действуют как прямое совпадение в обе стороны без self-link и цепочек; коммерческие поля не меняются |
| Миграция и SQLite | AUTO | Сохранение существующих данных, constraints, quick_check/FK; связь не становится предложением |
| AT-67, fmt, Clippy, затронутые регрессии | AUTO | Один итоговый контур на общем зафиксированном PE R1-T04…R1-T07 |
| AT-65/AT-66 и полные серии | FINAL_BENCHMARK | Только в конце разработки на финальном release и требуемом физическом стенде |
| UI-012, collapsible-заголовки | NOT_APPLICABLE | Назначены R1-T11; в этой задаче проверяются связи и происхождение, не новый вид группировки |

## Итоги AUTO

**AUTO: PASS.** Реализация: `src/analogs.rs`, `src/offers.rs`, `src/db.rs`, `src/stock.rs`, `src/ui.rs`, `src/forms.rs`, схема 4. На реальном складе A→B и B→C дали для поиска A ровно три прямых складских B (`MA4770`, `OFL0011`, `OM37910`); C не появился, B→A не создано. Все связи имеют `OPERATOR`, основание/время/raw/normalized/type/brand; конфликтующие типы сохранены и помечены. Self/different-type stock links отклонены. Ручной DIRECT_ANALOG без подходящей связи отклонён.

Схема 4, миграции v1/v2/v3→v4, quick_check/FK, прежние local/stock/PDF регрессии и 23 malformed/recovery-сценария — PASS. Исходный `sklad.db` не изменён. Evidence: [общий AUTO](evidence/R1-T04-T07/r1-commercial-report.json), [миграции v1](evidence/R1-T04-T07/migration-v1/migration-v1-v4.json), [v2](evidence/R1-T04-T07/migration-v2/migration-v2-v4.json), [v3](evidence/R1-T04-T07/migration-v3/migration-v3-v4.json), [stock](evidence/R1-T04-T07/stock-regression/stock-report.json).

**PE:** `artifacts/r1-t04-t07/PartsPrice.exe`; 1 803 776 байт; SHA-256 `E208ACC0D20B02CFA1C066D61B0683114320A6977A836BDD9468038FC4EDC4DB`. AT-67, две чистые сборки, imports/static CRT/resources/notices — PASS: [PE](evidence/R1-T04-T07/pe-report.json). Полный benchmark NOT_RUN.

## Единый USER_UI-протокол

**Покрытые пункты:** локальная AT-04, NUM-017…NUM-023/NUM-025, provenance/conflicts UI.  
**Fixture:** `C:\PartsPrice\PartsPrice-docs\checks\evidence\R1-T04-T07\fixtures\sklad.db`; 49 152 байта; SHA-256 `DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5`.  
**Запуск с отдельной тестовой БД:**

```powershell
& "C:\PartsPrice\artifacts\r1-t04-t07\PartsPrice.exe" --r1-ui-smoke "C:\PartsPrice\PartsPrice-docs\checks\evidence\R1-T04-T07\ui-r1-t04"
```

- **UI-R1-T04-01 — NOT_RUN.** Запустить команду, выбрать fixture через «Склад». Ожидание: 7 позиций/43 номера/7 операций, read-only импорт завершается без сети.
- **UI-R1-T04-02 — NOT_RUN.** В «Аналоги → Создать» задать `OPERATOR-A` OEM → `Toyota 17801-F0060` OEM, тип `REPLACEMENT`, основание `UI A-B`; затем `Toyota 17801-F0060` OEM → `JDJA-8ADFF` OEM, основание `UI B-C`. Ожидание: обе записи `OPERATOR` / «Указано оператором», время/основание видны; автоматической обратной записи нет.
- **UI-R1-T04-03 — NOT_RUN.** Ввести `OPERATOR-A`, тип OEM, режим «Оригинал и прямые аналоги», искать. Ожидание: ровно три строки DIRECT_ANALOG для B с основанием `UI A-B`; `JDJA-8ADFF` отсутствует, цены/остатки не изменились связью.
- **UI-R1-T04-04 — NOT_RUN.** Открыть «Связи / provenance / конфликты»: направления только A→B и B→C, B→A отсутствует. Затем создать вторую A→B с типом `CONTRADICTED_TYPE` и основанием `UI conflict`. Ожидание: обе A→B сохранены со своими основаниями/временем и пометкой конфликта, значения не перезаписаны.

**Windows / DPI / условия:** NOT_RUN.  
**Скриншоты/замечания пользователя:** NOT_RUN.  
**Итог USER_UI:** NOT_RUN. После результата каждого шага и Windows/DPI протокол может быть обновлён; `TESTED` до USER_UI PASS не присваивается.  
**PE изменился после прогона:** NO на момент выдачи; прогон ещё не выполнен.

## Повторный автоматический контур — 2026-12-14

**Повторный AUTO: PASS.** На прежнем PE `E208ACC0…C4DB` пройдены 12 фаз: commercial, storage, v1/v2/v3→v4, local/stock/PDF регрессии и runtime notices. [Отчёт](evidence/R1-T04-T12/final-r1-t04-t07/r1-commercial-report.json), [команды](evidence/R1-T04-T12/commands.txt).

**UI-smoke: PASS.** Для R1-T04 главное окно создано на копии fixture, нативные контролы найдены, `WM_CLOSE` завершил процесс с кодом 0; quick_check/FK и отсутствие пустого recovery подтверждены. Это только неинтерактивный create-close, не сценарная проверка UI-R1-T04-01…04. [Smoke-протокол](evidence/R1-T04-T12/ui-smoke-r1-t04-t07-final/R1-T04.json).

[AT-67](evidence/R1-T04-T12/pe-r1-t04-t07/pe-report.json), `cargo fmt` и Clippy — PASS; PE не изменился. USER_UI остаётся NOT_RUN, задача — IMPLEMENTED; полный benchmark не запускался. [Сводный отчёт](evidence/R1-T04-T12/auto-summary.json).
