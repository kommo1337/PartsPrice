from pathlib import Path
import argparse
import hashlib
import json
import shutil
import sqlite3
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def run(exe, *arguments):
    result = subprocess.run([str(exe), *map(str, arguments)], capture_output=True, timeout=180)
    if result.returncode != 0:
        raise AssertionError(f"{arguments[0]} failed: {result.stderr.decode('utf-8', errors='replace')}")
    return json.loads(result.stdout.decode("utf-8-sig").strip())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, reference, output = args.exe.resolve(), args.reference.resolve(), args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    reference_hash = digest(reference)
    input_report = run(exe, "--r1-t01")
    stock_report = run(exe, "--r1-t03", reference, output / "search-selftest")
    empty = subprocess.run([str(exe), "--r1-t03-search", str(output / "no-snapshot"), "Toyota 17801-F0060"], capture_output=True, timeout=60)
    empty_error = empty.stderr.decode("utf-8", errors="replace")
    if empty.returncode == 0 or "STOCK_NOT_CONFIGURED" not in empty_error:
        raise AssertionError(f"Missing snapshot was reported as an empty success: {empty.stdout!r} {empty_error}")

    fallback = output / "fallback"
    fallback.mkdir()
    source = fallback / "sklad.db"
    shutil.copyfile(reference, source)
    source_hash = digest(source)
    data = fallback / "data"
    imported = run(exe, "--r0-t06", source, data)
    source.rename(fallback / "sklad-unavailable.db")
    offline = run(exe, "--r1-t03-search", data, "Toyota 17801-F0060", "AUTO")
    if offline != {"status": "PASS", "rows": 3, "groups": 1, "matched_groups": 1, "fallback": True}:
        raise AssertionError(f"Previous snapshot fallback failed: {offline}")
    connection = sqlite3.connect(f"file:{(data / 'partsprice.db').as_posix()}?mode=ro", uri=True)
    active = connection.execute("SELECT count(*) FROM stock_snapshots WHERE active=1 AND staging=0").fetchone()[0]
    requests = connection.execute("SELECT request_group_id, raw, normalized, selected_type, requested_qty FROM search_requests").fetchall()
    quick_check = connection.execute("PRAGMA quick_check").fetchone()[0]
    foreign_keys = connection.execute("PRAGMA foreign_key_check").fetchall()
    connection.close()
    if active != 1 or quick_check != "ok" or foreign_keys or len(requests) != 1:
        raise AssertionError("Fallback did not retain one consistent active snapshot and request")
    if digest(fallback / "sklad-unavailable.db") != source_hash or digest(reference) != reference_hash:
        raise AssertionError("A stock source changed during R1 checks")

    report = {
        "status": "PASS",
        "exe": str(exe),
        "exe_sha256": digest(exe),
        "reference": str(reference),
        "reference_sha256": reference_hash,
        "input": input_report,
        "stock": stock_report,
        "no_snapshot": {"status": "PASS", "error_code": "STOCK_NOT_CONFIGURED", "empty_success": False},
        "initial_import": json.loads(imported) if isinstance(imported, str) else imported,
        "fallback": offline,
        "active_snapshots": active,
        "quick_check": quick_check,
        "foreign_key_check": foreign_keys,
        "source_unchanged": True,
    }
    path = output / "r1-local-report.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
