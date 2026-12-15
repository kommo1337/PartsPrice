from pathlib import Path
import argparse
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


def at_protocol(commercial, ui_smoke, pe):
    protocol = {}
    for number in range(1, 76):
        at = f"AT-{number:02d}"
        if 17 <= number <= 27 or number == 72:
            protocol[at] = {
                "status": "NOT_APPLICABLE",
                "reason": "Внешняя возможность/координатор релиза 2 не подключены; тест не удалён",
            }
        elif 46 <= number <= 58:
            local = {
                47: "Неизменность истёкшей версии проверена; recheck/order не применимы",
                52: "Локальная state machine и события проверены; внешние заказы не применимы",
                58: "Отсутствие записи склада и отдельная складская операция проверены; поставка не создаётся",
            }.get(number)
            protocol[at] = {
                "status": "AUTO_LOCAL_PASS" if local else "NOT_APPLICABLE",
                "reason": local or "Создание/отправка supplier order относится к релизу 3 и не входит в локальный MVP",
                "user_ui": "NOT_RUN" if local else "NOT_APPLICABLE",
            }
        elif number in (64, 65, 66):
            protocol[at] = {
                "status": "FINAL_BENCHMARK_NOT_RUN",
                "auto_model": "PASS",
                "reason": "Полные серии выполняются один раз в конце разработки на финальном release и физическом HDD-стенде",
            }
        else:
            local_note = None
            if number in (5, 8):
                local_note = "Локальная дедупликация PASS; сетевой fan-out/request contour не применим"
            protocol[at] = {
                "status": "AUTO_PASS",
                "evidence": "pe-report.json" if number == 67 else ("ui-smoke/ui-smoke-report.json" if number == 73 else "commercial/r1-commercial-report.json"),
                "note": local_note,
                "user_ui": "NOT_RUN" if number != 67 else "NOT_APPLICABLE",
            }
    protocol["AT-68"]["auto_model"] = "PASS: shortcuts/HID mode model"
    protocol["AT-69"]["auto_model"] = "PASS: manifest/DPI model"
    protocol["AT-73"]["evidence"] = [commercial, ui_smoke]
    protocol["AT-67"]["evidence"] = pe
    return protocol


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--v1-database", type=Path, required=True)
    parser.add_argument("--v2-database", type=Path, required=True)
    parser.add_argument("--v3-database", type=Path, required=True)
    parser.add_argument("--previous-exe", type=Path, default=ROOT / "artifacts/r1-t04-t07/PartsPrice.exe")
    parser.add_argument("--pdf-tools", type=Path, default=ROOT / "artifacts/pdf-tools")
    parser.add_argument("--artifact-name", default="r1-t13-t14")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe = args.exe.resolve()
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    phases = {}
    commands = []

    def save_status(status):
        (output / "runner-status.json").write_text(json.dumps({"status": status, "phases": phases}, ensure_ascii=False, indent=2), encoding="utf-8")

    def run(name, command, timeout, cwd=ROOT):
        printable = [str(value) for value in command]
        commands.append(printable)
        phases[name] = {"status": "RUNNING", "command": printable}
        save_status("RUNNING")
        started = time.perf_counter()
        result = subprocess.run(printable, cwd=cwd, capture_output=True, timeout=timeout)
        (output / f"{name}.stdout.txt").write_bytes(result.stdout)
        (output / f"{name}.stderr.txt").write_bytes(result.stderr)
        phases[name] = {
            "status": "PASS" if result.returncode == 0 else "FAIL",
            "exit_code": result.returncode,
            "elapsed_ms": round((time.perf_counter() - started) * 1000, 3),
            "command": printable,
        }
        save_status("RUNNING" if result.returncode == 0 else "FAIL")
        if result.returncode != 0:
            raise AssertionError(f"{name} failed: {result.stderr.decode('utf-8', errors='replace')}")
        return result.stdout.decode("utf-8-sig")

    try:
        commercial_dir = output / "commercial"
        run(
            "commercial",
            [
                sys.executable,
                SCRIPTS / "verify-r1-commercial.py",
                "--exe", exe,
                "--reference", args.reference.resolve(),
                "--v1-database", args.v1_database.resolve(),
                "--v2-database", args.v2_database.resolve(),
                "--v3-database", args.v3_database.resolve(),
                "--previous-exe", args.previous_exe.resolve(),
                "--pdf-tools", args.pdf_tools.resolve(),
                "--include-ops",
                "--output", commercial_dir,
            ],
            900,
        )
        run(
            "ui-smoke",
            [
                sys.executable,
                SCRIPTS / "verify-ui-smoke.py",
                "--exe", exe,
                "--fixture", f"R1-T13={commercial_dir / 'ui-fixtures/ui-r1-t10'}",
                "--fixture", f"R1-T14={commercial_dir / 'ui-fixtures/ui-r1-t11'}",
                "--output", output / "ui-smoke",
            ],
            120,
        )
        run(
            "quality",
            ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "check-quality.ps1"],
            600,
        )
        run(
            "pe",
            ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPTS / "verify-release.ps1", "-ArtifactName", args.artifact_name, "-VerifyExisting"],
            300,
        )
        docs_stdout = run("docs", [sys.executable, DOCS / "checks/check_docs.py"], 120, DOCS)

        commercial_path = commercial_dir / "r1-commercial-report.json"
        ui_path = output / "ui-smoke/ui-smoke-report.json"
        artifact = ROOT / "artifacts" / args.artifact_name
        pe_source = artifact / "pe-report.json"
        repro_source = artifact / "reproducibility.json"
        commercial = json.loads(commercial_path.read_text(encoding="utf-8-sig"))
        ui_smoke = json.loads(ui_path.read_text(encoding="utf-8-sig"))
        pe = json.loads(pe_source.read_text(encoding="utf-8-sig"))
        reproducibility = json.loads(repro_source.read_text(encoding="utf-8-sig"))
        if commercial["status"] != "PASS" or commercial.get("ops", {}).get("status") != "PASS":
            raise AssertionError("Commercial/OPS report is not PASS")
        if commercial.get("mvp", {}).get("network_calls") != 0 or commercial.get("ops", {}).get("network_calls") != 0:
            raise AssertionError("Offline MVP/OPS scenarios invoked network transport")
        if ui_smoke["status"] != "PASS" or pe["status"] != "PASS" or not reproducibility.get("match"):
            raise AssertionError("UI-smoke, PE or reproducibility is not PASS")
        if pe["exe"]["sha256"] != digest(exe) or pe["exe"]["size_limit_bytes"] != 3 * 1024 * 1024 or not pe["exe"]["size_pass"]:
            raise AssertionError("AT-67 executable identity or 3 MiB limit differs")
        if pe["exe"]["size_bytes"] != exe.stat().st_size:
            raise AssertionError("PE size differs between reports")
        shutil.copyfile(pe_source, output / "pe-report.json")
        shutil.copyfile(repro_source, output / "reproducibility.json")
        for name in ("cargo-metadata.json", "cargo-features.txt", "pe-headers.txt", "pe-imports.txt"):
            shutil.copyfile(artifact / name, output / name)
        evidence = {
            "commercial": "commercial/r1-commercial-report.json",
            "ui_smoke": "ui-smoke/ui-smoke-report.json",
            "pe": "pe-report.json",
        }
        report = {
            "status": "AUTO_PASS",
            "task": "R1-T14",
            "task_state": "IMPLEMENTED",
            "scope": "Локальный MVP R1-T01…R1-T14; автономный AUTO-пакет без заявления пользовательской приёмки",
            "exe": pe["exe"],
            "pe_imports": pe["imports"],
            "resources": pe["resources"],
            "reproducibility": reproducibility,
            "schema": commercial["mvp"]["schema"],
            "tables": commercial["mvp"]["tables"],
            "offline_network_calls": {"mvp": commercial["mvp"]["network_calls"], "ops": commercial["ops"]["network_calls"]},
            "sources": commercial["sources"],
            "source_unchanged": commercial["source_unchanged"],
            "phases": phases,
            "at_protocol": at_protocol(**evidence),
            "user_ui": "NOT_RUN: только пользователь может вернуть результат объединённого сценария",
            "automatic_ui_scope": ui_smoke["scope"],
            "previous_user_ui_dependencies": "R1-T04…R1-T13 NOT_RUN",
            "second_pc": "NOT_RUN",
            "second_user": "NOT_RUN",
            "final_benchmark": "NOT_RUN: финальный release и физический HDD-стенд в конце разработки",
            "accepted": "NOT_RUN: отдельное решение пользователя",
            "documentation": {"status": "PASS", "stdout": docs_stdout.strip().splitlines()},
            "evidence": evidence,
        }
        report_path = output / "mvp-acceptance-report.json"
        report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        (output / "commands.txt").write_text("Working directory: " + str(ROOT) + "\n\n" + "\n\n".join(subprocess.list2cmdline(command) for command in commands) + "\n", encoding="utf-8")
        save_status("AUTO_PASS")
        print(json.dumps({"status": "AUTO_PASS", "task_state": "IMPLEMENTED", "report": str(report_path)}, ensure_ascii=False))
    except Exception:
        save_status("FAIL")
        raise


if __name__ == "__main__":
    main()
