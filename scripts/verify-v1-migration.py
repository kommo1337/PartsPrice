from pathlib import Path
import argparse
import hashlib
import json
import sqlite3
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--v1-database", type=Path, required=True)
    parser.add_argument("--expected-schema", type=int, choices=(4, 5), default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, source, output = args.exe.resolve(), args.v1_database.resolve(), args.output.resolve()
    require(not output.exists(), f"Refusing to overwrite migration evidence: {output}")
    root = output / "v1-upgrade"
    root.mkdir(parents=True)
    source_hash = digest(source)
    connection = sqlite3.connect(f"file:{source.as_posix()}?mode=ro&immutable=1", uri=True)
    require(connection.execute("PRAGMA user_version").fetchone()[0] == 1, "Source is not schema version 1")
    settings_before = connection.execute("SELECT count(*) FROM settings").fetchone()[0]
    destination = sqlite3.connect(root / "partsprice.db")
    connection.backup(destination)
    destination.close()
    connection.close()
    result = subprocess.run([exe, "--r0-t07-init", root], capture_output=True, timeout=120)
    require(result.returncode == 0, f"Migration failed: {result.stderr.decode('utf-8', errors='replace')}")
    connection = sqlite3.connect(root / "partsprice.db")
    require(connection.execute("PRAGMA user_version").fetchone()[0] == args.expected_schema, "Migration schema differs from expected")
    require(connection.execute("SELECT count(*) FROM settings").fetchone()[0] == settings_before, "Settings were lost")
    expected_history = list(range(1, args.expected_schema + 1))
    placeholders = ",".join("?" for _ in expected_history)
    require(connection.execute(f"SELECT count(*) FROM schema_migrations WHERE version IN ({placeholders})", expected_history).fetchone()[0] == len(expected_history), "Migration history is incomplete")
    item_columns = {row[1] for row in connection.execute("PRAGMA table_info(stock_items)")}
    number_columns = {row[1] for row in connection.execute("PRAGMA table_info(stock_numbers)")}
    require({"source_item_id", "brand", "metadata_json"} <= item_columns, "Stock item migration columns are absent")
    require("source_number_id" in number_columns, "Stock number migration column is absent")
    if args.expected_schema >= 5:
        require(connection.execute("SELECT count(*) FROM sqlite_master WHERE type='index' AND name='proposal_history_supplier'").fetchone()[0] == 1, "Supplier history index is absent")
    require(connection.execute("PRAGMA quick_check").fetchone()[0] == "ok", "Migrated database quick_check failed")
    require(connection.execute("PRAGMA foreign_key_check").fetchall() == [], "Migrated database FK check failed")
    connection.close()
    backups = list((root / "backups").glob("pre-migration-v1-*.db"))
    require(len(backups) == 1, f"Expected one pre-migration v1 backup, got {len(backups)}")
    backup = sqlite3.connect(f"file:{backups[0].as_posix()}?mode=ro&immutable=1", uri=True)
    require(backup.execute("PRAGMA user_version").fetchone()[0] == 1, "Pre-migration backup is not schema 1")
    require(backup.execute("SELECT count(*) FROM settings").fetchone()[0] == settings_before, "Pre-migration backup lost settings")
    backup.close()
    require(digest(source) == source_hash, "Original v1 database changed")
    report = {
        "status": "PASS", "source": str(source), "source_sha256": source_hash,
        "settings_preserved": settings_before, "schema_before": 1, "schema_after": args.expected_schema,
        "migration_history": expected_history, "pre_migration_backup": str(backups[0]),
        "pre_migration_backup_schema": 1, "quick_check": "ok", "foreign_key_check": [],
        "source_unchanged": True, "exe_sha256": digest(exe),
    }
    path = output / f"migration-v1-v{args.expected_schema}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
