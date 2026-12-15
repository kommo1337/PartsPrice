from pathlib import Path
from collections import Counter, defaultdict
import hashlib
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
errors = []
notes = []

def error(message):
    errors.append(message)

def read(relative):
    return (ROOT / relative).read_text(encoding="utf-8")

def expand_numbered(text, prefix, digits):
    values = set(re.findall(rf"(?<![A-Z0-9-]){prefix}-(\d{{{digits}}})(?!\d)", text))
    for first, last in re.findall(rf"{prefix}-(\d{{{digits}}})…(?:{prefix}-)?(\d{{{digits}}})", text):
        values.update(f"{number:0{digits}d}" for number in range(int(first), int(last) + 1))
    return values

PREFIXES = "PRD|ARCH|DATA|STOCK|NUM|SUP|PRICE|PROP|ORD|UI|SEC|OPS|NFR"
REQ_RE = re.compile(rf"^### ((?:{PREFIXES})-\d{{3}}) — (.+)$", re.M)
AT_RE = re.compile(r"^### (AT-\d{2}) — (.+)$", re.M)
TASK_RE = re.compile(r"^### (R\d+-T\d+) — (.+)$", re.M)

expected = [
    "AGENTS.md", "STATE.md", "README.md", "docs/INDEX.md", "docs/GOVERNANCE.md", "docs/GLOSSARY.md", "docs/MIGRATION_REPORT.md", "docs/TRACEABILITY.md",
    "docs/requirements/PRODUCT.md", "docs/requirements/ARCHITECTURE.md", "docs/requirements/DATA_MODEL.md", "docs/requirements/LOCAL_STOCK.md", "docs/requirements/NUMBERS_AND_ANALOGS.md", "docs/requirements/SUPPLIERS.md", "docs/requirements/PRICING.md", "docs/requirements/PROPOSALS.md", "docs/requirements/ORDERS.md", "docs/requirements/UI_UX.md", "docs/requirements/SECURITY.md", "docs/requirements/RELIABILITY.md", "docs/requirements/NONFUNCTIONAL.md",
    "docs/contracts/sklad-dat-v1.md", "docs/contracts/sklad-sqlite-v1.md", "docs/contracts/sqlite-schema.md", "docs/contracts/proposal-states.md", "docs/contracts/order-states.md", "docs/contracts/supplier-capabilities.md",
    "docs/acceptance/WORKFLOW.md", "docs/acceptance/AT-LOCAL.md", "docs/acceptance/AT-NETWORK.md", "docs/acceptance/AT-COMMERCIAL.md", "docs/acceptance/AT-ORDERS.md", "docs/acceptance/AT-PERFORMANCE.md",
    "docs/adr/0001-rust-native-win32.md", "docs/adr/0002-sqlite-for-application-data.md", "docs/adr/0003-independent-read-only-stock-reader.md", "docs/adr/0004-safe-order-submission.md", "docs/suppliers/TEMPLATE.md",
    "plans/ROADMAP.md", "plans/RELEASE_0.md", "plans/RELEASE_1.md", "plans/RELEASE_2.md", "plans/RELEASE_3.md", "plans/RELEASE_4_BACKLOG.md", "checks/DOCUMENTATION_CHECKS.md", "archive/TZ_v0.3.md",
]
for relative in expected:
    if not (ROOT / relative).is_file():
        error(f"missing required file: {relative}")
if errors:
    print("\n".join(errors))
    raise SystemExit(1)

workflow_text = read("docs/acceptance/WORKFLOW.md")
for required in [
    "`AUTO`", "`USER_UI`", "`FINAL_BENCHMARK`", "development-flow-1.0",
    "ровно один объединённый `USER_UI`", "после полной реализации задачи",
    "не запускает сценарную UI-автоматизацию", "не выше `IMPLEMENTED`",
]:
    if required not in workflow_text:
        error(f"acceptance workflow invariant missing: {required}")

