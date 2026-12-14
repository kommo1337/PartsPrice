# Фактический протокол R1-T02 — локальное хранилище и миграции

**Состояние задачи:** TESTED  
**Release exe:** `artifacts/r1-t03/PartsPrice.exe`  
**SHA-256 exe:** `2D0BB121B060E6F3FE0B7DB240E437FCA7951A07762E2858C902952FCBE88DD6`  
**Реализация:** `src/db.rs`, `src/schema.sql`, `src/migration-v3.sql`  
**Проверки:** `scripts/verify-storage.ps1`, `scripts/verify-v1-migration.py`, `scripts/verify-v2-migration.py`  
**Evidence:** [storage](evidence/R1-T02/storage-report.json), [schema dump](evidence/R1-T02/schema-dump.json), [v1→v3](evidence/R1-T02/migration-v1-v3.json), [v2→v3](evidence/R1-T02/migration-v2-v3.json)

## Схема 3

Все 23 обязательные таблицы присутствуют. Денежные поля используют INTEGER, внутренние ID — BLOB(16), времена — signed INTEGER Unix milliseconds UTC. Основные соединения: `foreign_keys=ON`, WAL, `synchronous=FULL`, `cache_size=-2000`; UI reader и единый writer.

Версия 3 усиливает enforcement уже принятых норм:

- requested quantity ограничено 1–9999 при INSERT/UPDATE;
- disabled/unknown capability требует причину, enabled — доказательство, дату и протокол;
- price rules не пересекаются как при INSERT, так и при UPDATE;
- прежние constraints UUID, денег, одного активного snapshot/attempt и append-only order events сохранены.

## Проверки целостности

Self-test подтвердил rollback constraint failure, deferred FK `COMMIT` failure без сохранения строки, запрет второго writer, сетевого пути и записи в future schema. Backup во время активного reader согласован; ротация хранит пять копий; повреждённая копия не вытесняет исправную; нехватка места сохраняет прежние копии. Повреждённая рабочая БД отклоняется, restore выполняется из проверенной копии. Recovery очищает собственные staging/temp, журнал ограничен 1 МиБ с одним previous.

Независимый Python SQLite inspection: 72 объекта схемы, 23 таблицы, `quick_check=ok`, пустой `foreign_key_check`, floating-point денежных колонок нет. Наблюдаемый пик private bytes self-test — 4 943 872 байта; это функциональный development-замер, не итоговый benchmark.

## Реальные миграции

- **v1→v3:** шесть settings сохранены; история `[1,2,3]`; pre-migration backup остаётся схемой 1; исходная БД не изменена.
- **v2→v3:** четыре proposals, четыре versions и четыре export records сохранены; история `[2,3]`; backup схемы 2 с теми же данными; исходная БД не изменена.
- Искусственный сбой миграции откатывает схему и данные; неизвестная более новая версия доступна только для диагностики.

## AT

| AT | Результат |
|---|---|
| AT-61 | PASS: повреждение останавливает запись; невалидная копия отклоняется; проверенная восстанавливается |
| AT-62 | PASS: второй процесс активирует первый и не открывает writer; поиск/заказ вторым процессом не создаются |
| AT-63 | PASS применимых writer/commit/backup disk-full сценариев; order/PDF специальные сбои проверяются профильными задачами |
| AT-75 | PASS: backup до миграции, rollback, v1/v2→v3 и read-only future schema |

Статус относится к локальному хранилищу и миграциям. Пользовательское `ACCEPTED` и итоговые NFR-серии не присваивались и не запускались.
