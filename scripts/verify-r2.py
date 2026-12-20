from pathlib import Path
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
DOCS = ROOT / "PartsPrice-docs"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def private_bytes(pid):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.OpenProcess(0x1000, False, pid)
    if not handle:
        return 0
    try:
        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), *( (name, ctypes.c_size_t) for name in ("PageFaultCount", "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage") )]
        counters = Counters()
        counters.cb = ctypes.sizeof(counters)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        return counters.PagefileUsage if psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb) else 0
    finally:
        kernel.CloseHandle(handle)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--v1-database", type=Path, required=True)
    parser.add_argument("--v2-database", type=Path, required=True)
    parser.add_argument("--v3-database", type=Path, required=True)
    parser.add_argument("--previous-exe", type=Path, default=ROOT / "artifacts/r1-t04-t07/PartsPrice.exe")
    parser.add_argument("--pdf-tools", type=Path, default=ROOT / "artifacts/pdf-tools")
    parser.add_argument("--artifact-name", default="r2-t05")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--autorus-evidence", type=Path)
    parser.add_argument("--rossko-evidence", type=Path)
    args = parser.parse_args()
    exe = args.exe.resolve()
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    phases = {}
    commands = []
    memory = {}

    def save_status(status):
        (output / "runner-status.json").write_text(json.dumps({"status": status, "phases": phases, "private_bytes": memory}, ensure_ascii=False, indent=2), encoding="utf-8")

    def run(name, command, timeout, cwd=ROOT, measure=False):
        command = [str(value) for value in command]
        commands.append(command)
        phases[name] = {"status": "RUNNING", "command": command}
        save_status("RUNNING")
        started = time.perf_counter()
        process = subprocess.Popen(command, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        peak = 0
        try:
            if measure:
                while process.poll() is None:
                    peak = max(peak, private_bytes(process.pid))
                    time.sleep(0.01)
                stdout, stderr = process.communicate(timeout=5)
                peak = max(peak, private_bytes(process.pid))
                memory[name] = {"peak_sampled": peak, "limit": 96 * 1024 * 1024, "scope": "AUTO malformed/parser contour, not full NFR benchmark"}
                if peak > 96 * 1024 * 1024:
                    raise AssertionError(f"{name}: sampled private bytes exceed 96 MiB: {peak}")
            else:
                stdout, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            process.kill()
            stdout, stderr = process.communicate()
            (output / f"{name}.stdout.txt").write_bytes(stdout)
            (output / f"{name}.stderr.txt").write_bytes(stderr)
            phases[name] = {"status": "FAIL", "reason": "timeout", "command": command}
            save_status("FAIL")
            raise
        (output / f"{name}.stdout.txt").write_bytes(stdout)
        (output / f"{name}.stderr.txt").write_bytes(stderr)
        phases[name] = {"status": "PASS" if process.returncode == 0 else "FAIL", "exit_code": process.returncode, "elapsed_ms": round((time.perf_counter() - started) * 1000, 3), "command": command}
        save_status("RUNNING" if process.returncode == 0 else "FAIL")
        if process.returncode != 0:
            raise AssertionError(f"{name} failed: {stderr.decode('utf-8', errors='replace')}")
        return stdout.decode("utf-8-sig")

    try:
        run("pe", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "verify-release.ps1", "-ArtifactName", args.artifact_name, "-VerifyExisting"], 300)
        r2 = json.loads(run("r2-selftest", [exe, "--r2-t01-t04", output / "selftest"], 120, measure=True))
        run("r2-deadline", [exe, "--r2-t02-deadline"], 30)
        ui_input = json.loads(run("ui-input", [sys.executable, SCRIPTS / "verify-ui-input.py", "--exe", exe, "--output", output / "ui-input-data", "--report", output / "ui-input-report.json"], 60))
        run("network", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "verify-network.ps1", "-ArtifactName", args.artifact_name, "-IncludeR2"], 300)
        run("commercial", [sys.executable, SCRIPTS / "verify-r1-commercial.py", "--exe", exe, "--reference", args.reference.resolve(), "--v1-database", args.v1_database.resolve(), "--v2-database", args.v2_database.resolve(), "--v3-database", args.v3_database.resolve(), "--previous-exe", args.previous_exe.resolve(), "--pdf-tools", args.pdf_tools.resolve(), "--include-ops", "--output", output / "commercial"], 900)
        run("ui-smoke", [sys.executable, SCRIPTS / "verify-ui-smoke.py", "--exe", exe, *(item for task in ("R2-T01", "R2-T02", "R2-T03", "R2-T04", "R2-T05", "R2-T06-AUTORUS", "R2-T06-ROSSKO") for item in ("--fixture", f"{task}=")), "--output", output / "ui-smoke"], 120)
        run("quality", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "check-quality.ps1"], 600)
        artifact = ROOT / "artifacts" / args.artifact_name
        pe = json.loads((artifact / "pe-report.json").read_text(encoding="utf-8-sig"))
        reproducibility = json.loads((artifact / "reproducibility.json").read_text(encoding="utf-8-sig"))
        network = json.loads((artifact / "network-report.json").read_text(encoding="utf-8-sig"))
        commercial = json.loads((output / "commercial/r1-commercial-report.json").read_text(encoding="utf-8-sig"))
        smoke = json.loads((output / "ui-smoke/ui-smoke-report.json").read_text(encoding="utf-8-sig"))
        if pe["exe"]["sha256"] != digest(exe) or pe["exe"]["size_limit_bytes"] != 3 * 1024 * 1024 or not pe["exe"]["size_pass"]:
            raise AssertionError("PE identity or 3 MiB limit differs")
        if not reproducibility.get("match") or not network.get("certificate_trust_removed") or network["status"] != "PASS":
            raise AssertionError("Reproducibility/network trust cleanup is not PASS")
        expected_r2 = {"R2 GET body and Content-Type", "R2 read-only POST body and Content-Type", "R2 Content-Type rejected", "R2 access is not empty success", "R2 three attempts maximum", "Autorus 503 not retried", "R2 WinHTTP cancellation", "R2 Retry-After cancellation"}
        actual_r2 = {case["name"] for case in network["cases"] if case["pass"]}
        if not expected_r2.issubset(actual_r2):
            raise AssertionError("R2 transport cases are incomplete")
        if r2["status"] != "PASS" or r2["external_supplier_calls"] != 0 or not r2.get("autorus", {}).get("mapping") or not r2.get("rossko", {}).get("mapping"):
            raise AssertionError("R2 offline selftest failed or called a supplier")
        if ui_input["status"] != "PASS" or ui_input["after_recent"]["limit"] < 52_000 or ui_input["actual_text"] != "620316600;1":
            raise AssertionError("Native editor limit regression after short recent request")
        if commercial["status"] != "PASS" or commercial["mvp"]["network_calls"] != 0 or commercial["ops"]["network_calls"] != 0 or not commercial["source_unchanged"]:
            raise AssertionError("Local MVP regression or source immutability failed")
        if smoke["status"] != "PASS" or len(smoke["results"]) != 7:
            raise AssertionError("Seven create-close UI smoke checks are not PASS")
        autorus_real = None
        if args.autorus_evidence:
            source = args.autorus_evidence.resolve()
            autorus_real = json.loads(source.read_text(encoding="utf-8-sig"))
            if (
                autorus_real.get("status") != "PASS"
                or autorus_real.get("executable", {}).get("sha256") != pe["exe"]["sha256"]
                or autorus_real.get("query_brand") != "LUK"
                or autorus_real.get("query_number") != "620316600"
                or not autorus_real.get("search_exact")
                or not autorus_real.get("selection_required")
                or autorus_real.get("logical_operations") != 3
                or autorus_real.get("network_calls") != 3
                or autorus_real.get("retries") != 0
                or autorus_real.get("redirects") != 0
                or autorus_real.get("secret_stored")
                or autorus_real.get("personal_data_stored")
                or autorus_real.get("raw_response_stored")
                or autorus_real.get("row_count") != len(autorus_real.get("rows", []))
                or not autorus_real.get("rows")
                or any(row.get("brand") != "LUK" or row.get("currency") != "RUB" or row.get("basis") != "PER_UNIT" for row in autorus_real["rows"])
            ):
                raise AssertionError("Autorus real AT-72 evidence is invalid")
            if len(autorus_real.get("calls", [])) != 3 or sum(call["requests"] for call in autorus_real["calls"]) != 3:
                raise AssertionError("Autorus real call counters differ")
            shutil.copyfile(source, output / "autorus-real.json")
        rossko_real = None
        if args.rossko_evidence:
            source = args.rossko_evidence.resolve()
            rossko_real = json.loads(source.read_text(encoding="utf-8-sig"))
            if (
                rossko_real.get("status") != "PASS"
                or rossko_real.get("executable", {}).get("sha256") != pe["exe"]["sha256"]
                or rossko_real.get("query_number") != "FB3119"
                or rossko_real.get("delivery_id") != "000000002"
                or rossko_real.get("address_id") != "254889"
                or not rossko_real.get("search_exact")
                or not rossko_real.get("direct_analogs")
                or rossko_real.get("search_analog_number")
                or rossko_real.get("nested_crosses_expanded")
                or rossko_real.get("logical_operations") != 2
                or rossko_real.get("network_calls") != 2
                or rossko_real.get("retries") != 0
                or rossko_real.get("redirects") != 0
                or rossko_real.get("secret_stored")
                or rossko_real.get("personal_data_stored")
                or rossko_real.get("raw_response_stored")
                or rossko_real.get("row_count") != len(rossko_real.get("rows", []))
                or rossko_real.get("link_count") != len(rossko_real.get("links", []))
                or not rossko_real.get("rows")
                or not rossko_real.get("links")
                or any(link.get("reversible") or link.get("relation_type") != "UNKNOWN" for link in rossko_real["links"])
            ):
                raise AssertionError("Rossko real AT-72 evidence is invalid")
            if len(rossko_real.get("calls", [])) != 2 or sum(call["requests"] for call in rossko_real["calls"]) != 2:
                raise AssertionError("Rossko real call counters differ")
            shutil.copyfile(source, output / "rossko-real.json")
        for source in ("pe-report.json", "reproducibility.json", "cargo-metadata.json", "cargo-features.txt", "pe-headers.txt", "pe-imports.txt", "network-report.json"):
            shutil.copyfile(artifact / source, output / source)
        at = {}
        for number in (4, 5, 8):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "deterministic direct analog mock, fan-out limits and exact raw dedup", "user_ui": "NOT_RUN"}
        for number in (17, 18, 19, 20, 21):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "deterministic coordinator mock and local model", "user_ui": "NOT_RUN"}
        for number in (22, 23, 24, 25, 26):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "parser/malformed and loopback HTTPS; not supplier AT-72", "private_bytes": memory if number == 23 else None, "user_ui": "NOT_RUN" if number == 20 else "NOT_APPLICABLE"}
        for number in (28, 29, 30, 31, 32, 37, 59, 70):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "parser/common model and existing local regression", "user_ui": "NOT_RUN"}
        for number in (64, 65, 66):
            at[f"AT-{number:02d}"] = {"status": "FINAL_BENCHMARK_NOT_RUN", "reason": "финальный release и физический HDD-стенд в конце разработки"}
        at["AT-67"] = {"status": "AUTO_PASS", "evidence": "pe-report.json"}
        at["AT-68"] = {"status": "USER_UI_NOT_RUN", "scope": "Ctrl+R, обход источников и UI-022 выбор бренда LUK/INA до offers"}
        at["AT-69"] = {"status": "USER_UI_NOT_RUN", "scope": "экран источников, выбор бренда и DPI"}
        at["AT-71"] = {"status": "AUTO_PASS", "evidence": "commercial/r1-commercial-report.json"}
        at["AT-73"] = {"status": "AUTO_PASS", "evidence": ["r2-selftest.stdout.txt", "network-report.json", "ui-smoke/ui-smoke-report.json"], "user_ui": "NOT_RUN"}
        at["AT-72"] = {
            "status": "AUTO_PASS" if autorus_real and rossko_real else "PARTIAL_REAL_AT72",
            "suppliers": {
                "АвтоРусь": "AUTO_PASS через production adapter: profile → brands → LUK selection → offers" if autorus_real else "production adapter AT-72 для этого PE NOT_RUN",
                "Rossko": "AUTO_PASS через production adapter: checkout → number-only search → direct crosses" if rossko_real else "предварительный probe PASS; production adapter AT-72 для этого PE NOT_RUN",
                "Armtek": "NOT_APPLICABLE: доступ и VERIFIED passport отсутствуют",
            },
            "evidence": [name for name, present in (("autorus-real.json", autorus_real), ("rossko-real.json", rossko_real)) if present],
        }
        report = {
            "status": "AUTO_PENDING_DOCUMENTATION",
            "tasks": {"R2-T01": "IMPLEMENTED", "R2-T02": "IMPLEMENTED", "R2-T03": "IMPLEMENTED", "R2-T04": "IMPLEMENTED", "R2-T05": "IMPLEMENTED", "R2-T06": "IMPLEMENTED" if autorus_real and rossko_real else "IN_PROGRESS", "R2-T06/Autorus": "IMPLEMENTED" if autorus_real else "IN_PROGRESS", "R2-T06/Rossko": "IMPLEMENTED" if rossko_real else "IN_PROGRESS"},
            "exe": pe["exe"],
            "reproducibility": reproducibility,
            "r2_selftest": r2,
            "ui_input": ui_input,
            "autorus_real": None if not autorus_real else {"status": "PASS", "query": "LUK 620316600", "row_count": autorus_real["row_count"], "network_calls": autorus_real["network_calls"], "retries": autorus_real["retries"], "redirects": autorus_real["redirects"], "selection_required": autorus_real["selection_required"], "evidence": "autorus-real.json"},
            "rossko_real": None if not rossko_real else {"status": "PASS", "query": "FB3119", "row_count": rossko_real["row_count"], "link_count": rossko_real["link_count"], "network_calls": rossko_real["network_calls"], "retries": rossko_real["retries"], "redirects": rossko_real["redirects"], "evidence": "rossko-real.json"},
            "network": {"status": network["status"], "cases": network["cases"], "private_bytes_peak_sampled": network["private_bytes_peak_sampled"], "trust_removed": network["certificate_trust_removed"], "server": network["server"]},
            "local_regression": {"status": commercial["status"], "schema": commercial["mvp"]["schema"], "tables": commercial["mvp"]["tables"], "source_unchanged": commercial["source_unchanged"], "offline_network_calls": {"mvp": commercial["mvp"]["network_calls"], "ops": commercial["ops"]["network_calls"]}},
            "ui_smoke": {"status": smoke["status"], "scope": smoke["scope"], "tasks": [result["task"] for result in smoke["results"]]},
            "private_bytes": memory,
            "phases": phases,
            "at_protocol": at,
            "user_ui": "NOT_RUN: один объединённый сценарий на задачу выполняет только пользователь",
            "final_benchmark": "NOT_RUN",
            "second_user_or_pc": "NOT_RUN",
            "accepted": "NOT_RUN",
            "documentation": {"status": "PENDING"},
        }
        (output / "r2-acceptance-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        (output / "commands.txt").write_text("Working directory: " + str(ROOT) + "\n\n" + "\n\n".join(subprocess.list2cmdline(command) for command in commands) + "\n", encoding="utf-8")
        docs_stdout = run("docs", [sys.executable, DOCS / "checks/check_docs.py"], 120, DOCS)
        report["status"] = "AUTO_PASS"
        report["documentation"] = {"status": "PASS", "stdout": docs_stdout.strip().splitlines()}
        (output / "r2-acceptance-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        (output / "commands.txt").write_text("Working directory: " + str(ROOT) + "\n\n" + "\n\n".join(subprocess.list2cmdline(command) for command in commands) + "\n", encoding="utf-8")
        save_status("AUTO_PASS")
        print(json.dumps({"status": "AUTO_PASS", "tasks": report["tasks"], "report": str(output / "r2-acceptance-report.json")}, ensure_ascii=False))
    except Exception:
        save_status("FAIL")
        raise


if __name__ == "__main__":
    main()
