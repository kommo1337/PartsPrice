from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]

R0_T01_PROTOCOL = "[AT-67 R0-T01](../checks/AT-67-R0-T01.md)"
R0_T01_CODE = {
    "ARCH-001": "[rust-toolchain.toml](../../rust-toolchain.toml), [Cargo.lock](../../Cargo.lock)",
    "ARCH-002": "[static CRT](../../.cargo/config.toml)",
    "ARCH-005": "[dependency inventory](DEPENDENCY_INVENTORY.md)",
    "ARCH-006": "[dependency inventory](DEPENDENCY_INVENTORY.md)",
    "ARCH-007": "[main.rs](../../src/main.rs), [NOTICES.txt](../../resources/NOTICES.txt)",
    "ARCH-010": "[build](../../scripts/build-release.ps1), [verify](../../scripts/verify-release.ps1)",
    "NFR-012": "[verify-release.ps1](../../scripts/verify-release.ps1)",
    "NFR-013": "[verify-release.ps1](../../scripts/verify-release.ps1)",
    "NFR-017": "[build-release.ps1](../../scripts/build-release.ps1)",
    "PRD-011": "[main.rs](../../src/main.rs)",
    "PRD-024": "[Cargo.lock](../../Cargo.lock)",
    "PRD-025": "[verify-release.ps1](../../scripts/verify-release.ps1)",
    "PRD-026": "[build-release.ps1](../../scripts/build-release.ps1)",
    "SEC-011": "[NOTICES.txt](../../resources/NOTICES.txt), [inventory](DEPENDENCY_INVENTORY.md)",
}
EVIDENCE = {
    requirement: f"{code}; {R0_T01_PROTOCOL}"
    for requirement, code in R0_T01_CODE.items()
}

R0_T02_PROTOCOL = "[R0-T02 protocol](../checks/AT-R0-T02.md)"
R0_T03_PROTOCOL = "[R0-T03 protocol](../checks/AT-R0-T03.md)"
R0_T04_PROTOCOL = "[R0-T04 protocol](../checks/AT-R0-T04.md)"
UI_CODE = "[ui.rs](../../src/ui.rs), [win32.rs](../../src/win32.rs)"
UI_MEASUREMENT = "[verify-ui.ps1](../../scripts/verify-ui.ps1)"
DB_CODE = "[db.rs](../../src/db.rs), [schema.sql](../../src/schema.sql)"
HTTP_CODE = "[http.rs](../../src/http.rs)"
R0_T02_CODE = {
    "ARCH-003": f"{UI_CODE}, [manifest](../../resources/PartsPrice.manifest)",
    "ARCH-008": f"{UI_CODE}, {DB_CODE}, {HTTP_CODE}",
    "ARCH-009": f"{UI_CODE}, {DB_CODE}, {HTTP_CODE}",
    "UI-001": UI_CODE,
    "UI-002": UI_CODE,
    "UI-003": f"{UI_CODE}, [accessibility.rs](../../src/accessibility.rs)",
    "UI-004": f"{UI_CODE}, [accessibility.rs](../../src/accessibility.rs)",
    "UI-005": f"{UI_CODE}, [manifest](../../resources/PartsPrice.manifest)",
}
R0_T02_CODE.update({requirement: UI_MEASUREMENT for requirement in [
    "NFR-007", "NFR-008", "NFR-014", "NFR-015", "NFR-016", "NFR-017", "NFR-018",
]})
R0_T03_CODE = {
    requirement: DB_CODE for requirement in [
        "DATA-001", "DATA-002", "DATA-003", "DATA-004", "DATA-005", "DATA-006",
        "DATA-007", "DATA-008", "DATA-009", "DATA-010", "DATA-011", "DATA-012",
        "DATA-013", "DATA-014", "DATA-015", "DATA-016", "DATA-017", "DATA-040",
        "OPS-007", "OPS-008", "OPS-009",
    ]
}
R0_T03_CODE.update({
    "DATA-001": "[DataDirectory](../../src/db.rs)",
    "DATA-003": "[InstanceGuard](../../src/db.rs), [ui.rs](../../src/ui.rs)",
    "DATA-005": "[configure](../../src/db.rs)",
    "DATA-007": "[Writer](../../src/db.rs)",
    "DATA-008": "[Writer::transact](../../src/db.rs)",
    "DATA-010": "[schema.sql](../../src/schema.sql)",
    "DATA-014": "[apply_migration](../../src/db.rs)",
    "DATA-015": "[history_page](../../src/db.rs)",
    "OPS-008": "[DiagnosticLog](../../src/db.rs)",
    "OPS-009": "[Storage::recover](../../src/db.rs)",
})
R0_T04_CODE = {
    requirement: HTTP_CODE for requirement in [
        "ARCH-011", "ARCH-012", "ARCH-013", "SUP-023", "SUP-024", "SUP-025",
        "SUP-026", "SUP-027", "SEC-004", "SEC-005", "SEC-006", "SEC-007",
        "SEC-008", "SEC-009", "SEC-010", "SEC-014",
    ]
}
R0_T04_CODE.update({
    "ARCH-013": "[monotonic deadline](../../src/http.rs), [UTC](../../src/db.rs)",
    "SUP-027": "[read-only GET](../../src/http.rs)",
    "SEC-007": "[no supplier adapter or CAPTCHA bypass](../../src/main.rs)",
    "SEC-010": "[explicit diagnostic commands](../../src/main.rs)",
})
for mapping, protocol in [
    (R0_T02_CODE, R0_T02_PROTOCOL),
    (R0_T03_CODE, R0_T03_PROTOCOL),
    (R0_T04_CODE, R0_T04_PROTOCOL),
]:
    for requirement, code in mapping.items():
        entry = f"{code}; {protocol}"
        EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry
