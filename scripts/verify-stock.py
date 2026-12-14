from pathlib import Path
import argparse
import ctypes
import hashlib
import json
import shutil
import sqlite3
import subprocess
import time

EXPECTED_HASH = "DAE343B010AAF9312ABE20EF4F3CBFFE97C1AA38999584278FCE6E48878CC9F5"
EXPECTED_QUANTITIES = {"OFL0011": 3, "JL19-0": 5, "OM37910": 10, "KLF1256": 0, "FL1233": 0, "FL79821": 3, "MA4770": 2}


class MemoryCounters(ctypes.Structure):
    _fields_ = [("cb", ctypes.c_uint32), ("PageFaultCount", ctypes.c_uint32)] + [(name, ctypes.c_size_t) for name in [
        "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
        "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage",
    ]]


def run(command, timeout=60):
    started = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    peak = 0
    while process.poll() is None:
        counters = MemoryCounters()
        counters.cb = ctypes.sizeof(counters)
        if ctypes.windll.psapi.GetProcessMemoryInfo(int(process._handle), ctypes.byref(counters), counters.cb):
            peak = max(peak, counters.PrivateUsage)
        time.sleep(0.005)
    stdout, stderr = process.communicate()
    return {"command": [str(value) for value in command], "exit_code": process.returncode, "stdout": stdout.decode("utf-8", errors="replace"), "stderr": stderr.decode("utf-8", errors="replace"), "elapsed_ms": round((time.perf_counter() - started) * 1000, 3), "peak_private_bytes": peak}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def source_state(path):
    stat = path.stat()
    return {"size": stat.st_size, "mtime_ns": stat.st_mtime_ns, "attributes": stat.st_file_attributes, "sha256": sha256(path)}


def mutate(path, statements):
    connection = sqlite3.connect(path)
    try:
        for statement in statements:
            connection.execute(statement)
        connection.commit()
    finally:
        connection.close()


