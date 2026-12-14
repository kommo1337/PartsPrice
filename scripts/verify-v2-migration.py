from pathlib import Path
import argparse
import hashlib
import json
import sqlite3
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def counts(connection):
    return {
        table: connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
        for table in ("settings", "proposals", "proposal_versions", "proposal_groups", "proposal_lines", "export_records", "analog_links", "price_rules")
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--v2-database", type=Path, required=True)
    parser.add_argument("--expected-schema", type=int, choices=(4, 5), default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, source, output = args.exe.resolve(), args.v2_database.resolve(), args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    root = output / "v2-upgrade"
    root.mkdir(parents=True)
    source_hash = digest(source)
    connection = sqlite3.connect(f"file:{source.as_posix()}?mode=ro&immutable=1", uri=True)
    if connection.execute("PRAGMA user_version").fetchone()[0] != 2:
        raise AssertionError("Source is not schema 2")
    before = counts(connection)
    destination = sqlite3.connect(root / "partsprice.db")
    connection.backup(destination)
    destination.close()
    connection.close()
    result = subprocess.run([exe, "--r0-t07-init", root], capture_output=True, timeout=120)
    if result.returncode != 0:
        raise AssertionError(result.stderr.decode("utf-8", errors="replace"))
    connection = sqlite3.connect(root / "partsprice.db")
    version = connection.execute("PRAGMA user_version").fetchone()[0]
    after = counts(connection)
    history = [row[0] for row in connection.execute("SELECT version FROM schema_migrations ORDER BY version")]
    triggers = {row[0] for row in connection.execute("SELECT name FROM sqlite_master WHERE type='trigger'")}
    quick = connection.execute("PRAGMA quick_check").fetchone()[0]
    foreign = connection.execute("PRAGMA foreign_key_check").fetchall()
    connection.close()
    required_triggers = {"price_rules_no_overlap_update", "source_capabilities_reason_insert", "search_requests_qty_insert", "proposal_groups_qty_insert", "proposal_versions_guard_update", "proposal_lines_guard_update", "export_records_guard_update"}
    if version != args.expected_schema or before != after or not set(range(4, args.expected_schema + 1)) <= set(history) or not required_triggers <= triggers or quick != "ok" or foreign:
        raise AssertionError(f"Migration mismatch: version={version}, before={before}, after={after}, history={history}")
    backups = list((root / "backups").glob("pre-migration-v2-*.db"))
    if len(backups) != 1:
        raise AssertionError("Pre-migration v2 backup is absent")
    backup = sqlite3.connect(f"file:{backups[0].as_posix()}?mode=ro&immutable=1", uri=True)
    backup_version = backup.execute("PRAGMA user_version").fetchone()[0]
    backup_counts = counts(backup)
    backup.close()
    if backup_version != 2 or backup_counts != before or digest(source) != source_hash:
        raise AssertionError("Backup or source preservation failed")
    report = {
        "status": "PASS", "schema_before": 2, "schema_after": version,
        "counts": after, "migration_history": history,
        "pre_migration_backup_schema": backup_version,
        "quick_check": quick, "foreign_key_check": foreign,
        "source_unchanged": True, "source_sha256": source_hash, "exe_sha256": digest(exe),
    }
    path = output / f"migration-v2-v{args.expected_schema}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
