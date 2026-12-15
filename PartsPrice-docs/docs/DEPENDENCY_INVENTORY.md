# Dependency inventory — R0-T01…R2-T04

**Область:** toolchain, нативное окно, SQLite, read-only склад, прямые аналоги, ручные предложения, цены/версии, клиентский Unicode PDF/text, recovery/history/backup, DPAPI/redaction, каталог ошибок, координатор источников, ограниченный WinHTTP HTTPS, потоковый JSON/XML parser и capability registry  
**Основание:** ARCH-001…ARCH-014, SEC-001…SEC-003, SEC-011, NFR-012/NFR-013  
**Фактическая сборка:** [R2-T01…R2-T04/AT-67](../checks/evidence/R2-T01-T04/pe-report.json)  
**Release exe:** `artifacts/r2-t01-t04/PartsPrice.exe`  
**SHA-256:** `44397F73C0071D59F1800EFEAC24F31BA39A2FEF0BF207BB956E27FC50F018C3`  
**Размер:** 2 252 288 байта; предел 3 145 728 байт по решению пользователя `pe-budget-3mib-1.0`  
**Cargo.lock SHA-256:** `808CCC89FB4EE5BBA90582C728AB9D6FBF177F7501CA6B3473EEDEBE1761D8EE`

Две release-сборки с очисткой между ними совпали. Imports, static CRT, notices/font/manifest/resources и отсутствие внешних runtime-зависимостей проверены `verify-release.ps1`.

## Прямой crate SQLite

`rusqlite = "=0.44.0"` используется с `default-features = false` и единственной feature `bundled`/`modern_sqlite`. Features chrono, uuid, url, load_extension, SQLCipher, hooks, CSV, serde и WASM не включены. Новых runtime crate для PDF, SHA-256, нормализации, склада, recovery/history, DPAPI, redaction или benchmark не добавлено. DPAPI CurrentUser использует системную `Crypt32.dll`; plaintext Rust/native буферы явно очищаются `src/security.rs`.

| Package | Версия | Происхождение | Лицензия | Features и связь | Обоснование |
|---|---|---|---|---|---|
| `rusqlite` | 0.44.0 | crates.io, `https://github.com/rusqlite/rusqlite` | MIT | Прямая dependency; no defaults, `bundled`; MSRV 1.89 | Rust API SQLite, потоковые statements, транзакции и constraints |
| `libsqlite3-sys` | 0.41.0 | crates.io, тот же upstream | MIT | Транзитивная FFI; `bundled`, `bundled_bindings`; MSRV 1.88 | Статический SQLite 3.55.0, внешняя DLL не нужна |
| `bitflags` | 2.13.2 | crates.io | MIT OR Apache-2.0 | Транзитивная rusqlite | Типы флагов открытия SQLite |
| `fallible-iterator` | 0.3.0 | crates.io | MIT/Apache-2.0 | Транзитивная rusqlite | Fallible iterator API |
| `fallible-streaming-iterator` | 0.1.9 | crates.io | MIT/Apache-2.0 | Транзитивная rusqlite | Потоковые строки без полной материализации |
| `smallvec` | 1.16.6 | crates.io | MIT OR Apache-2.0 | Транзитивная rusqlite | Небольшие внутренние массивы |

SQLite 3.55.0 поставляется amalgamation в `libsqlite3-sys`; Fossil check-in `c63252be05c68d554991a6c822b67595ea35`. Public-domain notice и blessing встроены в exe.

## SQLite compile-time footprint и безопасность

`.cargo/config.toml` закрепляет `LIBSQLITE3_FLAGS`, которые отключают неиспользуемые FTS3/FTS5, R*Tree, DBSTAT, STAT4, soundex, column metadata и load extension. Дополнительно исключены UTF16 C API, datetime/deprecated/get_table/incrblob/shared-cache/trace/progress/deserialize/explain API. `SQLITE_OMIT_LOAD_EXTENSION` дополнительно исключает загрузку внешнего кода. JSON, FK, STRICT, WAL, `synchronous=FULL`, URI read-only/immutable, quick/FK checks, transactions, `ALTER TABLE` и `VACUUM INTO` сохранены и проверены.

Это уменьшило готовый PE на 392 704 байта в первом измеренном варианте R0-T05/R0-T06. Лимит размера не изменялся; функции не выносились во внешние DLL/resources.

## PDF и шрифт

PDF writer — собственный `src/pdf.rs`, допустимый ARCH-005 эквивалент без нового crate. Используются PDF 1.7, Type0/CIDFontType2, Identity-H, встроенный TrueType subset, `ToUnicode`, checked layout и атомарный `MoveFileExW` без replace. Деньги остаются signed integer копейками и форматируются с двумя знаками RUB.

