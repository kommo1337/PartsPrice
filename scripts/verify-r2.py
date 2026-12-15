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
    parser.add_argument("--artifact-name", default="r2-t01-t04")
    parser.add_argument("--output", type=Path, required=True)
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
        run("network", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "verify-network.ps1", "-ArtifactName", args.artifact_name, "-IncludeR2"], 300)
        run("commercial", [sys.executable, SCRIPTS / "verify-r1-commercial.py", "--exe", exe, "--reference", args.reference.resolve(), "--v1-database", args.v1_database.resolve(), "--v2-database", args.v2_database.resolve(), "--v3-database", args.v3_database.resolve(), "--previous-exe", args.previous_exe.resolve(), "--pdf-tools", args.pdf_tools.resolve(), "--include-ops", "--output", output / "commercial"], 900)
        run("ui-smoke", [sys.executable, SCRIPTS / "verify-ui-smoke.py", "--exe", exe, *(item for task in ("R2-T01", "R2-T02", "R2-T03", "R2-T04") for item in ("--fixture", f"{task}=")), "--output", output / "ui-smoke"], 120)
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
        expected_r2 = {"R2 GET body and Content-Type", "R2 read-only POST body and Content-Type", "R2 Content-Type rejected", "R2 access is not empty success", "R2 three attempts maximum", "R2 WinHTTP cancellation", "R2 Retry-After cancellation"}
        actual_r2 = {case["name"] for case in network["cases"] if case["pass"]}
        if not expected_r2.issubset(actual_r2):
            raise AssertionError("R2 transport cases are incomplete")
        if r2["status"] != "PASS" or r2["external_supplier_calls"] != 0:
            raise AssertionError("R2 offline selftest failed or called a supplier")
        if commercial["status"] != "PASS" or commercial["mvp"]["network_calls"] != 0 or commercial["ops"]["network_calls"] != 0 or not commercial["source_unchanged"]:
            raise AssertionError("Local MVP regression or source immutability failed")
        if smoke["status"] != "PASS" or len(smoke["results"]) != 4:
            raise AssertionError("Four create-close UI smoke checks are not PASS")
        for source in ("pe-report.json", "reproducibility.json", "cargo-metadata.json", "cargo-features.txt", "pe-headers.txt", "pe-imports.txt", "network-report.json"):
            shutil.copyfile(artifact / source, output / source)
        at = {}
        for number in (17, 18, 19, 20, 21):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "deterministic coordinator mock and local model", "user_ui": "NOT_RUN"}
        for number in (22, 23, 24, 25, 26):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "parser/malformed and loopback HTTPS; not supplier AT-72", "private_bytes": memory if number == 23 else None, "user_ui": "NOT_RUN" if number == 20 else "NOT_APPLICABLE"}
        for number in (28, 29, 30, 31, 32, 37, 59, 70):
            at[f"AT-{number:02d}"] = {"status": "AUTO_PASS", "scope": "parser/common model and existing local regression", "user_ui": "NOT_RUN"}
        for number in (64, 65, 66):
            at[f"AT-{number:02d}"] = {"status": "FINAL_BENCHMARK_NOT_RUN", "reason": "финальный release и физический HDD-стенд в конце разработки"}
        at["AT-67"] = {"status": "AUTO_PASS", "evidence": "pe-report.json"}
        at["AT-68"] = {"status": "USER_UI_NOT_RUN", "scope": "новый Ctrl+R и обход источников"}
        at["AT-69"] = {"status": "USER_UI_NOT_RUN", "scope": "экран источников и DPI"}
        at["AT-71"] = {"status": "AUTO_PASS", "evidence": "commercial/r1-commercial-report.json"}
        at["AT-73"] = {"status": "AUTO_PASS", "evidence": ["r2-selftest.stdout.txt", "network-report.json", "ui-smoke/ui-smoke-report.json"], "user_ui": "NOT_RUN"}
        at["AT-72"] = {"status": "NOT_APPLICABLE", "suppliers": {name: "доступ и VERIFIED passport отсутствуют; mock не засчитан" for name in ("Rossko", "АвтоРусь", "Armtek")}}
        report = {
            "status": "AUTO_PENDING_DOCUMENTATION",
            "tasks": {"R2-T01": "IMPLEMENTED", "R2-T02": "IMPLEMENTED", "R2-T03": "IMPLEMENTED", "R2-T04": "IMPLEMENTED"},
            "exe": pe["exe"],
            "reproducibility": reproducibility,
            "r2_selftest": r2,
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
