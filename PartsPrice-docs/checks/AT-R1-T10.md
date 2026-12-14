# Протокол R1-T10 — История и backup

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-14, до изменения реализации  
**Нормативный объём:** PRD-020, DATA-014…DATA-024/DATA-040, NFR-001…004/009/019; VERIFIED `sqlite-schema.md`.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| AT-45, модель истории | AUTO | Страницы 50/100/200, default 100; keyset cursor без полной материализации; позиции только выбранной версии; дата/normalized/client/state/supplier фильтры и подходящие индексы/query plans |
| AT-45, интерфейс | USER_UI | Виртуальная страница, следующая страница, пять фильтров, выбор версии и полный просмотр её позиций в одном общем прогоне |
| AT-60, backup | AUTO | После открытия окна фоном и только при изменении revision; `VACUUM INTO` на writer без UI-блокировки; временный файл, quick_check/schema/FK, publish, пять последних успешных; повреждённая копия не вытесняет хорошую |
| AT-60/63, место и сбои | AUTO + USER_UI | Оценка DB/WAL и резерв по DATA-020 до создания; injected disk full сохраняет прежние копии/рабочую БД; безопасная причина и действие |
| AT-61/62, restore | AUTO + USER_UI | Проверка выбранной копии, safety-copy читаемой текущей БД, закрытие/переоткрытие соединений при удержанном instance mutex, атомарная замена, quick/FK; второй writer запрещён |
| DATA-022 | AUTO + USER_UI | В backup только собственная БД/история/DPAPI ciphertext; UI явно исключает `sklad.db`, PDF/text exports и logs из восстановления |
| DATA-017 | AUTO + USER_UI | Удаление выбранной истории только после подтверждения; транзакционное разрешение конкретного proposal; заказы запрещают удаление; нет удаления по возрасту; внешние PDF не удаляются |
| AT-75 | AUTO | v1/v2/v3/v4→v5, pre-migration backup, rollback, неизвестная новая схема read-only; прежние данные/FK сохранены |
| DPAPI portability | AUTO + USER_UI | В R1-T12 проверяется повторный ввод доступа; история остаётся доступной |
| AT-45/65/66, полный набор и серии | FINAL_BENCHMARK | 100 000 предложений/примерно 1 000 000 позиций, p95/private bytes/холодные запуски/циклы памяти только в конце разработки на HDD-стенде |
| AT-67 и регрессии | AUTO | Общий PE R1-T08…R1-T12 |

## Итоги AUTO

**AUTO: PASS.** История использует keyset cursor и страницы 50/100/200; на 236 заголовках получены 100/100/36. Пять фильтров возвращают ожидаемые наборы, а `EXPLAIN QUERY PLAN` подтверждает `proposal_history_date_id`, `proposal_history_client_id`, `proposal_history_state_id`, `proposal_history_number` и `proposal_history_supplier`; номер/поставщик начинают с производных join’ов от этих индексов. Позиции загружаются только для выбранной выданной версии.

Backup использует `VACUUM INTO`, временный файл, quick_check/schema/FK и publish; ротация оставляет пять копий, unchanged revision не создаёт копию, injected disk full сохраняет прежние SHA. Невалидная копия отклонена без потери соединений/рабочей БД; валидная восстановлена с safety-copy, атомарной заменой и удержанным instance mutex. Явное удаление требует confirmation и работает транзакционно; внешние PDF/backup не удаляются.

Схема 5 содержит 26 таблиц, quick_check=ok/FK пуст. v1/v2/v3/v4→v5 PASS, включая реальный v4 PE fixture, согласованный snapshot WAL, pre-migration copies, историю версий и сохранение данных. Исправлено повторное создание существующего `analog_source_lookup`; итоговый PE прошёл все эти проверки. Evidence: [AUTO](evidence/R1-T08-T12/r1-commercial-report.json), [query plans](evidence/R1-T08-T12/client-export/client-export-report.json), [v1](evidence/R1-T08-T12/migration-v1/migration-v1-v5.json), [v2](evidence/R1-T08-T12/migration-v2/migration-v2-v5.json), [v3](evidence/R1-T08-T12/migration-v3/migration-v3-v5.json), [v4](evidence/R1-T08-T12/migration-v4/migration-v4-v5.json), [storage](evidence/R1-T08-T12/storage.stdout.txt).

**PE:** 2 036 224 байта; SHA-256 `80E1A3522A1EFDB84581B546E0D0C6C04F260414997B9400503C1F3FFFDD7D6D`; [AT-67/reproducibility](evidence/R1-T08-T12/pe-report.json) PASS. Полный набор 100 000/1 000 000 и числовые серии не выполнялись и остаются FINAL_BENCHMARK.