def copy_fixture(reference, fixtures, name, statements=None):
    path = fixtures / f"{name}.db"
    shutil.copy2(reference, path)
    if statements:
        mutate(path, statements)
    return path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, reference, output = args.exe.resolve(), args.reference.resolve(), args.output.resolve()
    require(exe.is_file() and reference.is_file(), "Release exe or reference sklad.db is missing")
    require(sha256(reference) == EXPECTED_HASH, "Reference hash differs from sklad-sqlite-v1")
    require(not output.exists(), f"Refusing to overwrite evidence directory: {output}")
    fixtures = output / "fixtures"
    fixtures.mkdir(parents=True)
    working = output / "working"
    runs = []

    def invoke(arguments, timeout=60):
        result = run([exe, *arguments], timeout)
        runs.append(result)
        require(result["peak_private_bytes"] <= 96 * 1024 * 1024, f"Private bytes above 96 MiB: {result}")
        return result

    before = source_state(reference)
    imported = invoke(["--r0-t06", reference, working])
    require(imported["exit_code"] == 0, f"Reference import failed: {imported}")
    summary = json.loads(imported["stdout"].strip().splitlines()[-1])
    active_id = summary["snapshot_id"]
    require(summary["counters"] == {"items": 7, "source_numbers": 43, "numbers": 43, "operations": 7}, "Reference counters differ")
    require({item["code"]: item["quantity"] for item in summary["items"]} == EXPECTED_QUANTITIES, "Reference quantities differ")
    require(summary["sha256"] == EXPECTED_HASH, "Snapshot source SHA-256 differs")
    connection = sqlite3.connect(working / "partsprice.db")
    require(connection.execute("SELECT count(*) FROM stock_snapshots WHERE active=1").fetchone()[0] == 1, "Active snapshot count is not one")
    require(connection.execute("SELECT normalized FROM stock_numbers WHERE raw='JDJA-8ADFF'").fetchone()[0] == "jdja8adff", "parts-number-v1 was not recalculated")
    require(connection.execute("SELECT normalized FROM stock_numbers WHERE raw='A 266 094 00 04'").fetchone()[0] == "a2660940004", "ASCII spaces were not normalized")
    require(connection.execute("SELECT count(*) FROM stock_numbers WHERE raw='Chery/Exeed SMD136466V' AND normalized LIKE '%/%'").fetchone()[0] == 1, "Slash was incorrectly removed")
    for (item_id,) in connection.execute("SELECT source_item_id FROM stock_items"):
        metadata = json.loads(connection.execute("SELECT metadata_json FROM stock_items WHERE source_item_id=?", (item_id,)).fetchone()[0])
        ids = [entry["id"] for entry in metadata.get("journal", [])]
        require(ids == sorted(ids), f"Journal was not applied by Operations.Id: {ids}")
    connection.close()

    searched = invoke(["--r0-t06-search", working, "Toyota 17801-F0060"])
    require(searched["exit_code"] == 0 and "status=PASS;count=3" in searched["stdout"], "Auto stock search failed")
    offers = {}
    for line in searched["stdout"].splitlines()[1:]:
        fields = line.split("\t")
        offers[fields[0]] = int(fields[1])
        require("manual_contract=true" in line and "supplier_order=false" in line and "initial_price=Цена не задана" in line and "location=true" in line, f"Stock offer contract failed: {line}")
    require(offers == {"OFL0011": 3, "OM37910": 10, "MA4770": 2}, "Equal normalized numbers merged independent stock")
    typed = invoke(["--r0-t06-search", working, "Toyota 17801-F0060", "ANALOG"])
    require("status=PASS;count=0" in typed["stdout"], "Explicit type filter did not apply type+normalized")

    cases = [
        ("corrupt_header", [], "STOCK_HEADER"),
        ("unknown_migration", ["INSERT INTO __EFMigrationsHistory VALUES('99999999999999_Unknown','8.0.22')"], "STOCK_MIGRATION"),
        ("wrong_product_version", ["UPDATE __EFMigrationsHistory SET ProductVersion='9.0.0' WHERE rowid=1"], "STOCK_MIGRATION"),
        ("missing_table", ["DROP TABLE PartNumbers"], "STOCK_"),
        ("missing_column", ["ALTER TABLE Items DROP COLUMN Manufacturer"], "STOCK_"),
        ("extra_table", ["CREATE TABLE Extra(value TEXT)"], "STOCK_SCHEMA"),
        ("broken_fk", ["INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(999999,'OEM','BROKEN','BROKEN')"], "STOCK_"),
        ("unknown_number_type", ["UPDATE PartNumbers SET NumberType='UNKNOWN' WHERE Id=1"], "STOCK_NUMBER_TYPE"),
        ("unknown_operation", ["UPDATE Operations SET OperationType='Расход' WHERE Id=1"], "STOCK_OPERATION"),
        ("zero_quantity", ["UPDATE Operations SET Quantity=0 WHERE Id=1"], "STOCK_OPERATION"),
        ("negative_quantity", ["UPDATE Operations SET Quantity=-1 WHERE Id=1"], "STOCK_OPERATION"),
        ("overflow", ["UPDATE Operations SET Quantity=9223372036854775807 WHERE Id=1", "UPDATE Operations SET ItemId=2, Quantity=1 WHERE Id=2"], "STOCK_QUANTITY_OVERFLOW"),
        ("unknown_unit", ["UPDATE Items SET Unit='Кг' WHERE Id=1"], "STOCK_ITEM_VALUE"),
        ("leading_zero_code", ["UPDATE Items SET Code='001' WHERE Id=1"], "STOCK_ITEM_VALUE"),
        ("empty_normalized", ["UPDATE PartNumbers SET NumberRaw='---',NumberNormalized='---' WHERE Id=1"], "STOCK_NUMBER_INVALID"),
        ("long_number", ["UPDATE PartNumbers SET NumberRaw=printf('%0129d',1),NumberNormalized=printf('%0129d',1) WHERE Id=1"], "STOCK_NUMBER_INVALID"),
        ("control_number", ["UPDATE PartNumbers SET NumberRaw='ABC'||char(10)||'DEF' WHERE Id=1"], "STOCK_NUMBER_INVALID"),
    ]
    rejected = []
    for name, statements, expected_code in cases:
        fixture = copy_fixture(reference, fixtures, name, statements)
        if name == "corrupt_header":
            fixture.write_bytes(b"NOT-SQLITE-FORMAT" + fixture.read_bytes()[17:])
        result = invoke(["--r0-t06", fixture, working])
        require(result["exit_code"] != 0 and expected_code in result["stderr"], f"Malformed stock was not rejected correctly: {name}: {result}")
        current = invoke(["--r0-t06-report", working])
        current_summary = json.loads(current["stdout"].strip().splitlines()[-1])
        require(current_summary["snapshot_id"] == active_id and current_summary["counters"]["numbers"] == 43, f"Previous snapshot changed after {name}")
        rejected.append(name)
    oversized = fixtures / "oversized.db"
    with oversized.open("wb") as file:
        file.truncate(128 * 1024 * 1024 + 1)
    result = invoke(["--r0-t06", oversized, working])
    require(result["exit_code"] != 0 and "STOCK_FILE_LIMIT" in result["stderr"], "Oversized file was not rejected before reading")
    rejected.append("oversized")
    wal = copy_fixture(reference, fixtures, "live_wal")
    Path(str(wal) + "-wal").write_bytes(b"test-sidecar")
    result = invoke(["--r0-t06", wal, working])
    require(result["exit_code"] != 0 and "STOCK_LIVE_WAL" in result["stderr"], "Live sidecar was accepted")
    rejected.append("live_wal")
    missing = invoke(["--r0-t06", fixtures / "missing.db", working])
    require(missing["exit_code"] != 0 and "STOCK_PATH" in missing["stderr"], "Missing stock was treated as empty success")
    current = json.loads(invoke(["--r0-t06-report", working])["stdout"].strip().splitlines()[-1])
    require(current["snapshot_id"] == active_id, "Missing source removed the previous snapshot")

    count_cases = [
        ("items", "INSERT INTO Items(Code,Name,Manufacturer,Unit) VALUES(?,?,?,?)", [("COUNT{0:05}".format(index), "Count limit", "BENCH", "Шт") for index in range(20000)]),
        ("numbers", "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM',?,?)", [("COUNT-N-{0:06}".format(index), "UNTRUSTED") for index in range(100000)]),
        ("operations", "INSERT INTO Operations(OperationType,ItemId,Quantity,CreatedAt) VALUES('Приход',1,1,?)", [("2026-01-01 00:00:{0:02d}".format(index % 60),) for index in range(100000)]),
    ]
    for kind, statement, rows in count_cases:
        fixture = copy_fixture(reference, fixtures, f"count_limit_{kind}")
        connection = sqlite3.connect(fixture)
        try:
            connection.executemany(statement, rows)
            connection.commit()
        finally:
            connection.close()
        result = invoke(["--r0-t06", fixture, working])
        require(result["exit_code"] != 0 and "STOCK_COUNT_LIMIT" in result["stderr"], f"Count limit {kind} was not enforced: {result}")
        current = json.loads(invoke(["--r0-t06-report", working])["stdout"].strip().splitlines()[-1])
        require(current["snapshot_id"] == active_id, f"Count limit {kind} changed active snapshot")
        rejected.append(f"count_limit_{kind}")

    dedup = copy_fixture(reference, fixtures, "dedup", [
        "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM','JDJA-8ADFF','IGNORED')",
        "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM','JDJA 8ADFF','IGNORED')",
    ])
    dedup_result = invoke(["--r0-t06", dedup, output / "dedup-own"])
    dedup_summary = json.loads(dedup_result["stdout"].strip().splitlines()[-1])
    require(dedup_summary["counters"]["source_numbers"] == 45 and dedup_summary["counters"]["numbers"] == 44, "Exact duplicate deduplication failed")
    require(dedup_summary["warnings"][0]["count"] == 1, "Duplicate warning is absent")
    connection = sqlite3.connect(output / "dedup-own/partsprice.db")
    require(connection.execute("SELECT count(DISTINCT raw) FROM stock_numbers WHERE normalized='jdja8adff'").fetchone()[0] == 2, "Different raw values with equal normalized were merged")
    connection.close()

    unicode_fixture = copy_fixture(reference, fixtures, "unicode", [
        "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM','A‑B','ab')",
        "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM','NBSP\u00A0X','nbspx')",
        "INSERT INTO PartNumbers(ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(1,'OEM','ЯA','ЯA')",
    ])
    unicode_result = invoke(["--r0-t06", unicode_fixture, output / "unicode-own"])
    unicode_summary = json.loads(unicode_result["stdout"].strip().splitlines()[-1])
    require(unicode_summary["warnings"][1]["count"] == 3, "Unusual Unicode warning counts differ")
    connection = sqlite3.connect(output / "unicode-own/partsprice.db")
    require(connection.execute("SELECT normalized FROM stock_numbers WHERE raw='A‑B'").fetchone()[0] == "a‑b", "Unicode hyphen was replaced")
    require(connection.execute("SELECT normalized FROM stock_numbers WHERE raw='NBSP\u00A0X'").fetchone()[0] == "nbsp\u00a0x", "NBSP was removed")
    connection.close()
    ascii_search = invoke(["--r0-t06-search", output / "unicode-own", "A-B"])
    require("status=PASS;count=0" in ascii_search["stdout"], "Unicode hyphen was treated as ASCII hyphen")

    stable_source = copy_fixture(reference, fixtures, "stable-source")
    replacement = copy_fixture(reference, fixtures, "replacement", ["UPDATE Operations SET Quantity=8 WHERE Id=1"])
    stable = invoke(["--r0-t06-replace", stable_source, working, replacement])
    require(stable["exit_code"] != 0 and ("STOCK_UNSTABLE" in stable["stderr"] or "STOCK_REPLACED" in stable["stderr"]), f"Replacement during read was not a stability error: {stable}")
    current = json.loads(invoke(["--r0-t06-report", working])["stdout"].strip().splitlines()[-1])
    require(current["snapshot_id"] == active_id, "Replacement activated an unstable snapshot")

    crash_source = copy_fixture(reference, fixtures, "crash-source")
    crash = invoke(["--r0-t06-crash", crash_source, working])
    require(crash["exit_code"] == 73, f"Crash injection did not happen: {crash}")
    connection = sqlite3.connect(working / "partsprice.db")
    require(connection.execute("SELECT count(*) FROM stock_snapshots WHERE staging=1").fetchone()[0] >= 1, "Crash did not leave staging evidence")
    require(connection.execute("SELECT hex(id) FROM stock_snapshots WHERE active=1").fetchone()[0] == active_id, "Crash changed the active snapshot")
    connection.close()
    recovered = invoke(["--r0-t06-report", working])
    require(recovered["exit_code"] == 0, "Recovery report failed")
    connection = sqlite3.connect(working / "partsprice.db")
    require(connection.execute("SELECT count(*) FROM stock_snapshots WHERE staging=1").fetchone()[0] == 0, "Recovery did not clean staging")
    require(connection.execute("SELECT count(*) FROM stock_items WHERE snapshot_id NOT IN (SELECT id FROM stock_snapshots)").fetchone()[0] == 0, "Recovery left orphan staged items")
    require(connection.execute("SELECT hex(id) FROM stock_snapshots WHERE active=1").fetchone()[0] == active_id, "Recovery changed active snapshot")
    require(connection.execute("PRAGMA foreign_key_check").fetchall() == [], "Own DB FK check failed")
    connection.close()
    require(not list((working / "exports").glob(".partsprice-*.tmp")), "Recovery left a temporary stock/PDF file")
    after = source_state(reference)
    require(after == before, f"Reference source identity/content changed: before={before}, after={after}")
    require(not Path(str(reference) + "-wal").exists() and not Path(str(reference) + "-shm").exists(), "Reference sidecars were created")
    report = {"status": "PASS", "exe": str(exe), "exe_sha256": sha256(exe), "reference": str(reference), "reference_before": before, "reference_after": after, "snapshot": summary, "rejected": rejected + ["missing"], "duplicate_and_raw_preservation": True, "unicode_normalization": True, "replacement_rejected": True, "crash_recovery": True, "previous_snapshot_preserved": True, "runs": runs}
    path = output / "stock-report.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "PASS", "report": str(path), "rejected": len(report["rejected"]), "max_private_bytes": max(run["peak_private_bytes"] for run in runs)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
