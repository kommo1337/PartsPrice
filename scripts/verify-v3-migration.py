from pathlib import Path
import argparse
import hashlib
import json
import sqlite3
import subprocess


TABLES = ("settings", "proposals", "proposal_versions", "proposal_groups", "proposal_lines", "export_records", "analog_links", "price_rules")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def counts(connection):
    return {table: connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0] for table in TABLES}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--v3-database", type=Path, required=True)
    parser.add_argument("--expected-schema", type=int, choices=(4, 5), default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, source, output = args.exe.resolve(), args.v3_database.resolve(), args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite migration evidence: {output}")
    root = output / "v3-upgrade"
    root.mkdir(parents=True)
    source_hash = digest(source)
    connection = sqlite3.connect(f"file:{source.as_posix()}?mode=ro&immutable=1", uri=True)
    if connection.execute("PRAGMA user_version").fetchone()[0] != 3:
        raise AssertionError("Source is not schema 3")
    destination = sqlite3.connect(root / "partsprice.db")
    connection.backup(destination)
    destination.close()
    connection.close()

    connection = sqlite3.connect(root / "partsprice.db")
    connection.execute("PRAGMA foreign_keys=ON")
    proposal = bytes([101]) * 16
    version = bytes([102]) * 16
    group = bytes([103]) * 16
    request_group = bytes([104]) * 16
    line = bytes([105]) * 16
    analog = bytes([106]) * 16
    connection.execute("INSERT INTO proposals(id, proposal_number, active_version_id, state, created_utc, updated_utc) VALUES(?, 'V3-COMMERCIAL-FIXTURE', NULL, 'DRAFT', 1, 1)", (proposal,))
    connection.execute("INSERT INTO proposal_versions(id, proposal_id, version_number, issued_utc, commercial_snapshot_json) VALUES(?, ?, 1, NULL, '{\"legacy\":true}')", (version, proposal))
    connection.execute("INSERT INTO proposal_groups(id, version_id, request_group_id, raw, normalized, requested_qty, stock_flag) VALUES(?, ?, ?, 'A', 'a', 1, 0)", (group, version, request_group))
    columns = (
        "id", "group_id", "is_primary", "is_alternative", "requested_qty", "offered_qty", "order_qty",
        "order_unit", "package_item_qty", "price_kop", "total_kop", "currency", "price_basis", "price_origin",
        "delivery_unit", "delivery_min", "delivery_max", "delivery_raw", "incomplete", "search_id",
        "request_group_id", "source_id", "source_type", "supplier", "warehouse", "supplier_offer_id",
        "external_url", "warehouse_id", "requested_raw", "requested_normalized", "requested_type",
        "search_mode", "brand", "offered_raw", "offered_normalized", "name", "match_type",
        "availability_status", "exact_qty", "lower_bound_qty", "availability_raw", "minimum_order_qty",
        "order_step_qty", "step_semantics", "maximum_qty", "observed_utc", "expires_utc", "observed_raw",
        "provenance", "analog_provenance", "missing_fields_json", "diagnostic", "purchase_snapshot_json",
        "rule_snapshot_json",
    )
    values = (
        line, group, 0, 1, 1, 1, 0, "ITEM", 1, 123, 0, "RUB", "PER_UNIT", "MANUAL",
        "UNKNOWN", None, None, None, 0, None, request_group, None, "MANUAL", "Legacy supplier", None,
        "LEGACY-OFFER", None, None, "A", "a", "AUTO", "MANUAL", None, "A", "a", "Legacy line", "EXACT",
        "UNKNOWN", None, None, None, 1, 1, "DEFAULT", None, 1, None, None, "MANUAL", None, "[]", None,
        '{"purchase_kop":100}', '{}',
    )
    placeholders = ",".join("?" for _ in columns)
    connection.execute(f"INSERT INTO proposal_lines({','.join(columns)}) VALUES({placeholders})", values)
    connection.execute("INSERT INTO analog_links(id, source_raw, source_normalized, source_number_type, source_brand, target_raw, target_normalized, target_number_type, target_brand, direction, relation_type, source_id, relation_id, observed_utc, reversible, provenance, basis) VALUES(?, 'A', 'a', 'OEM', NULL, 'B', 'b', 'OEM', NULL, 'FROM_TO', 'UNKNOWN', NULL, NULL, 1, 0, 'OPERATOR', 'legacy basis')", (analog,))
    if connection.execute("SELECT count(*) FROM price_rules").fetchone()[0] == 0:
        connection.execute("INSERT INTO price_rules(id, level, from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop) VALUES(?, 'GLOBAL', 0, 100, 0, 0, 0, 1)", (bytes([107]) * 16,))
    connection.commit()
    before = counts(connection)
    snapshot_before = connection.execute("SELECT commercial_snapshot_json FROM proposal_versions WHERE id=?", (version,)).fetchone()[0]
    rule_before = connection.execute("SELECT from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop FROM price_rules ORDER BY from_kop").fetchall()
    connection.close()

    result = subprocess.run([exe, "--r0-t07-init", root], capture_output=True, timeout=120)
    if result.returncode != 0:
        raise AssertionError(result.stderr.decode("utf-8", errors="replace"))
    connection = sqlite3.connect(root / "partsprice.db")
    schema = connection.execute("PRAGMA user_version").fetchone()[0]
    after = counts(connection)
    history = [row[0] for row in connection.execute("SELECT version FROM schema_migrations ORDER BY version")]
    migrated_line = connection.execute("SELECT price_kop, supplier_offer_id, offered_type, duplicate_count, duplicate_conflict, actual_items, quantity_confirmed, partial_confirmed FROM proposal_lines WHERE id=?", (line,)).fetchone()
    derived_version = connection.execute("SELECT group_count, selected_groups, total_kop, incomplete_warning FROM proposal_versions WHERE id=?", (version,)).fetchone()
    analog_version = connection.execute("SELECT normalization_version FROM analog_links WHERE id=?", (analog,)).fetchone()[0]
    rule_after = connection.execute("SELECT from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop FROM price_rules ORDER BY from_kop").fetchall()
    snapshot_after = connection.execute("SELECT commercial_snapshot_json FROM proposal_versions WHERE id=?", (version,)).fetchone()[0]
    foreign_targets = {row[2] for row in connection.execute("PRAGMA foreign_key_list(supplier_order_lines)")}
    quick = connection.execute("PRAGMA quick_check").fetchone()[0]
    foreign = connection.execute("PRAGMA foreign_key_check").fetchall()
    connection.close()
    expected_line = (123, "LEGACY-OFFER", None, 1, 0, 0, 0, 0)
    if schema != args.expected_schema or before != after or not set(range(4, args.expected_schema + 1)) <= set(history) or migrated_line != expected_line or derived_version[:3] != (1, 0, 0) or not derived_version[3] or analog_version != "parts-number-v1" or rule_before != rule_after or snapshot_before != snapshot_after or "proposal_lines" not in foreign_targets or any(target.endswith("_v3") for target in foreign_targets) or quick != "ok" or foreign:
        raise AssertionError(f"v3 migration mismatch: schema={schema}, before={before}, after={after}, line={migrated_line}, targets={foreign_targets}, fk={foreign}")
    backups = list((root / "backups").glob("pre-migration-v3-*.db"))
    if len(backups) != 1:
        raise AssertionError("Pre-migration v3 backup is absent")
    backup = sqlite3.connect(f"file:{backups[0].as_posix()}?mode=ro&immutable=1", uri=True)
    backup_version = backup.execute("PRAGMA user_version").fetchone()[0]
    backup_counts = counts(backup)
    backup.close()
    if backup_version != 3 or backup_counts != before or digest(source) != source_hash:
        raise AssertionError("v3 backup/source preservation failed")
    report = {
        "status": "PASS", "schema_before": 3, "schema_after": schema,
        "counts": after, "migration_history": history, "legacy_line": migrated_line,
        "derived_version": derived_version,
        "analog_normalization_version": analog_version, "price_rules_preserved": True,
        "commercial_snapshot_preserved": True, "foreign_targets": sorted(foreign_targets),
        "pre_migration_backup_schema": backup_version, "quick_check": quick,
        "foreign_key_check": foreign, "source_unchanged": True,
        "source_sha256": source_hash, "exe_sha256": digest(exe),
    }
    path = output / f"migration-v3-v{args.expected_schema}.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
