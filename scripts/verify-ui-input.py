from pathlib import Path
import argparse
import ctypes
from ctypes import wintypes
import json
import sqlite3
import subprocess
import time

EM_GETLIMITTEXT = 0x00D5
WM_CLOSE = 0x0010
WM_COMMAND = 0x0111
ID_RECENT = 1151
ID_OK = 1


class Native:
    def __init__(self):
        self.user32 = ctypes.WinDLL("user32", use_last_error=True)
        self.enum_proc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
        self.user32.EnumWindows.argtypes = [self.enum_proc, wintypes.LPARAM]
        self.user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
        self.user32.GetWindowThreadProcessId.restype = wintypes.DWORD
        self.user32.GetWindowTextLengthW.argtypes = [wintypes.HWND]
        self.user32.GetWindowTextLengthW.restype = ctypes.c_int
        self.user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        self.user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
        self.user32.GetClassNameW.restype = ctypes.c_int
        self.user32.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
        self.user32.GetDlgItem.restype = wintypes.HWND
        self.user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        self.user32.SendMessageW.restype = ctypes.c_ssize_t
        self.user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        self.user32.PostMessageW.restype = wintypes.BOOL
        self.user32.SetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPCWSTR]
        self.user32.SetWindowTextW.restype = wintypes.BOOL

    def class_name(self, window):
        buffer = ctypes.create_unicode_buffer(256)
        self.user32.GetClassNameW(window, buffer, len(buffer))
        return buffer.value

    def text(self, window):
        buffer = ctypes.create_unicode_buffer(self.user32.GetWindowTextLengthW(window) + 1)
        self.user32.GetWindowTextW(window, buffer, len(buffer))
        return buffer.value

    def windows(self, process_id=None, main_class=None):
        found = []

        def visit(window, _):
            owner = wintypes.DWORD()
            self.user32.GetWindowThreadProcessId(window, ctypes.byref(owner))
            if (process_id is None or owner.value == process_id) and (main_class is None or self.class_name(window) == main_class):
                found.append((window, owner.value))
            return True

        callback = self.enum_proc(visit)
        self.user32.EnumWindows(callback, 0)
        return found

    def wait_main(self, process, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError(f"Application exited before creating a window: {process.returncode}")
            windows = self.windows(process.pid, "PartsPriceWindow")
            if windows:
                return windows[0][0]
            time.sleep(0.05)
        raise RuntimeError("Main window was not created")

    def metadata(self, window, process_id):
        editor = self.user32.GetDlgItem(window, 1201)
        return {
            "process_id": process_id,
            "window": window,
            "editor": editor,
            "limit": self.user32.SendMessageW(editor, EM_GETLIMITTEXT, 0, 0) if editor else None,
            "text_length": self.user32.GetWindowTextLengthW(editor) if editor else None,
        }


def inspect_existing(native):
    result = [native.metadata(window, process_id) for window, process_id in native.windows(main_class="PartsPriceWindow")]
    print(json.dumps({"windows": result}, ensure_ascii=True))


def run_test(args):
    output = args.output.resolve()
    report_path = args.report.resolve()
    if output.exists() or report_path.exists():
        raise SystemExit("Refusing to overwrite test directory or report")
    exe = args.exe.resolve()
    subprocess.run([str(exe), "--r0-t07-init", str(output)], check=True, capture_output=True, timeout=30)
    connection = sqlite3.connect(output / "partsprice.db")
    connection.execute("INSERT INTO recent_requests(id, raw_request, created_utc) VALUES(?, ?, ?)", (bytes(range(16)), ";", 1))
    connection.commit()
    connection.close()
    native = Native()
    expected = "620316600;1"
    process = None
    report = {"status": "FAIL", "expected_text": expected, "scenario": "recent one-character invalid request; EM_GETLIMITTEXT and full editor write/read regression"}
    try:
        process = subprocess.Popen([str(exe), "--r1-ui-smoke", str(output)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        main = native.wait_main(process)
        time.sleep(1)
        editor = native.user32.GetDlgItem(main, 1201)
        report["initial"] = native.metadata(main, process.pid)
        native.user32.PostMessageW(main, WM_COMMAND, ID_RECENT, 0)
        deadline = time.monotonic() + 5
        forms = []
        while time.monotonic() < deadline:
            forms = native.windows(process.pid, "PartsPricePropertyForm")
            if forms:
                break
            time.sleep(0.05)
        if not forms:
            raise RuntimeError("Recent-requests form did not open")
        native.user32.SendMessageW(forms[0][0], WM_COMMAND, ID_OK, 0)
        time.sleep(1)
        report["after_recent_text"] = native.text(editor)
        report["after_recent"] = native.metadata(main, process.pid)
        restored = ctypes.create_unicode_buffer(expected)
        report["set_text_result"] = bool(native.user32.SetWindowTextW(editor, restored))
        report["set_text_error"] = ctypes.get_last_error()
        report["actual_text"] = native.text(editor)
        report["final"] = native.metadata(main, process.pid)
        report["status"] = "PASS" if report["actual_text"] == expected and report["after_recent"]["limit"] >= 52_000 and report["final"]["limit"] >= 52_000 else "FAIL"
        native.user32.PostMessageW(main, WM_CLOSE, 0, 0)
        report["exit_code"] = process.wait(timeout=10)
    finally:
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=True))
    raise SystemExit(0 if report["status"] == "PASS" and report.get("exit_code") == 0 else 2)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--inspect-existing", action="store_true")
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    native = Native()
    if args.inspect_existing:
        inspect_existing(native)
        return
    if not args.exe or not args.output or not args.report:
        parser.error("--exe, --output and --report are required")
    run_test(args)


if __name__ == "__main__":
    main()