for forbidden in ["src", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]:
    if (ROOT / forbidden).exists():
        error(f"application implementation artifact exists in documentation baseline: {forbidden}")

requirements = {}
req_blocks = {}
for path in sorted((ROOT / "docs/requirements").glob("*.md")):
    text = path.read_text(encoding="utf-8")
    matches = list(REQ_RE.finditer(text))
    for index, match in enumerate(matches):
        rid = match.group(1)
        block = text[match.start():matches[index + 1].start() if index + 1 < len(matches) else len(text)]
        if rid in requirements:
            error(f"duplicate requirement ID: {rid}")
        requirements[rid] = path
        req_blocks[rid] = block
        for field in ["Статус", "Источник", "Релиз", "Контракт", "Проверка", "Связи"]:
            if not re.search(rf"^\*\*{field}:\*\* \S.*? *$", block, re.M):
                error(f"{rid}: missing/empty field {field}")
        status = re.search(r"^\*\*Статус:\*\* (\S+) *$", block, re.M)
        if status and status.group(1) not in {"PROPOSED", "ACCEPTED", "DEPRECATED"}:
            error(f"{rid}: invalid status {status.group(1)}")
        check = re.search(r"^\*\*Проверка:\*\* (.+?) *$", block, re.M)
        if check and check.group(1).strip() in {"—", "-"}:
            error(f"{rid}: no AT or measurement")
        if status and status.group(1) == "ACCEPTED":
            source = re.search(r"^\*\*Источник:\*\* (.+?) *$", block, re.M)
            if not source or "ТЗ v0.3" not in source.group(1):
                error(f"{rid}: accepted requirement lacks source")
            if re.search(r"\b(?:TODO|TBD|FIXME)\b|\?\s*(?:нет|$)", block, re.I):
                error(f"{rid}: unfinished marker")
        for contract in re.findall(r"`((?:contracts|suppliers)/[^`]+\.md)`", block):
            if not (ROOT / "docs" / contract).is_file():
                error(f"{rid}: missing contract {contract}")
notes.append(f"requirements: {len(requirements)}")
req_ats = {}
for rid, block in req_blocks.items():
    check = re.search(r"^\*\*Проверка:\*\* (.+?) *$", block, re.M)
    req_ats[rid] = {f"AT-{value}" for value in expand_numbered(check.group(1), "AT", 2)} if check else set()

ats = {}
at_blocks = {}
for path in sorted((ROOT / "docs/acceptance").glob("*.md")):
    text = path.read_text(encoding="utf-8")
    matches = list(AT_RE.finditer(text))
    for index, match in enumerate(matches):
        at = match.group(1)
        block = text[match.start():matches[index + 1].start() if index + 1 < len(matches) else len(text)]
        if at in ats:
            error(f"duplicate defining AT heading: {at}")
        ats[at] = path
        at_blocks[at] = block
        for field in ["Релиз", "Проверяемые требования", "Источник", "Предусловия и тестовые данные", "Шаги", "Ожидаемый результат", "Измерения", "Критерий неприменимости"]:
            if not re.search(rf"^\*\*{re.escape(field)}:\*\* \S.*? *$", block, re.M):
                error(f"{at}: missing/empty field {field}")
expected_ats = {f"AT-{number:02d}" for number in range(1, 76)}
if set(ats) != expected_ats:
    error(f"AT set mismatch: missing={sorted(expected_ats-set(ats))}, extra={sorted(set(ats)-expected_ats)}")
notes.append(f"acceptance tests: {len(ats)}")

source = read("archive/TZ_v0.3.md")
source_ats = {}
for match in re.finditer(r"^\| \*\*AT-(\d{2})\*\* \| ([^|]+?) \| ([^|]+?) \| ([^|]+?) \|\s*$", source, re.M):
    source_ats[f"AT-{match.group(1)}"] = tuple(value.strip() for value in match.groups()[1:])
