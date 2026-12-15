# Протокол R2-T02 — Deadline и retry

**Состояние задачи:** IMPLEMENTED  
**Матрица зафиксирована:** 2026-12-14, до изменения реализации  
**Зависимости:** транспорт R0-T04 TESTED; координатор реализуется в R2-T01 этой группы.

## Матрица приёмки

| Проверка | Класс | Назначенный объём и доказательство |
|---|---|---|
| AT-18, SUP-023, ARCH-011/013, NFR-011 | AUTO | Monotonic deadline 5…60 с, по умолчанию 15 с; DNS/connect/send/receive/TLS/redirect/retry/разбор получают только остаток; задержки стадий по отдельности/совместно, остальные источники сохраняются |
| AT-26, SUP-024…027, SEC-014 | AUTO | Read-only максимум три фактические попытки; только временный сбой/429/документированные временные 5xx; delay-seconds и HTTP-date; внутренние retry учтены серверным счётчиком. Общий retry не содержит order-create API |
| AT-24/25, SEC-004/005 | AUTO | Повтор TLS/hostname/HTTP/redirect на loopback HTTPS; запрещённые сертификаты/хосты без ignore, секреты не переносятся |
| Отмена ожидания/вызова | AUTO | Явный cancellation token прерывает retry sleep и WinHTTP wait в пределах системного API; поздний ответ не публикуется |
| AT-67/73 | AUTO + USER_UI | PE и закрытие без worker/сети; пользовательский прогон общий с R2-T01 для связанного UI, отдельный сценарный тест не требуется |
| Реальный поставщик/заказ, AT-72 | NOT_APPLICABLE | Нет VERIFIED паспорта/доступа и безопасного order-контура; loopback не засчитывается как поставщик |
| Полные серии времени/памяти | FINAL_BENCHMARK | Только финальный release/стенд; контрольные deadline assertions не называются полным benchmark |

## Итоги AUTO

**AUTO: PASS.** Monotonic stage fixtures DNS/connect/send/receive/parse: 72, 63, 64, 61, 61 мс; совмещённый deadline 124 мс. Loopback HTTPS подтвердил сертификаты/hostname, HTTP/redirect policy, delay-seconds и HTTP-date, остаток общего deadline и фактические попытки: read-only retry исчерпывается после трёх запросов/двух повторов. GET и semantically read-only POST возвращают тело и проверенный `application/json`; неверный Content-Type и 403 отклонены.

Отмена WinHTTP завершилась `SEARCH_CANCELLED` за 73 мс; отмена ожидания `Retry-After` после HTTP 429 — за 4 000 мс с одним фактическим запросом, второго запроса не было. Максимальный sampled private bytes loopback — 5 902 336 байт. Временный test CA удалён, реальные поставщики не вызывались.

**PE / SHA-256:** `artifacts/r2-t01-t04/PartsPrice.exe`, 2 252 288 байта; `44397F73C0071D59F1800EFEAC24F31BA39A2FEF0BF207BB956E27FC50F018C3`. Доказательства: [transport](evidence/R2-T01-T04/network-report.json), [deadline](evidence/R2-T01-T04/r2-deadline.stdout.txt), [сводный AUTO](evidence/R2-T01-T04/r2-acceptance-report.json), [PE](evidence/R2-T01-T04/pe-report.json). Полный benchmark не запускался. Во время серии были прерывистые `0xc0000005` с модулем `unknown`, в том числе у `rustc`/build tools; причина не установлена. Итоговый AUTO_PASS относится к зафиксированному PE и не устраняет это наблюдение.

## Пользовательский интерфейс

Сценарный `USER_UI=NOT_APPLICABLE`: новых отдельных UI-действий у задачи нет; видимый результат ошибки/повтора покрыт единым чек-листом R2-T01. Это не заменяет AUTO фактических попыток и deadline.
