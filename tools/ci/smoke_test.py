#!/usr/bin/env python3
"""Smoke-test the *released ZIP*: extract it somewhere fresh, start the EXE, and
check that it really runs and really is portable.

    smoke_test.py --zip MinecraftOneClick-...-windows-x64.zip --out smoke-results

Gating checks (exit code 1 if any fails):
  1. the process is still running after --seconds (it did not crash on startup)
  2. it created its files inside the extracted folder's data/ directory
  3. (Windows) it did not create the OneClient URL-handler registry key, an
     autostart entry, or a Polyfrost folder under %APPDATA% / %LOCALAPPDATA%

Reported but not gating unless --require-window is given:
  * a visible top-level window owned by the process
  * a screenshot of the desktop (smoke-results/screenshot.png)

Everything else (Microsoft sign-in, downloading Minecraft) needs a real account
and cannot be exercised in CI.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

FOLDER = "Minecraft OneClick"
EXE = "MinecraftOneClick.exe"
PLACEHOLDER = "KEEP-THIS-FOLDER-NEXT-TO-THE-EXE.txt"
PROTOCOL_KEYS = [r"Software\Classes\oneclient", r"Software\Classes\oneclient-dev"]
RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
APPDATA_VARS = ["APPDATA", "LOCALAPPDATA"]


def host_snapshot() -> dict:
    snap: dict = {}
    for var in APPDATA_VARS:
        base = os.environ.get(var)
        if base:
            snap[f"%{var}%\\Polyfrost"] = (Path(base) / "Polyfrost").exists()
    if os.name != "nt":
        return snap

    import winreg

    def exists(path: str) -> bool:
        try:
            winreg.CloseKey(winreg.OpenKey(winreg.HKEY_CURRENT_USER, path))
            return True
        except FileNotFoundError:
            return False

    for key in PROTOCOL_KEYS:
        snap[f"HKCU\\{key}"] = exists(key)

    names = []
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_KEY) as run:
            index = 0
            while True:
                try:
                    names.append(winreg.EnumValue(run, index)[0])
                    index += 1
                except OSError:
                    break
    except FileNotFoundError:
        pass
    snap["HKCU\\Run values"] = sorted(names)
    return snap


def host_changes(before: dict, after: dict) -> list[str]:
    changes = []
    for key, was in before.items():
        now = after.get(key)
        if now != was:
            changes.append(f"{key}: {was!r} -> {now!r}")
    return changes


def visible_windows(pid: int) -> list[str]:
    if os.name != "nt":
        return []
    try:
        import ctypes
        from ctypes import wintypes

        user32 = ctypes.windll.user32
        titles: list[str] = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(hwnd, _lparam):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value == pid and user32.IsWindowVisible(hwnd):
                length = user32.GetWindowTextLengthW(hwnd)
                buffer = ctypes.create_unicode_buffer(length + 1)
                user32.GetWindowTextW(hwnd, buffer, length + 1)
                titles.append(buffer.value)
            return True

        user32.EnumWindows(visit, 0)
        return titles
    except Exception as err:  # reported, never fatal
        return [f"<window enumeration failed: {err}>"]


def screenshot(path: Path) -> bool:
    if os.name != "nt":
        return False
    script = (
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing;"
        "$b=[System.Windows.Forms.SystemInformation]::VirtualScreen;"
        "$bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height;"
        "$g=[System.Drawing.Graphics]::FromImage($bmp);"
        "$g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size);"
        f"$bmp.Save('{path}');"
    )
    try:
        subprocess.run(["powershell", "-NoProfile", "-Command", script], check=True, capture_output=True, timeout=60)
        return path.is_file()
    except Exception:
        return False


def kill_tree(proc: subprocess.Popen) -> None:
    if proc.poll() is not None:
        return
    if os.name == "nt":
        subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
    else:
        proc.kill()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        pass


def data_entries(folder: Path) -> list[str]:
    data = folder / "data"
    if not data.is_dir():
        return []
    return sorted(
        p.relative_to(data).as_posix()
        for p in data.rglob("*")
        if p.name != PLACEHOLDER
    )


def run(zip_path: Path, out: Path, seconds: float, require_window: bool) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="moc-smoke-"))
    result: dict = {"zip": zip_path.name, "checks": {}, "failures": [], "warnings": []}

    def fail(message: str) -> None:
        result["failures"].append(message)

    try:
        with zipfile.ZipFile(zip_path) as archive:
            archive.extractall(work)
        folder = work / FOLDER
        exe = folder / EXE
        if not exe.is_file():
            fail(f"{FOLDER}/{EXE} is not in the ZIP")
            return result
        if os.name != "nt":
            exe.chmod(0o755)

        before = host_snapshot()
        started = time.monotonic()
        proc = subprocess.Popen([str(exe)], cwd=folder, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        result["pid"] = proc.pid
        result["checks"]["started"] = True

        windows: list[str] = []
        try:
            while time.monotonic() - started < seconds:
                time.sleep(0.5)
                code = proc.poll()
                if code is not None:
                    result["exit_code"] = code
                    fail(f"the EXE exited by itself after {time.monotonic() - started:.1f}s with exit code {code}")
                    break
                windows = visible_windows(proc.pid) or windows
            else:
                result["checks"]["still_running_after_s"] = round(time.monotonic() - started, 1)

            alive = proc.poll() is None
            result["checks"]["alive"] = alive
            result["windows"] = windows
            result["checks"]["window_found"] = bool(windows)
            if alive:
                result["checks"]["screenshot"] = screenshot(out / "screenshot.png")
                if not windows:
                    (result["failures"] if require_window else result["warnings"]).append(
                        "no visible window was found for the process"
                    )
        finally:
            kill_tree(proc)

        entries = data_entries(folder)
        result["data_entries"] = entries[:50]
        result["checks"]["portable_data_created"] = bool(entries)
        if not entries:
            fail("nothing was created in the data/ folder: portable mode is not in effect, or startup never got that far")

        changes = host_changes(before, host_snapshot())
        result["host_changes"] = changes
        result["checks"]["no_registry_or_appdata_changes"] = not changes
        for change in changes:
            fail(f"portable mode leaked outside its folder: {change}")

        logs = folder / "data" / "logs"
        if logs.is_dir():
            shutil.copytree(logs, out / "logs", dirs_exist_ok=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return result


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--zip", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--seconds", type=float, default=30.0)
    ap.add_argument("--require-window", action="store_true")
    args = ap.parse_args()

    result = run(Path(args.zip), Path(args.out), args.seconds, args.require_window)
    result["passed"] = not result["failures"]
    Path(args.out, "smoke-test-result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")

    print(json.dumps(result, indent=2))
    for warning in result["warnings"]:
        print(f"WARNING: {warning}")
    for failure in result["failures"]:
        print(f"FAILED: {failure}")
    print("SMOKE TEST " + ("PASSED" if result["passed"] else "FAILED"))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