R0_T05_PROTOCOL = "[R0-T05 protocol](../checks/AT-R0-T05.md)"
R0_T06_PROTOCOL = "[R0-T06 protocol](../checks/AT-R0-T06.md)"
R0_T07_PROTOCOL = "[R0-T07 contour and deferred benchmark](../checks/AT-R0-T07.md)"
R0_T08_PROTOCOL = "[R0-T08 obstacle protocol](../checks/AT-R0-T08.md)"
PDF_CODE = "[pdf.rs](../../src/pdf.rs), [font subset](../../resources/NotoSans-PartsPrice.ttf)"
PDF_TEST = "[verify-pdf.py](../../scripts/verify-pdf.py), [verify-pdf-ui.ps1](../../scripts/verify-pdf-ui.ps1)"
STOCK_CODE = "[stock.rs](../../src/stock.rs), [numbers.rs](../../src/numbers.rs), [db.rs](../../src/db.rs)"
STOCK_TEST = "[verify-stock.py](../../scripts/verify-stock.py)"
R0_T05_CODE = {requirement: f"{PDF_CODE}, {PDF_TEST}" for requirement in [
    "PROP-014", "PROP-015", "PROP-016", "PROP-017", "PROP-018", "PRICE-025",
    "PRICE-026", "UI-011", "NFR-003", "NFR-010", "NFR-012",
]}
R0_T06_CODE = {requirement: f"{STOCK_CODE}, {STOCK_TEST}" for requirement in [
    "PRD-003", "NUM-005", "NUM-009", "NUM-010", "NUM-011", "NUM-012", "SEC-006",
] + [f"STOCK-{number:03d}" for number in range(1, 23)]}
R0_T06_CODE["STOCK-014"] = f"{STOCK_CODE}, [schema.sql](../../src/schema.sql), {STOCK_TEST}"
BENCH_CODE = "[bench.rs](../../src/bench.rs), [verify-benchmark.py](../../scripts/verify-benchmark.py)"
R0_T07_CODE = {requirement: BENCH_CODE for requirement in [
    "PRD-004", "PRD-005", "PRD-006", "PRD-025", "PRD-034",
] + [f"NFR-{number:03d}" for number in range(1, 21)]}
SUPPLIER_EVIDENCE = "[capability contract](contracts/supplier-capabilities.md), [Rossko](suppliers/ROSSKO.md), [АвтоРусь](suppliers/AUTORUS.md), [Armtek](suppliers/ARMTEK.md)"
R0_T08_CODE = {requirement: SUPPLIER_EVIDENCE for requirement in [
    "PRD-008", "PRD-028", "PRD-029", "PRD-030", "PRD-031", "PRD-032", "PRD-033", "PRD-034",
    "SEC-004", "SEC-005", "SEC-006", "SEC-007", "SEC-014", "SUP-035",
] + [f"SUP-{number:03d}" for number in range(1, 19)]}
for mapping, protocol in [
    (R0_T05_CODE, R0_T05_PROTOCOL),
    (R0_T06_CODE, R0_T06_PROTOCOL),
    (R0_T07_CODE, R0_T07_PROTOCOL),
    (R0_T08_CODE, R0_T08_PROTOCOL),
]:
    for requirement, code in mapping.items():
        entry = f"{code}; {protocol}"
        EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R1_T01_PROTOCOL = "[R1-T01 protocol](../checks/AT-R1-T01.md)"
