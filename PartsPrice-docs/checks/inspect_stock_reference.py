import hashlib
import json
from pathlib import Path
import sqlite3

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "sklad.db"
OUTPUT = ROOT / "checks/evidence/R0-T06/sklad-db-inspection.json"

data = SOURCE.read_bytes()
stat = SOURCE.stat()
connection = sqlite3.connect(
    f"file:{SOURCE.resolve().as_posix()}?mode=ro&immutable=1", uri=True
)
connection.row_factory = sqlite3.Row

def rows(sql):
    return [dict(row) for row in connection.execute(sql)]

report = {
    "source": "PartsPrice-docs/sklad.db",
    "size_bytes": len(data),
    "sha256": hashlib.sha256(data).hexdigest().upper(),
    "last_write_time_ns": stat.st_mtime_ns,
    "access": "SQLite URI mode=ro&immutable=1",
    "sqlite_inspection_version": sqlite3.sqlite_version,
    "quick_check": [row[0] for row in connection.execute("PRAGMA quick_check")],
    "foreign_key_check": rows("PRAGMA foreign_key_check"),
    "journal_mode": connection.execute("PRAGMA journal_mode").fetchone()[0],
    "user_version": connection.execute("PRAGMA user_version").fetchone()[0],
    "application_id": connection.execute("PRAGMA application_id").fetchone()[0],
    "migrations": rows("SELECT * FROM __EFMigrationsHistory ORDER BY MigrationId"),
    "schema": rows("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name"),
    "counts": {
        table: connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
        for table in ("Items", "PartNumbers", "Operations")
    },
    "number_types": rows("SELECT NumberType, count(*) AS count FROM PartNumbers GROUP BY NumberType ORDER BY NumberType"),
    "operation_types": rows("SELECT OperationType, Quantity, count(*) AS count FROM Operations GROUP BY OperationType, Quantity ORDER BY OperationType, Quantity"),
    "units": rows("SELECT Unit, count(*) AS count FROM Items GROUP BY Unit ORDER BY Unit"),
    "items": rows("SELECT * FROM Items ORDER BY Id"),
    "part_numbers": rows("SELECT * FROM PartNumbers ORDER BY Id"),
    "operations": rows("SELECT * FROM Operations ORDER BY Id"),
}
expected_quantities = {
    "OFL0011": 3,
    "JL19-0": 5,
    "OM37910": 10,
    "KLF1256": 0,
    "FL1233": 0,
    "FL79821": 3,
    "MA4770": 2,
}
item_codes = {item["Id"]: item["Code"] for item in report["items"]}
balances = {code: 0 for code in item_codes.values()}
operation_counts = {code: 0 for code in item_codes.values()}
for operation in report["operations"]:
    code = item_codes.get(operation["ItemId"])
    if code is None:
        continue
    operation_counts[code] += 1
    if operation["OperationType"] == "Приход" and operation["Quantity"] > 0:
        balances[code] += operation["Quantity"]
    else:
        balances[code] = None
report["expected_stock"] = [
    {
        "Code": item["Code"],
        "Name": item["Name"],
        "operations": operation_counts[item["Code"]],
        "available_qty": balances[item["Code"]],
    }
    for item in report["items"]
]
report["normalized_examples"] = {
    raw: raw.replace(" ", "").replace("-", "").lower()
    for raw in ("JDJA-8ADFF", "Toyota 17801-25020", "A 266 094 00 04")
}
report["reference_assertions"] = {
    "source_sha256": report["sha256"] == "DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5",
    "quick_check": report["quick_check"] == ["ok"],
    "foreign_keys": report["foreign_key_check"] == [],
    "migrations": [row["MigrationId"] for row in report["migrations"]] == [
        "20261101110457_InitialCreate",
        "20261101122728_AddPhysicalParameters",
        "20261101161028_OptimizeSearchIndexes",
    ],
    "counts": report["counts"] == {"Items": 7, "PartNumbers": 43, "Operations": 7},
    "operation_types": {row["OperationType"] for row in report["operations"]} == {"Приход"},
    "number_types": {row["NumberType"] for row in report["part_numbers"]} == {"OEM", "Аналог"},
    "units": {item["Unit"] for item in report["items"]} == {"Шт"},
    "expected_quantities": balances == expected_quantities,
    "unique_codes": len({item["Code"] for item in report["items"]}) == len(report["items"]),
}
connection.close()
if hashlib.sha256(SOURCE.read_bytes()).hexdigest().upper() != report["sha256"]:
    raise SystemExit("The reference database changed during inspection")
OUTPUT.parent.mkdir(parents=True, exist_ok=True)
OUTPUT.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
print(f"Wrote {OUTPUT}")
failed = [name for name, passed in report["reference_assertions"].items() if not passed]
if failed:
    raise SystemExit(f"Reference assertions failed: {', '.join(failed)}")
print("All stock reference assertions passed")
