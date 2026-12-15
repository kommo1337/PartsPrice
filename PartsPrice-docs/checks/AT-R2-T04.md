# Протокол R2-T04 — Capability и настройки источников

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-14, до изменения реализации  
**Зависимости:** записи препятствий R0-T08 TESTED, собственная схема и DPAPI реализованы. Общий контракт `supplier-capabilities` остаётся UNVERIFIED для включения внешних возможностей.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| SUP-001…018/035, DATA-038, PRD-008/015/031…034 | AUTO + USER_UI | Реестр Rossko/«АвтоРусь»/Armtek, состояния, timeout 5…60 с, явные enable/disable/check; включение только VERIFIED passport + доступы + HTTPS allowlist + успешная проверка + SEARCH_EXACT; unknown/missing=false |
| Capability matrix | AUTO | Десять независимых capability с evidence/verified UTC/protocol/reason; неподтверждённые DIRECT_ANALOGS/ORDER_CREATE/PAGINATION/BATCH_SEARCH остаются false; отсутствие аналогов не отключает точный поиск |
| AT-59, SEC-001…005 | AUTO + USER_UI | Профиль доступа и секрет только DPAPI CurrentUser; wipe plaintext; БД/backup/diagnostic/log не содержат plaintext; restore/reentry и HTTPS URL policy |
| Connection check | AUTO + USER_UI | Только явная команда, read-only и общий deadline; для текущих UNVERIFIED паспортов отказ до сети. Mock не меняет last_success реального поставщика |
| AT-20/24/70 | AUTO + USER_UI | Изолированные состояния и понятное действие, TLS policy, ручное предложение/сайт fallback; отсутствие доступа не создаёт предложения |
| AT-72 | NOT_APPLICABLE | Для каждого из трёх поставщиков отдельно: доступ/VERIFIED passport отсутствует; реальный адаптер — R2-T06, BLOCKED. Ни один mock не засчитан |
| AT-67/73 | AUTO + USER_UI | PE/imports, отсутствие polling/autostart/network after close |
| Другой пользователь/ПК | USER_UI | При наличии отдельного контура; иначе явный NOT_RUN |
| Полные NFR | FINAL_BENCHMARK | В конце разработки на финальном release/стенде |

## Итоги AUTO

**AUTO: PASS.** `src/sources.rs` и существующая схема 5 содержат три онлайн-источника и 30 capability: все false с причинами/evidence constraints. Timeout 5…60 секунд сохраняется, enable/check без VERIFIED passport отклоняются до сети; `network_calls=0`, `last_success_utc` не создаётся. Mock не меняет паспорта и не включает источник.

Доступ сохраняется DPAPI CurrentUser; plaintext отсутствует в БД, WAL и backup. Повреждённый test-only ciphertext приводит к «Требуется повторный ввод доступа» без потери читаемости истории. Manual fallback ограничен официальными HTTPS hosts; HTTP и произвольный host отклонены. `SHELL32.dll` используется только по явной команде пользователя для allowlisted HTTPS.

**PE / SHA-256:** `artifacts/r2-t01-t04/PartsPrice.exe`, 2 252 288 байта; `44397F73C0071D59F1800EFEAC24F31BA39A2FEF0BF207BB956E27FC50F018C3`. Доказательства: [sources/selftest](evidence/R2-T01-T04/r2-selftest.stdout.txt), [сводный AUTO](evidence/R2-T01-T04/r2-acceptance-report.json), [PE](evidence/R2-T01-T04/pe-report.json), [UI-smoke](evidence/R2-T01-T04/ui-smoke/ui-smoke-report.json). Другой пользователь/ПК и USER_UI — NOT_RUN; AT-72 для каждого поставщика — NOT_APPLICABLE.

## Единый USER_UI-протокол

**Покрытые пункты:** источники/capability/доступы/timeout/check/fallback.  
**PE / SHA-256:** `C:\PartsPrice\artifacts\r2-t01-t04\PartsPrice.exe`; `44397F73C0071D59F1800EFEAC24F31BA39A2FEF0BF207BB956E27FC50F018C3`.  
**Fixture:** `user-ui\R2-T04\partsprice.db`; SHA-256 SQLite backup fixture `1778DF4ABF9EE0162C8E4143C39EA9FF4E8C921D0EF57BC28EB726E6AE14F41E`; quick_check=ok. Использовать только синтетический секрет, не реальные доступы.

```powershell
& "C:\PartsPrice\artifacts\r2-t01-t04\PartsPrice.exe" --r1-ui-smoke "C:\PartsPrice\PartsPrice-docs\checks\evidence\R2-T01-T04\user-ui\R2-T04"
```

- **UI-R2-T04-01 — NOT_RUN.** Открыть «Настройки → Источники поставщиков». Ожидание: три поставщика имеют конкретные неподтверждённые состояния и причины, все capability false; отсутствует обещание реальных цен.
- **UI-R2-T04-02 — NOT_RUN.** Выбрать Rossko, ввести profile `UI-TEST-ROSSKO`, timeout 15 и синтетическое значение `R2-UI-TEST-NOT-A-SECRET`. Ожидание: секрет скрыт и сохранён только через DPAPI; настройки переживают повторное открытие окна источников, plaintext не показывается.
- **UI-R2-T04-03 — NOT_RUN.** Нажать «Проверить соединение», затем попытаться включить источник. Ожидание: до VERIFIED passport/доступа операция отклонена до сети с действием пользователя; состояние не становится «Готово»/«Нет результатов», последнее успешное время не выдумывается.
- **UI-R2-T04-04 — NOT_RUN.** Отключить источник, открыть ручное предложение и проверить отсутствие автоматической сети/polling. Ожидание: ручной fallback доступен, состояние «Отключён» сохраняется.
- **UI-R2-T04-05 — NOT_RUN.** При наличии второго пользователя/ПК проверить копию тестовой БД: история читается, доступ требует повторного ввода. При отсутствии контура оставить NOT_RUN.

**Windows / DPI / условия:** NOT_RUN.  
**Скриншоты/замечания пользователя:** NOT_RUN.  
**Итог USER_UI:** NOT_RUN.  
**Итог пользовательской приёмки ACCEPTED:** NOT_RUN.  
**PE изменился после прогона:** NO на момент матрицы; прогон не выполнялся.