R1_T02_PROTOCOL = "[R1-T02 protocol](../checks/AT-R1-T02.md)"
R1_T03_PROTOCOL = "[R1-T03 protocol](../checks/AT-R1-T03.md)"
INPUT_CODE = "[input.rs](../../src/input.rs), [numbers.rs](../../src/numbers.rs), [ui.rs](../../src/ui.rs), [verify-r1-local.py](../../scripts/verify-r1-local.py)"
R1_T01_CODE = {requirement: INPUT_CODE for requirement in [
    "PRD-013", "PRD-014", "PRD-036", "ARCH-014", "UI-001", "UI-003", "UI-004", "UI-021",
] + [f"NUM-{number:03d}" for number in range(1, 17)]}
R1_T02_CODE = {requirement: "[db.rs](../../src/db.rs), [schema.sql](../../src/schema.sql), [migration-v3.sql](../../src/migration-v3.sql), [verify-storage.ps1](../../scripts/verify-storage.ps1), [v1 migration](../../scripts/verify-v1-migration.py), [v2 migration](../../scripts/verify-v2-migration.py)" for requirement in [
    "DATA-040", "OPS-007", "OPS-008", "OPS-009",
] + [f"DATA-{number:03d}" for number in range(1, 18)] + [f"DATA-{number:03d}" for number in range(34, 38)]}
R1_T03_CODE = {requirement: "[stock.rs](../../src/stock.rs), [input.rs](../../src/input.rs), [db.rs](../../src/db.rs), [ui.rs](../../src/ui.rs), [verify-r1-local.py](../../scripts/verify-r1-local.py), [verify-ui.ps1](../../scripts/verify-ui.ps1)" for requirement in [
    "PRD-003", "DATA-040", "NUM-005", "NUM-022",
] + [f"NUM-{number:03d}" for number in range(9, 16)] + [f"STOCK-{number:03d}" for number in range(1, 23)] + [f"NFR-{number:03d}" for number in range(1, 7)]}
for mapping, protocol in [
    (R1_T01_CODE, R1_T01_PROTOCOL),
    (R1_T02_CODE, R1_T02_PROTOCOL),
    (R1_T03_CODE, R1_T03_PROTOCOL),
]:
    for requirement, code in mapping.items():
        entry = f"{code}; {protocol}"
        EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R1_T13_PROTOCOL = "[R1-T13 protocol](../checks/AT-R1-T13.md)"
R1_T14_PROTOCOL = "[R1-T14 protocol](../checks/AT-R1-T14.md)"
OPS_CODE = "[errors.rs](../../src/errors.rs), [ops_selftest.rs](../../src/ops_selftest.rs), [db.rs](../../src/db.rs), [ui.rs](../../src/ui.rs), [verify-r1-mvp.py](../../scripts/verify-r1-mvp.py)"
R1_T13_CODE = {requirement: OPS_CODE for requirement in [
    "ARCH-012", "DATA-024", "STOCK-016",
] + [f"OPS-{number:03d}" for number in range(1, 11)]}
R1_T14_CODE = {requirement: "[verify-r1-mvp.py](../../scripts/verify-r1-mvp.py), [mvp_selftest.rs](../../src/mvp_selftest.rs)" for requirement in [
    f"PRD-{number:03d}" for number in range(1, 39)
] + [f"NFR-{number:03d}" for number in range(1, 21)]}
for mapping, protocol in [
    (R1_T13_CODE, R1_T13_PROTOCOL),
    (R1_T14_CODE, R1_T14_PROTOCOL),
]:
    for requirement, code in mapping.items():
        entry = f"{code}; {protocol}"
        EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R2_T01_PROTOCOL = "[R2-T01 protocol](../checks/AT-R2-T01.md)"
