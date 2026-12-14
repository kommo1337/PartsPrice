# Фактический протокол R0-T04 — Ограниченный WinHTTP HTTPS

**Состояние задачи:** TESTED в прототипном объёме  
**Итоги:** AT-24/25/26/67 в объёме задачи — PASS  
**Release exe:** `artifacts/r0-t04/PartsPrice.exe`  
**SHA-256:** `E5B6D4423C5F59D64CD4C53FC93EAE376B1DD26761501D4EFF67794A82CF8E52`  
**Размер:** 2 076 160 байт при пределе 2 097 152 байта  
**Реализация:** `src/http.rs`, системный `WINHTTP.dll`; OpenSSL и async-runtime отсутствуют  
**Автотест:** `scripts/verify-network.ps1`, loopback `scripts/https_test_server.py`  
**Доказательства:** [network-report.json](evidence/R0-T04/network-report.json), [pe-report.json](evidence/R0-T04/pe-report.json), [reproducibility.json](evidence/R0-T04/reproducibility.json)

## Метод

Четыре сервера на `127.0.0.1`: доверенный localhost, expired, wrong-host и self-signed. Для успешного TLS создан отдельный тестовый CA; Windows показала предупреждение, отпечаток был сверен с `ca.pem` до подтверждения. CA добавлялся только в `CurrentUser` и удалён в `finally`; закрытые ключи тестовых серверов удалены. Внешние поставщики и order create не вызывались. Authorization/cookie/API key в запросах — фиксированные строки `R0T04-NOT-A-SECRET`, а не доступы.

WinHTTP запущен в async mode. DNS/connect/send/receive/read ожидают completion через события и оставшийся `Instant` deadline; при тайм-ауте request закрывается, состояние и буфер живут до `HANDLE_CLOSING`. Certificate/hostname validation остаётся системной, ignore-флаги отсутствуют. Automatic redirect/authentication/cookies отключены, connect retries равен 1. Разрешены TLS 1.2+, только GET, до трёх redirect внутри исходного хоста и до двух retry read-only. Ответ ограничен 16 МиБ.

## Фактические случаи

`transport` — счётчик попыток отправки приложения, `HTTP` — фактически полученные сервером HTTP-запросы. При TLS-ошибке HTTP равен нулю, хотя попытка соединения/отправки равна одной.

| Случай | Результат | Время, мс | transport / HTTP |
|---|---|---:|---:|
| Доверенный HTTPS и hostname | PASS | 2591 | 1 / 1 |
| Plain HTTP | `HTTPS_REQUIRED` до сети | 0 | 0 / 0 |
| Credentials в URL | `URL_REJECTED` до сети | 0 | 0 / 0 |
| Self-signed | `CERTIFICATE_VALIDATION` | 2165 | 1 / 0 |
| Expired | `CERTIFICATE_VALIDATION` | 2198 | 1 / 0 |
| Wrong host | `CERTIFICATE_VALIDATION` | 2161 | 1 / 0 |
| Три same-host redirect | PASS | 2160 | 4 / 4 |
| Cross-host redirect | `REDIRECT_CROSS_HOST` | 2169 | 1 / 1 |
| HTTPS→HTTP | `REDIRECT_REJECTED` | 2191 | 1 / 1 |
| Более трёх redirect | `REDIRECT_LIMIT` | 2177 | 4 / 4 |
| Retry-After seconds | PASS, 2 retry | 2614 | 3 / 3 |
| Retry-After HTTP-date | PASS, 1 retry | 2555 | 2 / 2 |
| Retry-After 60 секунд вне deadline | `DEADLINE_EXCEEDED`, новый вызов не выполнен | 2194 | 1 / 1 |
| Временный 503 | PASS, 2 retry | 2190 | 3 / 3 |
| Нетранзиторный 500 | `HTTP_STATUS`, retry нет | 2152 | 1 / 1 |
| Сервер задерживает receive на 6 с при deadline 5 с | `DEADLINE_EXCEEDED` | **5006** | 1 / 1 |
| Тело 16 МиБ+1 | `RESPONSE_LIMIT` | 2229 | 1 / 1 |

Cross-host target не получил новый HTTP-запрос, поэтому тестовые Authorization/cookie/key туда не переносились. Фактические счётчики сервера совпали с transport во всех HTTP-сценариях. Пиковая выборка private bytes — **21 471 232 байта**, предел пиковой памяти 96 МиБ соблюдён.

Времена loopback включают текущую системную инициализацию TLS и не являются оценкой поставщика. 5006 мс при monotonic deadline 5000 мс включают планирование/завершение; новый запрос или retry после deadline не выполнялся.

## AT-67 и итог

Две release-сборки с `cargo clean --release` между ними дали одинаковый SHA-256. PE imports: `ADVAPI32.dll`, `api-ms-win-core-synch-l1-2-0.dll`, `bcrypt.dll`, `COMCTL32.dll`, `GDI32.dll`, `KERNEL32.dll`, `ntdll.dll`, `ole32.dll`, `USER32.dll`, `WINHTTP.dll`. Unexpected imports и dynamic CRT imports — пустые списки.

Notices 453 967 байт, manifest 977 байт, version info 600 байт; внешние несистемные runtime-ресурсы не нужны. `cargo fmt --check`, `cargo clippy --release --locked -- -D warnings` и все профильные проверки прошли на этом же SHA-256.

Mock подтверждает только внутренний ограниченный транспорт. Реальная интеграция, CAPTCHA/Security Check поставщиков, паспорта и order create этим протоколом не заявляются.
