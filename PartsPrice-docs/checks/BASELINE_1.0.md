# `docs-baseline-1.0` — отчёт базовой версии

**Состояние:** ACCEPTED; пользователь принял документационную базовую версию.

Перечень включает все обычные файлы `PartsPrice-docs`, включая архивный источник и инструменты документации. Сам этот отчёт исключён из хэширования, чтобы избежать самоссылки. Повторный запуск `python checks/generate_baseline.py` из каталога `PartsPrice-docs` должен воспроизвести тот же перечень и SHA-256 при неизменных файлах.

**Хэшировано файлов:** 48

| Файл | SHA-256 |
|---|---|
| `AGENTS.md` | `c8f7df06e31869e741e9609a7b8a58c8c5028cc8a9d710086adace1b555ca7d4` |
| `archive/TZ_v0.3.md` | `90253eeb58556e78df096d837432bd89a6d17abe01a1367359ae5ff1d0d4b0db` |
| `checks/check_docs.py` | `373e7f96a541c922a6171e58c968a679346af4d3fa1ad26b3dced3321967673a` |
| `checks/DOCUMENTATION_CHECKS.md` | `082c2feac64070094bcfc7d10c5c54ab61fd668eae3b23c8deb9ac3c555e3f5e` |
| `checks/generate_acceptance.py` | `f7bcc28a02948f0587ac9bc116f07d5ab5e9555fbea9a6ec9264730ffb3e8eca` |
| `checks/generate_baseline.py` | `764e06c863a1082d2339eb976f724b13b84d9b14b1389b4bf02dca2218d0091c` |
| `checks/generate_traceability.py` | `5fe46b6389292e1cd7f5961a3db16c04390a422f3deddc16ab5d0b289ab8c639` |
| `docs/acceptance/AT-COMMERCIAL.md` | `445ea6ae02b626851f084d5f4d16f7e776fedba64760698ff3ff8d0345ac4d4f` |
| `docs/acceptance/AT-LOCAL.md` | `2c6c936f64ecffeaf1580a978169582dfeff3b5b26d2749f051452ddc030ac75` |
| `docs/acceptance/AT-NETWORK.md` | `e7517f2c8d3d8c12d37a8407be50e4cd69c556b5191ad7956fe9dbb71dc6235a` |
| `docs/acceptance/AT-ORDERS.md` | `8599761035b6b4cbb664c9a82c7ce3870fd66ad8f0e9bd167fca7be89a560e3b` |
| `docs/acceptance/AT-PERFORMANCE.md` | `7dff6409fec886d84e504194c5628723ea280d36710201ca8436287510e29d68` |
| `docs/adr/0001-rust-native-win32.md` | `bc5c928fb9970cd187f4b5927f1d681ab8312360c3656a0b50f82734e1ac4070` |
| `docs/adr/0002-sqlite-for-application-data.md` | `d0451882d28dc48e21294e82044f3fb7b203bd1ea759dd317796f16926490166` |
| `docs/adr/0003-independent-read-only-stock-reader.md` | `17d17b12f6d3b82759b8621605c094c0bb3ceccccdd924123c6da8493c48ecd1` |
| `docs/adr/0004-safe-order-submission.md` | `fe3e2187d8389ad07ca0d783faf1ee29c33c7921f1d8d7783e8389cd6e0545c7` |
| `docs/contracts/order-states.md` | `56183422166fda071fc31acfc22d4bbdaa4456432c9599c7a230d75a9b5e4e6c` |
| `docs/contracts/proposal-states.md` | `6738a5fdf8781319c3da94d24d9e7a137c8bde985e3be0e92f8cf92c16404a28` |
| `docs/contracts/sklad-dat-v1.md` | `d8c193118e6b1520502a1b540615a244e5660dc93f4e36b9199007da91cb7e27` |
| `docs/contracts/sqlite-schema.md` | `dfca120368b94a3bef456b721285d4ecdd44b65b24d11e573bca72599d652464` |
| `docs/contracts/supplier-capabilities.md` | `216239b37f378e07cae4231091d93a13e19415e91d5c430bc53af576cba5d823` |
| `docs/GLOSSARY.md` | `90c0e680a45aab028a41e5f08fc88f0b3b6f1734d7766d7fc508e681efe468f8` |
| `docs/GOVERNANCE.md` | `03f1e7550f281ef0483a78d171f0596dbdf74ccd25d338ae3c42823dd56131f6` |
| `docs/INDEX.md` | `1c0bf82857fc93a3131b9e73de524ebcf365e8e031827d34c5997acee77d97c4` |
| `docs/MIGRATION_REPORT.md` | `0fba068ed28f399164a251df36d3cabb51dbe247051977dc9eedbcbedbcee23d` |
| `docs/requirements/ARCHITECTURE.md` | `b0ea9bf9c151fd22b21aa66435849f1a45e1da669525fee393385f56ce280a5d` |
| `docs/requirements/DATA_MODEL.md` | `248353dac62990300cd07548a5dc4efa9f07eb335992933210f70e3f27029d52` |
| `docs/requirements/LOCAL_STOCK.md` | `1d63de20b62e357a98c7cff8b98542e43c24c41847d54fbb5d38cc2e18c56a12` |
| `docs/requirements/NONFUNCTIONAL.md` | `cabb5a569ca17bee63bcd52072a906cc02b98e0d0252a4e1e06eee200480810a` |
| `docs/requirements/NUMBERS_AND_ANALOGS.md` | `928529fe2b79164017f0c25e19f462e55aa1ae3a586f544d1198898979620564` |
| `docs/requirements/ORDERS.md` | `4c47eced053ea8773fd8e98d6d0466c86a75e808e0db141ffd7de0258b723dcd` |
| `docs/requirements/PRICING.md` | `8fbe92eb43a111c96f963859c8cb803ced3eb4d9e0fecf95591c82d50bd11c19` |
| `docs/requirements/PRODUCT.md` | `3d47c551bab50b2b730d16e536071d6ec3a57c9ed8692c0536d15b6515e88627` |
| `docs/requirements/PROPOSALS.md` | `740aa30dec3325728447fef34714b175ab84f802d288c0e2c1c56d8044588c28` |
| `docs/requirements/RELIABILITY.md` | `6be292c15e38b6ff753dd8c16593fc748686add2add0f44efc92672af9e4cf9c` |
| `docs/requirements/SECURITY.md` | `96216bfdfb175dd58a510fd7d442265a8bf3cec3362998993cf9c6070491ddc0` |
| `docs/requirements/SUPPLIERS.md` | `cb29fc600b94b531a865a038219d2aba91a27e07e223a0249536cfe4114e81ed` |
| `docs/requirements/UI_UX.md` | `c9fe68559ad942e8549a4b4a279057b35c5c9e7fe542871261f3729501036ec5` |
| `docs/suppliers/TEMPLATE.md` | `70d3614bdef48b862dd13b67a7e897154d194140f9749df50d8188b20ffbb757` |
| `docs/TRACEABILITY.md` | `c6b2cc130f3a4832126ba420a20c096a270054334fc792c3d317babdb1209c59` |
| `plans/RELEASE_0.md` | `1e05b22d1663e73d466f08852f2ccaf5518127f1581ba3d98b5692fe467ee8bd` |
| `plans/RELEASE_1.md` | `e65683a4a39c6e13bc4641eae2a9e33206070a4d935e229bf0ebed76019df659` |
| `plans/RELEASE_2.md` | `99fc00a846bba83cb391ecb7b1174b06c8f83899442787091768e4a36dd35efa` |
| `plans/RELEASE_3.md` | `bdec9c5e0544e68ae0cfe4995a04d5e42b1dde4def6f3b173adf84bfe778e427` |
| `plans/RELEASE_4_BACKLOG.md` | `a41de23d56eb3642bb2720e779f70f9b9aba5946cf2046ae8544e7ae80b0807c` |
| `plans/ROADMAP.md` | `69524280b431af12467e113afda1b55e4357d887be21a354c7850743db3ac8c5` |
| `README.md` | `add409f7b5947f467c4b17600bec7267736812e85ba2d1b9bef2cb2c833a70a8` |
| `STATE.md` | `08577987a947bb0209034befc0fcedc33ec61f3d8b9587ac6408f2cae06063dd` |

## Проверка базовой версии

1. `python checks/check_docs.py` — структурные, источниковые и hash-проверки.
2. `python checks/generate_traceability.py` — перестроить производную карту после изменения норм/планов.
3. `python checks/generate_baseline.py` — воспроизвести этот отчёт.
4. Ручное ревью и пять сценариев зафиксированы в `docs/MIGRATION_REPORT.md`.

Версия `docs-baseline-1.0` является действующим основанием для реализации, тестирования и приёмки. Последующие изменения управляются `docs/GOVERNANCE.md`; новая базовая версия фиксируется после полной проверки и пользовательского ревью.