R2_T02_PROTOCOL = "[R2-T02 protocol](../checks/AT-R2-T02.md)"
R2_T03_PROTOCOL = "[R2-T03 protocol](../checks/AT-R2-T03.md)"
R2_T04_PROTOCOL = "[R2-T04 protocol](../checks/AT-R2-T04.md)"
R2_COORDINATOR = "[coordinator.rs](../../src/coordinator.rs), [ui.rs](../../src/ui.rs), [r2_selftest.rs](../../src/r2_selftest.rs), [verify-r2.py](../../scripts/verify-r2.py)"
R2_HTTP = "[http.rs](../../src/http.rs), [verify-network.ps1](../../scripts/verify-network.ps1), [verify-r2.py](../../scripts/verify-r2.py)"
R2_PARSER = "[response.rs](../../src/response.rs), [offers.rs](../../src/offers.rs), [pricing.rs](../../src/pricing.rs), [security.rs](../../src/security.rs), [r2_selftest.rs](../../src/r2_selftest.rs)"
R2_SOURCES = "[sources.rs](../../src/sources.rs), [security.rs](../../src/security.rs), [db.rs](../../src/db.rs), [ui.rs](../../src/ui.rs), [r2_selftest.rs](../../src/r2_selftest.rs)"
for mapping, protocol in [
    ({requirement: R2_COORDINATOR for requirement in [
        "PRD-015", "PRD-028", "PRD-036", "PRD-037", "PRD-038", "ARCH-009", "ARCH-012", "ARCH-013",
        "SUP-028", "SUP-031", "SUP-032", "SUP-033", "SUP-034",
        "UI-001", "UI-002", "UI-003", "UI-009", "UI-017", "UI-018", "UI-019",
    ]}, R2_T01_PROTOCOL),
    ({requirement: R2_HTTP for requirement in [
        "ARCH-011", "ARCH-013", "SUP-023", "SUP-024", "SUP-025", "SUP-026", "SUP-027",
        "SEC-004", "SEC-005", "SEC-014", "NFR-011",
    ]}, R2_T02_PROTOCOL),
    ({requirement: R2_PARSER for requirement in [
        "SUP-029", "SUP-030", "SUP-031", "SEC-004", "SEC-005", "SEC-006", "SEC-007", "SEC-008", "SEC-009", "SEC-010", "SEC-014",
    ] + [f"DATA-{number:03d}" for number in range(25, 34)]
      + [f"PRICE-{number:03d}" for number in range(1, 6)]
      + [f"OPS-{number:03d}" for number in range(1, 7)]}, R2_T03_PROTOCOL),
    ({requirement: R2_SOURCES for requirement in [
        "PRD-008", "PRD-015", "PRD-031", "PRD-032", "PRD-033", "PRD-034", "DATA-038", "SUP-035",
        "SEC-001", "SEC-002", "SEC-003", "SEC-004", "SEC-005",
    ] + [f"SUP-{number:03d}" for number in range(1, 19)]}, R2_T04_PROTOCOL),
]:
    for requirement, code in mapping.items():
        entry = f"{code}; {protocol}"
        EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R2_T05_PROTOCOL = "[R2-T05 protocol](../checks/AT-R2-T05.md)"
R2_T05_COORDINATOR = "[coordinator.rs](../../src/coordinator.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)"
R2_T05_UI = "[coordinator.rs](../../src/coordinator.rs), [ui.rs](../../src/ui.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)"
for requirement, code in {
    "NUM-007": R2_T05_COORDINATOR,
    "NUM-017": "[analogs.rs](../../src/analogs.rs), [response.rs](../../src/response.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-018": "[analogs.rs](../../src/analogs.rs), " + R2_T05_COORDINATOR,
    "NUM-019": "[analogs.rs](../../src/analogs.rs), [ui.rs](../../src/ui.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-020": "[analogs.rs](../../src/analogs.rs), " + R2_T05_COORDINATOR,
    "NUM-021": "[analogs.rs](../../src/analogs.rs), [ui.rs](../../src/ui.rs), [selftest.rs](../../src/selftest.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-022": "[analogs.rs](../../src/analogs.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-023": R2_T05_COORDINATOR,
    "NUM-024": "[coordinator.rs](../../src/coordinator.rs), [response.rs](../../src/response.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-025": "[coordinator.rs](../../src/coordinator.rs), [response.rs](../../src/response.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "NUM-026": R2_T05_UI,
    "NUM-027": R2_T05_UI,
    "SUP-007": R2_T05_COORDINATOR,
    "SUP-008": "[coordinator.rs](../../src/coordinator.rs), [response.rs](../../src/response.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
    "SUP-013": R2_T05_COORDINATOR,
    "SUP-014": "[response.rs](../../src/response.rs), [r2_analogs_selftest.rs](../../src/r2_analogs_selftest.rs)",
}.items():
    entry = f"{code}; {R2_T05_PROTOCOL}"
    EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R2_T06_PROTOCOL = "[R2-T06 Autorus protocol](../checks/AT-R2-T06-AUTORUS.md)"
