from pathlib import Path
import argparse
import ctypes
import hashlib
import json
import shutil
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]


class MemoryCounters(ctypes.Structure):
    _fields_ = [("cb", ctypes.c_uint32), ("PageFaultCount", ctypes.c_uint32)] + [(name, ctypes.c_size_t) for name in [
        "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
        "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage",
    ]]


def run(command, timeout=900):
    started = time.perf_counter()
    with tempfile.TemporaryFile() as stdout_file, tempfile.TemporaryFile() as stderr_file:
        process = subprocess.Popen([str(value) for value in command], stdout=stdout_file, stderr=stderr_file)
        peak = 0
        while process.poll() is None:
            counters = MemoryCounters()
            counters.cb = ctypes.sizeof(counters)
            if ctypes.windll.psapi.GetProcessMemoryInfo(int(process._handle), ctypes.byref(counters), counters.cb):
                peak = max(peak, counters.PrivateUsage)
            if time.perf_counter() - started > timeout:
                process.kill()
                raise TimeoutError(f"Benchmark command timed out: {command}")
            time.sleep(0.01)
        stdout_file.seek(0)
        stderr_file.seek(0)
        stdout = stdout_file.read().decode("utf-8", errors="replace")
        stderr = stderr_file.read().decode("utf-8", errors="replace")
    return {"command": [str(value) for value in command], "exit_code": process.returncode, "stdout": stdout, "stderr": stderr, "elapsed_ms": round((time.perf_counter() - started) * 1000, 3), "peak_private_bytes": peak}


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def create_stock(reference, destination):
    shutil.copy2(reference, destination)
    connection = sqlite3.connect(destination)
    try:
        items = [(1000 + index, f"STOCK{index:05}", f"Тестовая деталь {index:05}", "BENCH", "Шт") for index in range(19993)]
        connection.executemany("INSERT INTO Items(Id,Code,Name,Manufacturer,Unit) VALUES(?,?,?,?,?)", items)
        numbers = []
        number_id = 1000
        for index in range(19993):
            for alternative in range(5):
                if len(numbers) >= 100000 - 43:
                    break
                raw = f"BENCH-{index:05}-{alternative}"
                numbers.append((number_id, 1000 + index, "OEM", raw, "UNTRUSTED"))
                number_id += 1
        require(len(numbers) == 100000 - 43, f"Wrong synthetic number count: {len(numbers)}")
        connection.executemany("INSERT INTO PartNumbers(Id,ItemId,NumberType,NumberRaw,NumberNormalized) VALUES(?,?,?,?,?)", numbers)
        operations = []
        operation_id = 1000
        for index in range(19993):
            for entry in range(5):
                if len(operations) >= 100000 - 7:
                    break
                operations.append((operation_id, "Приход", 1000 + index, 1 + entry % 3, f"2026-01-01 00:00:{operation_id % 60:02d}"))
                operation_id += 1
        for extra in range(100000 - 7 - len(operations)):
            operations.append((operation_id, "Приход", 1000 + extra, 1, f"2026-01-01 00:00:{operation_id % 60:02d}"))
            operation_id += 1
        require(len(operations) == 100000 - 7, f"Wrong synthetic operation count: {len(operations)}")
        connection.executemany("INSERT INTO Operations(Id,OperationType,ItemId,Quantity,CreatedAt) VALUES(?,?,?,?,?)", operations)
        connection.commit()
        counts = [connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0] for table in ["Items", "PartNumbers", "Operations"]]
        require(counts == [20000, 100000, 100000], f"Synthetic stock counts differ: {counts}")
        require(connection.execute("PRAGMA quick_check").fetchone()[0] == "ok", "Synthetic stock quick_check failed")
        require(connection.execute("PRAGMA foreign_key_check").fetchall() == [], "Synthetic stock FK check failed")
    finally:
        connection.close()


