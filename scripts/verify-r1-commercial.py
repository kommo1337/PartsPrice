from pathlib import Path
import argparse
import hashlib
import json
import shutil
import sqlite3
import subprocess
import sys
import time


ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--v1-database", type=Path, required=True)
    parser.add_argument("--v2-database", type=Path, required=True)
    parser.add_argument("--v3-database", type=Path, required=True)
    parser.add_argument("--pdf-tools", type=Path, default=ROOT / "artifacts/pdf-tools")
    parser.add_argument("--previous-exe", type=Path, default=ROOT / "artifacts/r1-t04-t07/PartsPrice.exe")
    parser.add_argument("--baseline-only", action="store_true")
    parser.add_argument("--include-ops", action="store_true")
    parser.add_argument("--expected-schema", type=int, choices=(4, 5), default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.expected_schema < 5 and not args.baseline_only:
        parser.error("--expected-schema 4 requires --baseline-only")
    if args.include_ops and args.baseline_only:
        parser.error("--include-ops requires the full R1 contour")
    exe = args.exe.resolve()
    previous_exe = args.previous_exe.resolve()
    reference = args.reference.resolve()
    output = args.output.resolve()
    sources = {
        "stock": reference,
        "v1": args.v1_database.resolve(),
        "v2": args.v2_database.resolve(),
        "v3": args.v3_database.resolve(),
    }
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    fixtures = output / "fixtures"
    fixtures.mkdir()
    stock_copy = fixtures / "sklad.db"
    before_hashes = {name: digest(path) for name, path in sources.items()}
    stock_stat = (reference.stat().st_size, reference.stat().st_mtime_ns)
    shutil.copyfile(reference, stock_copy)
    if digest(stock_copy) != before_hashes["stock"]:
        raise AssertionError("Stock fixture copy differs from reference")
    status_path = output / "runner-status.json"
    phases = {}

    def save_status(state):
        status_path.write_text(json.dumps({"status": state, "phases": phases}, ensure_ascii=False, indent=2), encoding="utf-8")

    def run(name, command, timeout=240):
        phases[name] = {"status": "RUNNING", "command": [str(value) for value in command]}
        save_status("RUNNING")
        started = time.perf_counter()
        try:
            result = subprocess.run([str(value) for value in command], capture_output=True, timeout=timeout)
            (output / f"{name}.stdout.txt").write_bytes(result.stdout)
            (output / f"{name}.stderr.txt").write_bytes(result.stderr)
            phases[name] = {
                "status": "PASS" if result.returncode == 0 else "FAIL",
                "exit_code": result.returncode,
                "elapsed_ms": round((time.perf_counter() - started) * 1000, 3),
            }
            save_status("RUNNING" if result.returncode == 0 else "FAIL")
            if result.returncode != 0:
                raise AssertionError(f"{name} failed: {result.stderr.decode('utf-8', errors='replace')}")
            return result.stdout.decode("utf-8-sig").strip()
        except Exception:
            phases.setdefault(name, {})["status"] = "FAIL"
            save_status("FAIL")
            raise

    try:
        notices_text = run("notices", [exe, "--r0-notices"], 60)
        notices = json.loads(notices_text.splitlines()[-1])
        notices_source = ROOT / "resources/NOTICES.txt"
        if notices.get("size_bytes") != notices_source.stat().st_size or notices.get("sha256") != digest(notices_source):
            raise AssertionError("Runtime notices decompression differs from source")
        commercial_text = run("commercial", [exe, "--r1-t04-t07", stock_copy, output / "commercial"], 240)
        commercial = json.loads(commercial_text.splitlines()[-1])
        if commercial.get("schema") != 4:
            raise AssertionError("Commercial self-test did not preserve its schema 4 contract")
        mvp = None
        ops = None
        client_export = None
        ui_hashes = {}
        if not args.baseline_only:
            mvp_text = run("mvp", [exe, "--r1-t08-t12", stock_copy, output / "mvp"], 240)
            mvp = json.loads(mvp_text.splitlines()[-1])
            if args.include_ops:
                ops_text = run("ops", [exe, "--r1-t13", output / "ops"], 180)
                ops = json.loads(ops_text.splitlines()[-1])
            client_text = run("client-export", [sys.executable, SCRIPTS / "verify-client-export.py", "--data", output / "mvp", "--output", output / "client-export", "--tool-dir", args.pdf_tools.resolve()], 180)
            client_export = json.loads(client_text.splitlines()[-1])["report"]
            ui_fixtures = output / "ui-fixtures"
            ui_fixtures.mkdir()
            ui_source = output / "mvp/exports/ui-with-contacts.db"
            for task in ("r1-t08", "r1-t10", "r1-t11", "r1-t12"):
                target = ui_fixtures / f"ui-{task}"
                target.mkdir()
                shutil.copyfile(ui_source, target / "partsprice.db")
                (target / "backups").mkdir()
                latest_backup = max((output / "mvp/backups").glob("partsprice-backup-*.db"), key=lambda path: path.stat().st_mtime_ns)
                shutil.copyfile(latest_backup, target / "backups" / latest_backup.name)
                ui_hashes[task] = digest(target / "partsprice.db")
            (ui_fixtures / "ui-r1-t09").mkdir()
        if args.expected_schema == 5:
            run("v4-fixture", [previous_exe, "--r1-t04-t07", stock_copy, output / "v4-source"], 240)
            live_v4 = sqlite3.connect(output / "v4-source/partsprice.db")
            v4_snapshot = output / "v4-source-snapshot.db"
            snapshot_connection = sqlite3.connect(v4_snapshot)
            live_v4.backup(snapshot_connection)
            snapshot_connection.close()
            live_v4.close()
            sources["v4"] = v4_snapshot
        storage_text = run("storage", [exe, "--r0-t03", output / "storage-selftest"], 240)
        storage = json.loads(storage_text.splitlines()[-1])
        if storage.get("schema_version") != args.expected_schema:
            raise AssertionError(f"Storage schema differs from {args.expected_schema}")
        run("unicode-path", [exe, "--r0-t07-init", output / "unicode-путь"], 60)
        run("inspect-commercial", [sys.executable, SCRIPTS / "inspect_sqlite.py", output / "commercial/partsprice.db", output / "commercial-schema.json", str(args.expected_schema)], 60)
        run("inspect-storage", [sys.executable, SCRIPTS / "inspect_sqlite.py", output / "storage-selftest/partsprice.db", output / "storage-schema.json", str(args.expected_schema)], 60)
        migration_reports = {}
        for version in range(1, args.expected_schema):
            migration_output = output / f"migration-v{version}"
            text = run(
                f"migration-v{version}",
                [sys.executable, SCRIPTS / f"verify-v{version}-migration.py", "--exe", exe, f"--v{version}-database", sources[f"v{version}"], "--expected-schema", str(args.expected_schema), "--output", migration_output],
                180,
            )
            migration_reports[str(version)] = json.loads(text.splitlines()[-1])["report"]
        local_text = run("local-regression", [sys.executable, SCRIPTS / "verify-r1-local.py", "--exe", exe, "--reference", stock_copy, "--output", output / "local-regression"], 300)
        local_report = json.loads(local_text.splitlines()[-1])["report"]
        stock_text = run("stock-regression", [sys.executable, SCRIPTS / "verify-stock.py", "--exe", exe, "--reference", stock_copy, "--output", output / "stock-regression"], 300)
        stock_report = json.loads(stock_text.splitlines()[-1])["report"]
        pdf_text = run("pdf-regression", [sys.executable, SCRIPTS / "verify-pdf.py", "--exe", exe, "--output", output / "pdf-regression", "--tool-dir", args.pdf_tools.resolve()], 300)
        pdf_report = json.loads(pdf_text.splitlines()[-1])["report"]
        after_hashes = {name: digest(path) for name, path in sources.items() if name != "v4"}
        if before_hashes != after_hashes or stock_stat != (reference.stat().st_size, reference.stat().st_mtime_ns) or digest(stock_copy) != before_hashes["stock"]:
            raise AssertionError("A source database changed during commercial verification")
        report = {
            "status": "PASS",
            "suite": "R1-T04-T07" if args.baseline_only else ("R1-T13-T14" if args.include_ops else "R1-T08-T12"),
            "expected_schema": args.expected_schema,
            "exe": str(exe),
            "exe_sha256": digest(exe),
            "commercial": commercial,
            "mvp": mvp,
            "ops": ops,
            "client_export": client_export,
            "ui_fixtures": ui_hashes,
            "v4_fixture_exe": str(previous_exe) if args.expected_schema == 5 else None,
            "v4_fixture_exe_sha256": digest(previous_exe) if args.expected_schema == 5 else None,
            "notices_runtime": notices,
            "unicode_database_path": True,
            "storage": storage,
            "migrations": migration_reports,
            "local_regression": local_report,
            "stock_regression": stock_report,
            "pdf_regression": pdf_report,
            "sources": {name: {"path": str(path), "sha256_before": before_hashes.get(name), "sha256_after": after_hashes.get(name)} for name, path in sources.items()},
            "stock_fixture": str(stock_copy),
            "source_unchanged": True,
            "ui_scenario": "NOT_RUN: USER_UI belongs to the user",
            "benchmark": "NOT_RUN: FINAL_BENCHMARK at end of development",
        }
        report_path = output / "r1-commercial-report.json"
        report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        save_status("PASS")
        print(json.dumps({"status": "PASS", "report": str(report_path)}, ensure_ascii=False))
    except Exception:
        save_status("FAIL")
        raise


if __name__ == "__main__":
    main()