if set(source_ats) != expected_ats:
    error("archive AT-01…AT-75 table mismatch")
APPROVED_AT_OVERRIDES = {
    ("AT-09", "Шаги"): "Зафиксировать SHA-256, identity, атрибуты и время эталонного `sklad.db`; выполнить чтение, поиск, PDF, заказ и «Получен»; во время чтения атомарно заменить файл копией",
    ("AT-10", "Шаги"): "Прочитать эталонный `sklad.db` с тремя EF-миграциями, позициями, несколькими номерами и журналом приходов; отдельно подать копии с неизвестной миграцией, повреждённой схемой и битой ссылкой",
    ("AT-10", "Ожидаемый результат"): "Точная схема и миграции подтверждены; `quick_check` и `foreign_key_check` пройдены; эталонные позиции/номера/остатки совпадают; неизвестная версия или ссылка отклоняет новый снимок",
    ("AT-11", "Шаги"): "Подать повреждённый SQLite header, неизвестную миграцию, отсутствующую таблицу/столбец, битую FK-ссылку, неизвестный enum, неположительное/переполняющее количество и файл 128 МиБ+1",
    ("AT-14", "Шаги"): "Использовать позицию с несколькими номерами и операциями прихода, затем журнал с неположительным количеством и неизвестным типом операции",
    ("AT-14", "Ожидаемый результат"): "Остаток вычислен один раз в порядке `Operations.Id` и не умножается на номера; невалидный журнал отклоняет новый снимок; ничего не записывается в исходный файл",
    ("AT-15", "Шаги"): "Удалить или сделать недоступным `sklad.db` при наличии и отсутствии прежнего снимка",
    ("AT-58", "Ожидаемый результат"): "Создаётся событие с правильным источником; `sklad.db` не меняется; UI требует отдельного складского оформления прихода",
    ("AT-67", "Ожидаемый результат"): "Exe ≤3 МиБ; только системные DLL; отсутствуют обязательные внешние ресурсы; превышение без новой согласованной версии блокирует этап",
}

for at, (release, steps, expected_result) in source_ats.items():
    if at not in at_blocks:
        continue
    block = at_blocks[at]
    for label, value in [("Релиз", release), ("Шаги", steps), ("Ожидаемый результат", expected_result)]:
        field = re.search(rf"^\*\*{label}:\*\* (.+?) *$", block, re.M)
        expected_value = APPROVED_AT_OVERRIDES.get((at, label), value)
        if not field or field.group(1).strip() != expected_value:
            error(f"{at}: {label} differs from archive or approved stock-sqlite-1.0 override")

all_tasks = {}
task_reqs = {}
task_ats = {}
for path in sorted((ROOT / "plans").glob("RELEASE*.md")):
    text = path.read_text(encoding="utf-8")
    matches = list(TASK_RE.finditer(text))
    for index, match in enumerate(matches):
        task = match.group(1)
        block = text[match.start():matches[index + 1].start() if index + 1 < len(matches) else len(text)]
        if task in all_tasks:
            error(f"duplicate task ID: {task}")
        all_tasks[task] = path
        for field in ["Статус", "Зависимости", "Читаемые документы", "Требования", "Объём", "Вне объёма", "Ожидаемые результаты", "AT и измерения", "Критерий завершения", "Обновить"]:
            if not re.search(rf"^\*\*{field}:\*\* \S.*? *$", block, re.M):
                error(f"{task}: missing/empty field {field}")
        req_field = re.search(r"^\*\*Требования:\*\* (.+?) *$", block, re.M)
        at_field = re.search(r"^\*\*AT и измерения:\*\* (.+?) *$", block, re.M)
        req_ids = set(re.findall(rf"(?:{PREFIXES})-\d{{3}}", req_field.group(1))) if req_field else set()
        for prefix, first, last in re.findall(rf"({PREFIXES})-(\d{{3}})…(?:(?:{PREFIXES})-)?(\d{{3}})", req_field.group(1) if req_field else ""):
            req_ids.update(f"{prefix}-{number:03d}" for number in range(int(first), int(last) + 1))
        task_reqs[task] = req_ids
        task_ats[task] = {f"AT-{value}" for value in expand_numbered(at_field.group(1), "AT", 2)} if at_field else set()
        if not req_ids:
            error(f"{task}: no requirements")
        if not task_ats[task] and (not at_field or not re.search(r"измерени|NFR", at_field.group(1), re.I)):
            error(f"{task}: no AT or measurement")