| Компонент | Версия/источник | Лицензия | Фактические данные |
|---|---|---|---|
| Noto Sans variable source | Google Fonts upstream commit `97b86ff6f36da243cc5de16185f9e82eebec2970`, `ofl/notosans/NotoSans[wdth,wght].ttf` | SIL OFL 1.1 | 2 049 096 байт; SHA-256 `BFB7BB691513F12E734DC346C03A03F784912432D7E3FA8E56EFCF906FE86B3D`; runtime resource только после subset |
| `NotoSans-PartsPrice.ttf` | Instance wght=400/wdth=100; subset ASCII, Latin-1, Cyrillic U+0400–04FF и зафиксированной пунктуации | SIL OFL 1.1, copyright 2022 The Noto Project Authors | 39 332 байта; SHA-256 `CC3A987B3043A8070D121639085F6CEFE944ED5254C6DE2DD073E9712C539124`; RCDATA/1001 |
| OFL notice | Тот же pinned upstream commit | SIL OFL 1.1 | 4 396 байт; SHA-256 `CEE9892F9F0CC8FE882C9E9537EE6A89621D86EE7CEAF70B02E2B2B1C25C061A`; полный текст встроен в NOTICES |

Subset создаётся `scripts/build_font_subset.py` с инструментом разработки `fontTools==4.60.1`; recalc timestamp отключён. FontTools не нужен для сборки закреплённого subset или запуска exe. Отсутствующий glyph даёт явную `FONT_GLYPH_MISSING`, скрытой замены нет.

## Build-only Cargo packages

| Package | Версия | Лицензия | Назначение |
|---|---|---|---|
| `cc` | 1.14.0 | MIT OR Apache-2.0 | Компиляция SQLite C через MSVC |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 | Обнаружение MSVC toolchain |
| `pkg-config` | 0.3.34 | MIT OR Apache-2.0 | Build-time discovery API; bundled PE его не использует |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 | Разбор build command lines |
| `vcpkg` | 0.2.15 | MIT/Apache-2.0 | Build-time discovery API; внешняя библиотека не подключается |

Python 3.14.3, fontTools 4.60.1, pypdf 6.6.2, PyMuPDF 1.26.7, Xpdf `pdftotext` 4.00 и Pillow 12.3.0 являются development/test tools. Они не входят в runtime, не вызываются готовым exe и не нужны для запуска/просмотра notices/PDF.

Для повторного локального создания test-only tool directories:

```bash
python -m pip install --target artifacts/font-tools fonttools==4.60.1
python -m pip install --target artifacts/pdf-tools pypdf==6.6.2 pymupdf==1.26.7 Pillow==12.3.0
PYTHONPATH=artifacts/font-tools python scripts/build_font_subset.py
```

Xpdf устанавливается отдельно только для независимой проверки извлечения текста.

## Toolchain и системные компоненты

| Компонент | Версия / происхождение | Лицензия и notices | Связывание |
|---|---|---|---|
| Rust compiler / Cargo / std | 1.95.0; rustc `59807616e1fa2540724bfbac14d7976d7e4a3860`; LLVM 22.1.2 | Полные Rust std notices сохранены | `x86_64-pc-windows-msvc`; static CRT |
| MSVC C++ CRT и linker | MSVC 14.52.37025; `link.exe` 14.52.37029.0 | Microsoft Visual Studio license | Static CRT через `+crt-static`, `/Brepro` |
| Windows SDK и `rc.exe` | SDK 10.0.26100.0; `rc.exe` 10.0.26100.7705 | Microsoft Windows SDK license | System import libraries и PE resources |
| SQLite | 3.55.0 bundled | Public domain; notice встроен | Статический машинный код в PE |
| Windows 10 system DLL | Runtime ОС | Компоненты ОС Microsoft | Сторонних DLL/runtime-движков нет |

Release-параметры: `opt-level=z`, LTO, один codegen unit, `panic=abort`, strip, `incremental=false`.

## PE system imports

| DLL | Назначение |
|---|---|
| `KERNEL32.dll` | Loader, файлы/identity/hash, память, mutex/events, SQLite/backup/PDF publish, LCMapStringW и local time |
| `USER32.dll` | Нативные окна, controls, keyboard, DPI, clipboard и message loop |
| `COMCTL32.dll` | Виртуальный ListView/header/progress v6 |
| `COMDLG32.dll` | Нативный диалог явного выбора локального `sklad.db` |
| `GDI32.dll` | DPI-шрифты и GDI-объекты |
| `ADVAPI32.dll` | `GetUserNameW` для per-user instance identity |
| `CRYPT32.dll` | `CryptProtectData`/`CryptUnprotectData` DPAPI CurrentUser с UI forbidden; только ciphertext в БД/backup |
| `SHELL32.dll` | `ShellExecuteW` только по явной команде для allowlisted официального HTTPS manual fallback; без автоматического открытия URL |
| `bcrypt.dll` | `BCryptGenRandom` для UUID BLOB(16) |
| `bcryptprimitives.dll` | Системный CNG entropy для защищённого RandomState `HashMap` склада |
| `ole32.dll` | Системная MSAA/COM-аннотация |
| `WINHTTP.dll` | Async HTTPS, certificate/hostname, deadline и redirect/retry policy |
| `CABINET.dll` | Системная Windows Compression API для сборки/просмотра встроенных notices |
| `api-ms-win-core-synch-l1-2-0.dll` | `WaitOnAddress`/wake APIs Rust std |
| `ntdll.dll` | Системные native APIs Rust std |