## Единый USER_UI-протокол

**Покрытые пункты:** AT-45 UI, AT-60…63/75 визуальные действия, DATA-014…024/040.  
**PE / SHA-256:** `C:\PartsPrice\artifacts\r1-t08-t12\PartsPrice.exe`; `80E1A3522A1EFDB84581B546E0D0C6C04F260414997B9400503C1F3FFFDD7D6D`.  
**Fixture:** `ui-fixtures\ui-r1-t10\partsprice.db`; SHA-256 `2290EBBF8E999D5830DB020108725E6F1DA14B6651754EC98DEC9BE5DF6570E1`; каталог `backups` содержит отдельную тестовую копию для restore.  
**Запуск:**

```powershell
& "C:\PartsPrice\artifacts\r1-t08-t12\PartsPrice.exe" --r1-ui-smoke "C:\PartsPrice\PartsPrice-docs\checks\evidence\R1-T08-T12\ui-fixtures\ui-r1-t10"
```

- **UI-R1-T10-01 — NOT_RUN.** Открыть историю: по умолчанию 100 заголовков, позиции не загружаются. Дважды выбрать следующую страницу. Ожидание: 100/100/36 без полной загрузки; затем выбрать 50 и 200 в фильтрах и проверить соответствующие размеры страниц.
- **UI-R1-T10-02 — NOT_RUN.** По очереди, очищая прежние поля, проверить фильтры: дата `100…200` → 100; номер `CLIENT-A` → одно предложение; клиент `History Client` → 118; состояние `ISSUED` → 119; поставщик `AUTO Supplier` → одно. Открыть позиции основного `PP-…`. Ожидание: только активная выданная версия, все три группы и итог 420.00.
- **UI-R1-T10-03 — NOT_RUN.** Изменить настройку организации, создать backup через «Настройки», открыть список копий. Ожидание: новый проверенный `.db`, понятная граница: `sklad.db`, внешние PDF/text/logs не восстанавливаются из БД-backup; запуск/поиск остаются доступными во время фоновой операции.
- **UI-R1-T10-04 — NOT_RUN.** Выбрать «Восстановить проверенную копию», указать файл из тестового `backups`, подтвердить границы. Ожидание: проверка, safety-copy, замена и повторное открытие соединений без второго writer; история доступна, состояние соответствует копии. При запуске второго процесса с той же командой активируется первый, второй writer/поиск не создаётся.
- **UI-R1-T10-05 — NOT_RUN.** Отфильтровать тестовый DRAFT из `HIST-…`, выбрать его и выбрать удаление истории; сначала отказаться, затем повторить с подтверждением. Ожидание: до подтверждения запись остаётся; после — удалена только выбранная внутренняя история, внешние документы/backup остаются. Автоматического удаления по возрасту нет.

**Windows / DPI / условия:** NOT_RUN.  
**Скриншоты/замечания пользователя:** NOT_RUN.  
**Итог USER_UI:** NOT_RUN; задача остаётся IMPLEMENTED. Числовые NFR не заменяются этим чек-листом.  
**PE изменился после прогона:** NO на момент выдачи; прогон не выполнялся.

## Повторный автоматический контур — 2026-12-14

**Повторный AUTO: PASS.** На PE `80E1A352…F7D6D` пройдены 16 фаз, включая keyset-историю/пять query plans, backup/restore/disk-full, client/PDF/security, v1/v2/v3/v4→v5 и прежние регрессии. [Отчёт](evidence/R1-T04-T12/final-r1-t08-t12/r1-commercial-report.json), [команды](evidence/R1-T04-T12/commands.txt).

**UI-smoke: PASS.** Для R1-T10 окно создано, нативные контролы найдены, процесс закрыт с кодом 0; quick_check/FK нормальные, пустой recovery не создан. Исходная fixture содержала один ожидающий recovery, который удалён только из одноразовой smoke-копии; её SHA-256 не изменился. Сценарные UI-R1-T10-01…05 не проверялись. [Smoke-протокол](evidence/R1-T04-T12/ui-smoke-r1-t08-t12-final/R1-T10.json).

[AT-67](evidence/R1-T04-T12/pe-r1-t08-t12/pe-report.json), `cargo fmt` и Clippy — PASS; PE не изменился. USER_UI остаётся NOT_RUN, задача — IMPLEMENTED; полный benchmark и серия 100 000/1 000 000 не запускались. [Сводный отчёт](evidence/R1-T04-T12/auto-summary.json).