notes.append(f"implementation tasks: {len(all_tasks)}")

# Resolve IDs in active documents. Ranges are expanded before endpoint validation.
active_files = [path for path in ROOT.rglob("*.md") if "archive" not in path.parts]
for path in active_files:
    relative = path.relative_to(ROOT).as_posix()
    text = path.read_text(encoding="utf-8")
    for rid in re.findall(rf"(?:{PREFIXES})-\d{{3}}", text):
        if rid not in requirements:
            error(f"{relative}: unknown requirement reference {rid}")
    for at in re.findall(r"AT-\d{2}", text):
        if at not in ats:
            error(f"{relative}: unknown AT reference {at}")
    for task in re.findall(r"R\d+-T\d+", text):
        if task not in all_tasks:
            error(f"{relative}: unknown task reference {task}")

for task, ids in task_reqs.items():
    for rid in ids:
        if rid not in requirements:
            error(f"{task}: unknown requirement {rid}")
    for at in task_ats[task]:
        if at not in ats:
            error(f"{task}: unknown AT {at}")
assigned = set().union(*task_reqs.values()) if task_reqs else set()
for rid in requirements:
    if rid not in assigned:
        error(f"{rid}: no implementation task")
for at, block in at_blocks.items():
    field = re.search(r"^\*\*Проверяемые требования:\*\* (.+?) *$", block, re.M)
    ids = set(re.findall(rf"(?:{PREFIXES})-\d{{3}}", field.group(1))) if field else set()
    if not ids:
        error(f"{at}: no checked requirements")
    for rid in ids:
        if rid not in requirements:
            error(f"{at}: unknown requirement {rid}")
        elif at not in req_ats[rid]:
            error(f"{at}: reverse reference absent in {rid}")

for path in [ROOT / "STATE.md", *sorted((ROOT / "plans").glob("*.md")), *sorted((ROOT / "docs/adr").glob("*.md"))]:
    if REQ_RE.search(path.read_text(encoding="utf-8")):
        error(f"normative requirement block outside requirements: {path.relative_to(ROOT)}")

# Markdown relative links and table shape.
for path in active_files:
    relative = path.relative_to(ROOT).as_posix()
    text = path.read_text(encoding="utf-8")
    for target in re.findall(r"\[[^\]]*\]\(([^)]+)\)", text):
        target = target.split("#", 1)[0]
        if not target or re.match(r"[a-z]+://", target):
            continue
        if not (path.parent / target).resolve().exists():
            error(f"{relative}: broken Markdown link {target}")
    table = []
    for line_number, line in enumerate(text.splitlines() + [""], 1):
        if line.startswith("|") and line.endswith("|"):
            table.append((line_number, line.count("|") - len(re.findall(r"\\\|", line))))
        else:
            if table:
                counts = {count for _, count in table}
                if len(table) < 2 or len(counts) != 1 or not re.match(r"^\|(?:\s*:?-+:?\s*\|)+$", table[1][0] and text.splitlines()[table[1][0]-1]):
                    error(f"{relative}: malformed table at line {table[0][0]}")
                table = []

# Source point coverage, including dotted ranges in normative sources/migration map.
def expand_source_points(text):
    points = set(re.findall(r"(?<!\d)(\d+\.\d+(?:\.\d+)?)(?!\d)", text))
    for first, last in re.findall(r"(\d+\.\d+(?:\.\d+)?)–(\d+\.\d+(?:\.\d+)?)", text):
        a, b = first.split("."), last.split(".")
        if len(a) == len(b) and a[:-1] == b[:-1]:
            points.update(".".join(a[:-1] + [str(number)]) for number in range(int(a[-1]), int(b[-1]) + 1))
    return points