Финальный `verify-release.ps1` отдельно проверяет unexpected и dynamic CRT imports.

## Notices и ресурсы

`resources/NOTICES.txt`: 458 520 байт, SHA-256 `83FB1AD229755ADF29960CA931256213A675E240050E999A57D83892D0244FBB`. Содержит Rust/crates/SQLite notices и полный Noto OFL. В PE текст встроен как XPRESS-Huffman ресурс с 8-байтовым размером оригинала; `build.rs` использует системную Compression API при сборке, а приложение распаковывает его только для просмотра лицензий. `verify-release.ps1` и `--r0-notices` независимо сверяют распакованные байты с исходником. `resources/DEPENDENCY_NOTICES.txt` относится к Cargo graph: 31 352 байта, SHA-256 `46C953235C6D1096C2E6BA71E1470206EE0A767FDCBFDED53CBD175E1C1DF423`.

| Ресурс | Размер | SHA-256 | Назначение |
|---|---:|---|---|
| `RCDATA/1000` | 45 258 байт XPRESS-Huffman; decoded 458 520 байт | resource `32259C10E672D96339C087A8304899F77E5B7734CB516E79942328F02087ABC1`; decoded `83FB1AD229755ADF29960CA931256213A675E240050E999A57D83892D0244FBB` | Rust, runtime crates, SQLite, Noto OFL и supplemental notices |
| `RCDATA/1001` | 39 332 байта | `CC3A987B3043A8070D121639085F6CEFE944ED5254C6DE2DD073E9712C539124` | Embedded Unicode PDF font subset |
| `RT_MANIFEST/1` | 977 байт | `A8FBA5188C81F3502AE7B3B211553949AC3760C3CBC5909B9335E18A8B50DE6A` | Windows 10, comctl32 v6, Per-Monitor V2 |
| `RT_VERSION/1` | 580 байт | `9F9FD72F154C5F039A7E655DB1B02DF8710B30FBECA00DC2B5CB567AE1AB1252` | Version information |

Общая полезная нагрузка ресурсов текущего PE — 86 147 байт. Notices доступны через «О программе → Лицензии» и дополнительно проверены неинтерактивным `--r0-notices`. Обязательных внешних несистемных ресурсов нет.

## Координатор, parser и источники R2

Новых crate нет. `src/coordinator.rs` ограничивает четырьмя worker и одним активным запросом на источник; `src/http.rs` использует системный WinHTTP, monotonic deadline, отмену и фактические retry. `src/response.rs` содержит собственные ограниченные JSON/XML readers с лимитами и integer money; внешних parser DLL/runtime не требуется. `src/sources.rs` хранит только false capability UNVERIFIED поставщиков, timeout и ссылки на DPAPI profile. Реальные поставщики не включены.

## Воспроизведение и проверки

```bash
CARGO_BUILD_JOBS=1 powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-release.ps1 -ArtifactName r2-t01-t04
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-release.ps1 -ArtifactName r2-t01-t04
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-quality.ps1
cd PartsPrice-docs && python checks/check_docs.py
```

Единый `python scripts/verify-r2.py` вызывается с аргументами, сохранёнными в [commands.txt](../checks/evidence/R2-T01-T04/commands.txt): PE/selftest/deadline, loopback HTTPS, commercial/OPS, client PDF/text/SQLite checks, миграции v1/v2/v3/v4→v5, local/stock/PDF регрессии, четыре create-close smoke, quality и docs. [Сводный AUTO](../checks/evidence/R2-T01-T04/r2-acceptance-report.json) имеет статус `AUTO_PASS`, но не присваивает `TESTED`/`ACCEPTED`.

Сценарный USER_UI выполняет пользователь по `checks/AT-R2-T01.md` и `checks/AT-R2-T04.md` после фиксации PE; R2-T02/R2-T03 имеют только AUTO-части и общие UI-проверки соседних задач. Полный benchmark этим списком не запускается.

Профильные протоколы: [R0-T02](../checks/AT-R0-T02.md), [R0-T03](../checks/AT-R0-T03.md), [R0-T04](../checks/AT-R0-T04.md), [R0-T05](../checks/AT-R0-T05.md), [R0-T06](../checks/AT-R0-T06.md), [R0-T07](../checks/AT-R0-T07.md), [R0-T08](../checks/AT-R0-T08.md), [R1-T08](../checks/AT-R1-T08.md), [R1-T09](../checks/AT-R1-T09.md), [R1-T10](../checks/AT-R1-T10.md), [R1-T11](../checks/AT-R1-T11.md), [R1-T12](../checks/AT-R1-T12.md). Старые протоколы/evidence не перезаписываются.

По решению пользователя финальный NFR benchmark отложен до окончания разработки и оформлен как блокировка R0-T07. Минимальный физический HDD-стенд, пять холодных перезапусков и второй Windows-ПК для PDF остаются внешними проверками. Development-результаты не называются их прохождением.