def create_history(database):
    connection = sqlite3.connect(database, isolation_level=None)
    started = time.perf_counter()

    def execute(label, sql):
        stage = time.perf_counter()
        print(f"HISTORY_SETUP begin {label}", flush=True)
        connection.execute(sql)
        print(f"HISTORY_SETUP end {label} seconds={time.perf_counter() - stage:.3f} total={time.perf_counter() - started:.3f}", flush=True)

    try:
        execute("foreign_keys", "PRAGMA foreign_keys=ON")
        execute("begin", "BEGIN IMMEDIATE")
        execute("defer_foreign_keys", "PRAGMA defer_foreign_keys=ON")
        execute("sources", "INSERT INTO sources(id,source_type,supplier,state) VALUES(CAST('s000000000000000' AS BLOB),'MANUAL','SYNTHETIC','Отключён')")
        execute("proposals", """WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100000)
INSERT INTO proposals(id,proposal_number,active_version_id,state,created_utc,updated_utc,client_name,client_contact,valid_until_utc,comment)
SELECT CAST(printf('p%015d',x) AS BLOB),'SYNTH-'||printf('%06d',x),NULL,'ISSUED',1700000000000+x*1000,1700000000000+x*1000,'Клиент '||printf('%03d',x%1000),NULL,1700000000000+x*1000+86400000,'SYNTHETIC BENCHMARK DATA' FROM seq""")
        execute("versions", """WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100000)
INSERT INTO proposal_versions(id,proposal_id,version_number,issued_utc,commercial_snapshot_json)
SELECT CAST(printf('v%015d',x) AS BLOB),CAST(printf('p%015d',x) AS BLOB),1,1700000000000+x*1000,'{"synthetic":true}' FROM seq""")
        execute("active_versions", "UPDATE proposals SET active_version_id=(SELECT v.id FROM proposal_versions v WHERE v.proposal_id=proposals.id AND v.version_number=1)")
        execute("groups", """WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100000)
INSERT INTO proposal_groups(id,version_id,request_group_id,raw,normalized,requested_qty,stock_flag)
SELECT CAST(printf('g%015d',x) AS BLOB),CAST(printf('v%015d',x) AS BLOB),CAST(printf('r%015d',x) AS BLOB),'NUM'||printf('%05d',x%1000),'num'||printf('%05d',x%1000),2,0 FROM seq""")
        execute("lines", """WITH RECURSIVE seq(x,y) AS (VALUES(1,1) UNION ALL SELECT x+(y=10),(y%10)+1 FROM seq WHERE x<100000 OR y<10)
INSERT INTO proposal_lines(
id,group_id,is_primary,is_alternative,requested_qty,offered_qty,order_qty,order_unit,package_item_qty,price_kop,total_kop,currency,price_basis,price_origin,
delivery_unit,delivery_min,delivery_max,delivery_raw,incomplete,search_id,request_group_id,source_id,source_type,supplier,warehouse,supplier_offer_id,external_url,warehouse_id,
requested_raw,requested_normalized,requested_type,search_mode,brand,offered_raw,offered_normalized,name,match_type,availability_status,exact_qty,lower_bound_qty,availability_raw,
minimum_order_qty,order_step_qty,step_semantics,maximum_qty,observed_utc,expires_utc,observed_raw,provenance,analog_provenance,missing_fields_json,diagnostic,purchase_snapshot_json,rule_snapshot_json)
SELECT CAST(printf('l%015d',(x-1)*10+y) AS BLOB),CAST(printf('g%015d',x) AS BLOB),y=1,y<>1,2,2,2,'ITEM',1,1000+x%100,(1000+x%100)*2,'RUB','PER_UNIT','RULE',
'HOURS',24,24,'24 h',0,NULL,NULL,NULL,'MANUAL','Поставщик '||printf('%02d',x%20),NULL,NULL,NULL,NULL,
'NUM'||printf('%05d',x%1000),'num'||printf('%05d',x%1000),'AUTO','EXACT','BENCH','NUM'||printf('%05d',x%1000),'num'||printf('%05d',x%1000),'Тестовая деталь '||y,'EXACT','IN_STOCK',10,NULL,'10',
1,1,'DEFAULT',NULL,1700000000000,NULL,NULL,'MANUAL',NULL,'[]',NULL,'{}','{}' FROM seq""")
        connection.execute("""WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100)
INSERT INTO supplier_orders(id,order_id,supplier,source_id,source_version_id,original_snapshot_json,original_conditions_json,remote_state,local_state)
SELECT CAST(printf('o%015d',x) AS BLOB),CAST(printf('d%015d',x) AS BLOB),'SYNTHETIC',CAST('s000000000000000' AS BLOB),CAST(printf('v%015d',x*1000) AS BLOB),'{}','{}','UNKNOWN','PREPARED' FROM seq""")
        connection.execute("""WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100)
INSERT INTO supplier_order_lines(id,order_id,proposal_line_id,brand,number,requested_qty,ordered_qty,actual_price_kop)
SELECT CAST(printf('q%015d',x) AS BLOB),CAST(printf('d%015d',x) AS BLOB),CAST(printf('l%015d',(x*1000-1)*10+1) AS BLOB),'BENCH','NUM00001',2,2,1000 FROM seq""")
        connection.execute("""WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100)
INSERT INTO order_attempts(attempt_id,order_id,method,payload_sha256,created_utc,state,source_profile)
SELECT CAST(printf('a%015d',x) AS BLOB),CAST(printf('d%015d',x) AS BLOB),'MANUAL',zeroblob(32),1700000000000+x,'UNKNOWN','SYNTHETIC' FROM seq""")
        connection.execute("""WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<100)
INSERT INTO order_events(id,order_id,attempt_id,event_type,payload,source,created_utc)
SELECT CAST(printf('e%015d',x) AS BLOB),CAST(printf('d%015d',x) AS BLOB),CAST(printf('a%015d',x) AS BLOB),'SYNTHETIC','{}','OPERATOR',1700000000000+x FROM seq""")
        execute("commit", "COMMIT")
        counts = [connection.execute(f"SELECT count(*) FROM {table}").fetchone()[0] for table in ["proposals", "proposal_groups", "proposal_lines", "supplier_orders", "order_attempts", "order_events"]]
        require(counts == [100000, 100000, 1000000, 100, 100, 100], f"History counts differ: {counts}")
        require(connection.execute("PRAGMA user_version").fetchone()[0] == 3, "History schema is not version 3")
        require(connection.execute("PRAGMA quick_check").fetchone()[0] == "ok", "History quick_check failed")
        require(connection.execute("PRAGMA foreign_key_check").fetchall() == [], "History FK check failed")
    finally:
        connection.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--skip-history", action="store_true")
    parser.add_argument("--history-only", action="store_true")
    args = parser.parse_args()
    require(not (args.skip_history and args.history_only), "Conflicting benchmark dataset options")
    exe, reference, output = args.exe.resolve(), args.reference.resolve(), args.output.resolve()
    require(not output.exists(), f"Refusing to overwrite benchmark evidence: {output}")
    output.mkdir(parents=True)
    runs = []

    def invoke(arguments, timeout=900):
        result = run([exe, *arguments], timeout)
        runs.append(result)
        require(result["exit_code"] == 0, f"Benchmark command failed: {result}")
        return json.loads(result["stdout"].strip().splitlines()[-1])

    stock = None
    single = None
    batch = None
    if not args.history_only:
        stock = output / "stock-full.db"
        create_stock(reference, stock)
        imported = invoke(["--r0-t06", stock, output / "stock-own"])
        require(imported["counters"] == {"items": 20000, "source_numbers": 100000, "numbers": 100000, "operations": 100000}, "Imported full stock counts differ")
        single = invoke(["--r0-t07-stock", output / "stock-own", "single"])
        batch = invoke(["--r0-t07-stock", output / "stock-own", "batch"])
        import_cycles = invoke(["--r0-t07-import-cycles", stock, output / "stock-own"])
        require(import_cycles["generation"] == 4, "Three import cycles did not complete")
    history = None
    cycles = None
    if not args.skip_history or args.history_only:
        invoke(["--r0-t07-init", output / "history-own"])
        create_history(output / "history-own/partsprice.db")
        history = invoke(["--r0-t07-history", output / "history-own"])
        require(history["counts"]["proposals"] == 100000 and history["counts"]["lines"] == 1000000, "Measured history dataset differs")
        cycles = invoke(["--r0-t07-cycles", output / "history-own"])
        require(all(item["pages"] == 10 and item["generation_us"] <= 2000000 for item in cycles["pdf_cycles"]), "PDF cycle failed time/page budget")
    report = {
        "status": "MEASURED", "environment": "Development PC; not the NFR-015 minimum physical HDD acceptance stand",
        "exe": str(exe), "exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest().upper(),
        "stock_dataset": None if stock is None else {"items": 20000, "numbers": 100000, "operations": 100000, "size_bytes": stock.stat().st_size, "sha256": hashlib.sha256(stock.read_bytes()).hexdigest().upper()},
        "history_dataset": None if history is None else {"proposals": 100000, "groups": 100000, "lines": 1000000, "orders": 100, "attempts": 100, "events": 100, "size_bytes": (output / "history-own/partsprice.db").stat().st_size},
        "single": single, "batch": batch, "history": history, "cycles": cycles,
        "max_private_bytes": max(item["peak_private_bytes"] for item in runs), "runs": runs,
        "acceptance": "NOT_RUN: requires physical two-core, 4 GiB RAM, local HDD Windows 10 x64 stand and five OS restarts",
    }
    path = output / "benchmark-report.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": "MEASURED", "report": str(path), "single_limit_pass": None if single is None else single["limit_pass"], "batch_limit_pass": None if batch is None else batch["limit_pass"], "history_limit_pass": None if history is None else history["limit_pass"], "max_private_bytes": report["max_private_bytes"]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