covered = expand_source_points(" ".join(req_blocks.values()) + read("docs/MIGRATION_REPORT.md"))
source_points = set(re.findall(r"^(\d+\.\d+(?:\.\d+)?)\.", source, re.M))
for point in sorted(source_points - covered):
    error(f"source point has no migration/requirement reference: {point}")
notes.append(f"source numbered points covered: {len(source_points & covered)}/{len(source_points)}")

migration = read("docs/MIGRATION_REPORT.md")
hash_match = re.search(r"^\*\*SHA-256:\*\* `([0-9a-f]{64})`", migration, re.M)
if not hash_match:
    error("migration report lacks source SHA-256")
else:
    actual = hashlib.sha256((ROOT / "archive/TZ_v0.3.md").read_bytes()).hexdigest()
    if actual != hash_match.group(1):
        error(f"archive SHA-256 mismatch: {actual}")

# The active stock contour must retain explicit independence and must not introduce legacy formats/IDs.
active_text = "\n".join(path.read_text(encoding="utf-8") for path in active_files)
for forbidden in ["parts_number_v1", "normalize-number-v1", "legacy-normalizer"]:
    if forbidden in active_text:
        error(f"legacy normalization identifier: {forbidden}")
if re.search(r"\]\([^)]*\.csv(?:[)#]|$)", active_text, re.I):
    error("CSV file link in active stock contour")
stock_text = read("docs/requirements/LOCAL_STOCK.md")
for required in ["Промежуточный CSV", "не зависит от иной складской программы", "parts-number-v1"]:
    if required not in stock_text and required != "parts-number-v1":
        error(f"stock independence invariant missing: {required}")
if "**Состояние:** VERIFIED" not in read("docs/contracts/sklad-sqlite-v1.md"):
    error("Verified SQLite stock contract is missing")
for path in (ROOT / "docs/requirements").glob("*.md"):
    if "contracts/sklad-dat-v1.md" in path.read_text(encoding="utf-8"):
        error(f"Superseded stock contract remains active: {path.name}")
if "parts-number-v1" not in read("docs/requirements/NUMBERS_AND_ANALOGS.md"):
    error("parts-number-v1 missing")

# NFR measurements use the document-wide stand and have explicit measurements/AT.
nfr_text = read("docs/requirements/NONFUNCTIONAL.md")
if "NFR-015…NFR-019" not in nfr_text:
    error("NFR stand reference missing")
for rid, block in req_blocks.items():
    if rid.startswith("NFR-"):
        field = re.search(r"^\*\*Проверка:\*\* (.+?) *$", block, re.M)
        if not field or not re.search(r"AT-|измерени|p95|private bytes|паспорт|ревью", field.group(1), re.I):
            error(f"{rid}: missing measurement")

trace = read("docs/TRACEABILITY.md")
if "Назначается на D5" in trace:
    error("traceability has unassigned requirements")
trace_ids = re.findall(rf"^\| ((?:{PREFIXES})-\d{{3}}) \|", trace, re.M)
if Counter(trace_ids) != Counter(requirements.keys()):
    error("traceability requirement set differs from normative documents")

for scenario in ["Чтение склада", "Ручная цена склада", "Повторная отправка заказа", "Подключение поставщика", "Изменение лимита памяти"]:
    if scenario not in read("checks/DOCUMENTATION_CHECKS.md"):
        error(f"documentation scenario missing: {scenario}")

print("\n".join(notes))
if errors:
    print(f"FAILED: {len(errors)} error(s)")
    print("\n".join(f"- {message}" for message in errors))
    raise SystemExit(1)
print("OK: documentation structural checks passed")
