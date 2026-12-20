from pathlib import Path
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
import platform
import shutil
import sqlite3
import subprocess
import sys
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def database_state(path):
    if not path.exists():
        return {"exists": False}
    connection = sqlite3.connect(f"file:{path.resolve().as_posix()}?mode=ro", uri=True)
    result = {
        "exists": True,
        "schema": connection.execute("PRAGMA user_version").fetchone()[0],
        "quick_check": connection.execute("PRAGMA quick_check").fetchone()[0],
        "foreign_key_check": connection.execute("PRAGMA foreign_key_check").fetchall(),
        "drafts": connection.execute("SELECT count(*) FROM drafts").fetchone()[0],
        "sha256": digest(path),
    }
    connection.close()
    return result


class WindowsSmoke:
    def __init__(self):
        self.user32 = ctypes.WinDLL("user32", use_last_error=True)
        self.enum_proc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
        self.user32.EnumWindows.argtypes = [self.enum_proc, wintypes.LPARAM]
        self.user32.EnumChildWindows.argtypes = [wintypes.HWND, self.enum_proc, wintypes.LPARAM]
        self.user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
        self.user32.GetWindowThreadProcessId.restype = wintypes.DWORD
        self.user32.IsWindowVisible.argtypes = [wintypes.HWND]
        self.user32.IsWindowVisible.restype = wintypes.BOOL
        self.user32.GetWindowTextLengthW.argtypes = [wintypes.HWND]
        self.user32.GetWindowTextLengthW.restype = ctypes.c_int
        self.user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        self.user32.GetWindowTextW.restype = ctypes.c_int
        self.user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        self.user32.GetClassNameW.restype = ctypes.c_int
        self.user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        self.user32.PostMessageW.restype = wintypes.BOOL
        self.user32.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
        self.user32.GetDlgItem.restype = wintypes.HWND
        self.user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        self.user32.SendMessageW.restype = ctypes.c_ssize_t
        self.user32.GetDpiForWindow.argtypes = [wintypes.HWND]
        self.user32.GetDpiForWindow.restype = wintypes.UINT
        self.user32.GetSystemMetrics.argtypes = [ctypes.c_int]
        self.user32.GetSystemMetrics.restype = ctypes.c_int

    def text(self, window):
        buffer = ctypes.create_unicode_buffer(self.user32.GetWindowTextLengthW(window) + 1)
        self.user32.GetWindowTextW(window, buffer, len(buffer))
        return buffer.value

    def class_name(self, window):
        buffer = ctypes.create_unicode_buffer(256)
        self.user32.GetClassNameW(window, buffer, len(buffer))
        return buffer.value

    def windows(self, process_id, parent=None):
        found = []

        def visit(window, _):
            owner = wintypes.DWORD()
            self.user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
            if owner.value == process_id and self.user32.IsWindowVisible(window):
                found.append({"handle": window, "title": self.text(window), "class": self.class_name(window)})
            return True

        callback = self.enum_proc(visit)
        if parent is None:
            self.user32.EnumWindows(callback, 0)
        else:
            self.user32.EnumChildWindows(parent, callback, 0)
        return found

    def wait_for_main(self, process, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise AssertionError(f"Application exited before creating a window: {process.returncode}")
            for window in self.windows(process.pid):
                if window["class"] == "PartsPriceWindow":
                    return window
            time.sleep(0.05)
        raise AssertionError("Main window was not created within 15 seconds")

    def inspect(self, process_id, main):
        children = self.windows(process_id, main["handle"])
        lists = [child for child in children if child["class"] == "SysListView32"]
        controls = {str(control_id): self.user32.GetDlgItem(main["handle"], control_id) for control_id in (1201, 1205)}
        return {
            "title": main["title"],
            "input_present": bool(controls["1201"]),
            "status_present": bool(controls["1205"]),
            "status": self.text(controls["1205"]) if controls["1205"] else "",
            "native_list_count": len(lists),
            "list_row_count": self.user32.SendMessageW(lists[0]["handle"], 0x1004, 0, 0) if lists else None,
            "visible_child_controls": len(children),
            "other_visible_windows": [{"title": window["title"], "class": window["class"]} for window in self.windows(process_id) if window["handle"] != main["handle"]],
            "dpi": self.user32.GetDpiForWindow(main["handle"]),
            "monitor_count": self.user32.GetSystemMetrics(80),
            "primary_display": [self.user32.GetSystemMetrics(0), self.user32.GetSystemMetrics(1)],
        }


def copy_fixture(source, target):
    target.mkdir(parents=True)
    if source is None:
        return None
    database = source / "partsprice.db"
    if not database.is_file():
        raise AssertionError(f"Fixture database is missing: {database}")
    before = digest(database)
    connection = sqlite3.connect(f"file:{database.resolve().as_posix()}?mode=ro", uri=True)
    destination = sqlite3.connect(target / "partsprice.db")
    connection.backup(destination)
    destination.close()
    connection.close()
    connection = sqlite3.connect(target / "partsprice.db")
    pending_recovery = connection.execute("SELECT count(*) FROM drafts").fetchone()[0]
    if pending_recovery:
        connection.execute("BEGIN IMMEDIATE")
        connection.execute("DELETE FROM drafts")
        connection.commit()
    if connection.execute("PRAGMA quick_check").fetchone()[0] != "ok" or connection.execute("PRAGMA foreign_key_check").fetchall():
        raise AssertionError(f"Prepared fixture failed integrity checks: {database}")
    connection.close()
    backup_source = source / "backups"
    if backup_source.is_dir():
        backup_target = target / "backups"
        backup_target.mkdir()
        for path in backup_source.glob("*.db"):
            shutil.copyfile(path, backup_target / path.name)
    if digest(database) != before:
        raise AssertionError(f"Source fixture changed: {database}")
    return {"path": str(database.resolve()), "sha256_before": before, "sha256_after": digest(database), "pending_recovery_snapshots_removed_from_copy": pending_recovery, "prepared_copy_sha256": digest(target / "partsprice.db")}


def run_fixture(native, exe, task, source, output):
    data = output / "fixtures" / task
    result = {"task": task, "scope": "window_create_close_smoke_only", "source": copy_fixture(source, data)}
    process = None
    main = None
    try:
        with (output / f"{task}.stdout.txt").open("wb") as stdout, (output / f"{task}.stderr.txt").open("wb") as stderr:
            command = "--r2-t05-ui" if task == "R2-T05" else "--r1-ui-smoke"
            process = subprocess.Popen([str(exe), command, str(data.resolve())], stdout=stdout, stderr=stderr)
            main = native.wait_for_main(process)
            result["window"] = native.inspect(process.pid, main)
            if not result["window"]["input_present"] or not result["window"]["status_present"] or result["window"]["native_list_count"] != 1:
                raise AssertionError(f"Native controls are incomplete: {result['window']}")
            if result["window"]["other_visible_windows"]:
                raise AssertionError(f"Unexpected dialog blocks noninteractive smoke: {result['window']['other_visible_windows']}")
            if not native.user32.PostMessageW(main["handle"], 0x0010, 0, 0):
                raise ctypes.WinError(ctypes.get_last_error())
            result["exit_code"] = process.wait(timeout=10)
            if result["exit_code"] != 0:
                raise AssertionError(f"Application exit code is {result['exit_code']}")
        result["database_after"] = database_state(data / "partsprice.db")
        if result["database_after"]["quick_check"] != "ok" or result["database_after"]["foreign_key_check"] or result["database_after"]["drafts"] != 0:
            raise AssertionError(f"Database failed post-smoke checks or created an empty recovery snapshot: {result['database_after']}")
        result["process_exited"] = process.poll() is not None
        result["status"] = "PASS"
    except Exception as error:
        result["status"] = "FAIL"
        result["error"] = str(error)
        if process is not None and process.poll() is None:
            if main is not None:
                native.user32.PostMessageW(main["handle"], 0x0010, 0, 0)
                try:
                    process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    pass
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            result["cleanup"] = "test process terminated by runner"
    (output / f"{task}.json").write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--fixture", action="append", required=True, help="TASK=existing-fixture-directory; empty path creates a clean fixture")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Native UI smoke requires Windows")
    exe = args.exe.resolve()
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    output.mkdir(parents=True)
    fixtures = []
    tasks = set()
    for item in args.fixture:
        task, separator, directory = item.partition("=")
        if not separator or not task or task in tasks:
            parser.error("Fixture names must be unique TASK=directory entries")
        tasks.add(task)
        fixtures.append((task, Path(directory).resolve() if directory else None))
    native = WindowsSmoke()
    results = [run_fixture(native, exe, task, source, output) for task, source in fixtures]
    report = {
        "status": "PASS" if all(result["status"] == "PASS" for result in results) else "FAIL",
        "scope": "noninteractive window create/inspect/close only; no USER_UI scenario, HID, visual/DPI acceptance or benchmark",
        "exe": str(exe),
        "exe_sha256": digest(exe),
        "os": platform.platform(),
        "windows_version": list(sys.getwindowsversion()),
        "user_ui": "NOT_RUN",
        "benchmark": "NOT_RUN",
        "results": results,
    }
    path = output / "ui-smoke-report.json"
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"status": report["status"], "tasks": {result["task"]: result["status"] for result in results}, "report": str(path)}, ensure_ascii=False))
    if report["status"] != "PASS":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
