import json
import sqlite3
import sys
from pathlib import Path

path = Path(sys.argv[1]).resolve()
output = Path(sys.argv[2])
expected_version = int(sys.argv[3]) if len(sys.argv) > 3 else 5
if expected_version not in (4, 5):
    raise SystemExit("Expected schema must be 4 or 5")
connection = sqlite3.connect(f"file:{path.as_posix()}?mode=ro", uri=True)
connection.execute("PRAGMA foreign_keys=ON")
connection.execute("PRAGMA query_only=ON")
quick_check = connection.execute("PRAGMA quick_check").fetchall()
foreign_keys = connection.execute("PRAGMA foreign_key_check").fetchall()
objects = connection.execute("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name").fetchall()
version = connection.execute("PRAGMA user_version").fetchone()[0]
connection.close()
if quick_check != [("ok",)] or foreign_keys or version != expected_version:
    raise SystemExit("The published database failed independent integrity/schema checks")
for kind, name, table, sql in objects:
    if kind == "table" and "REAL" in sql.upper():
        raise SystemExit(f"Floating-point column found in {name}")
output.write_text(json.dumps({
    "sqlite_inspection_version": sqlite3.sqlite_version,
    "user_version": version,
    "quick_check": quick_check,
    "foreign_key_check": foreign_keys,
    "tables": sum(kind == "table" and not name.startswith("sqlite_") for kind, name, table, sql in objects),
    "objects": [{"type": kind, "name": name, "table": table, "sql": sql} for kind, name, table, sql in objects],
}, ensure_ascii=False, indent=2), encoding="utf-8")
print(f"Independent SQLite inspection: {len(objects)} schema objects, quick_check=ok")