R2_AUTORUS = "[autorus.rs](../../src/autorus.rs), [autorus_selftest.rs](../../src/autorus_selftest.rs), [verify-autorus.py](../../scripts/verify-autorus.py), [verify-ui-input.py](../../scripts/verify-ui-input.py)"
for requirement in [
    "PRD-032", "PRD-034", "SUP-002", "SUP-006", "SUP-007", "SUP-016", "SUP-023", "SUP-024", "SUP-029", "SUP-031",
    "SEC-001", "SEC-004", "SEC-014", "DATA-025", "PRICE-001", "PRICE-005", "UI-022",
]:
    entry = f"{R2_AUTORUS}; {R2_T06_PROTOCOL}"
    EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

R2_ROSSKO = "[rossko.rs](../../src/rossko.rs), [rossko_selftest.rs](../../src/rossko_selftest.rs), [verify-rossko.py](../../scripts/verify-rossko.py)"
R2_T06_ROSSKO_PROTOCOL = "[R2-T06 Rossko protocol](../checks/AT-R2-T06-ROSSKO.md)"
for requirement in [
    "PRD-032", "PRD-034", "SUP-002", "SUP-006", "SUP-007", "SUP-008", "SUP-015", "SUP-023", "SUP-024", "SUP-029", "SUP-030", "SUP-031",
    "SEC-001", "SEC-004", "SEC-014", "DATA-025", "PRICE-001", "PRICE-005", "NUM-017", "NUM-024", "NUM-025",
]:
    entry = f"{R2_ROSSKO}; {R2_T06_ROSSKO_PROTOCOL}"
    EVIDENCE[requirement] = f"{EVIDENCE[requirement]}; {entry}" if requirement in EVIDENCE else entry

requirements = []
for path in sorted((ROOT / "docs/requirements").glob("*.md")):
    text = path.read_text(encoding="utf-8")
    for block in re.split(r"(?=^### [A-Z]+-\d{3} — )", text, flags=re.M):
        match = re.match(r"^### ([A-Z]+-\d{3}) — (.+)$", block, re.M)
        if not match:
            continue
        def field(name):
            found = re.search(rf"^\*\*{re.escape(name)}:\*\* (.+?)  $", block, re.M)
            if not found:
                raise SystemExit(f"Missing {name} in {match.group(1)}")
            return found.group(1).strip()
        requirements.append({"id": match.group(1), "title": match.group(2), "file": path.name, "source": field("Источник"), "release": field("Релиз"), "contract": field("Контракт"), "check": field("Проверка")})

tasks = {item["id"]: [] for item in requirements}
for path in sorted((ROOT / "plans").glob("RELEASE*.md")):
    text = path.read_text(encoding="utf-8")
    for block in re.split(r"(?=^### R\d+-T\d+ — )", text, flags=re.M):
        task = re.match(r"^### (R\d+-T\d+) — ", block)
        req_field = re.search(r"^\*\*Требования:\*\* (.+?)  $", block, re.M)
        if not task or not req_field:
            continue
        requirement_ids = set(re.findall(r"[A-Z]+-\d{3}", req_field.group(1)))
        for prefix, first, last in re.findall(r"([A-Z]+)-(\d{3})…(?:[A-Z]+-)?(\d{3})", req_field.group(1)):
            requirement_ids.update(f"{prefix}-{number:03d}" for number in range(int(first), int(last) + 1))
        for requirement in requirement_ids:
            if requirement in tasks:
                tasks[requirement].append(task.group(1))

lines = ["# Трассируемость требований", "", "Производная карта, сгенерированная из нормативных блоков и планов; не самостоятельный источник требований. Норма находится в связанном документе. Код и протокол указываются при наличии фактической реализации и проверки.", "", "| Requirement ID | Источник | Нормативный документ | Релиз | Контракт | AT или измерение | Задача | Код / протокол |", "|---|---|---|---|---|---|---|---|"]
for item in requirements:
    task_list = ", ".join(tasks[item["id"]]) if tasks[item["id"]] else "Назначается на D5"
    lines.append(f"| {item['id']} | {item['source']} | [requirements/{item['file']}](requirements/{item['file']}) | {item['release']} | {item['contract']} | {item['check']} | {task_list} | {EVIDENCE.get(item['id'], '—')} |")
lines += ["", "## Обратная связь AT", "", "Каждый блок AT в `acceptance/` содержит список проверяемых требований. Каждая задача релиза содержит собственные требования, AT/измерения, зависимости и критерий завершения. Проверка разрешимости ссылок выполняется `checks/check_docs.py`.", ""]
(ROOT / "docs/TRACEABILITY.md").write_text("\n".join(lines), encoding="utf-8")
print(f"Traceability: {len(requirements)} requirements; {sum(bool(value) for value in tasks.values())} assigned to tasks")
