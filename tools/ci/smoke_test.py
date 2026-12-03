#!/usr/bin/env python3
"""Smoke-test the *released ZIP*: extract it somewhere fresh, start the EXE, and
check that it really runs and really is portable.

    smoke_test.py --zip MinecraftOneClick-...-windows-x64.zip --out smoke-results

Gating checks (exit code 1 if any fails):
  1. the process is still running after --seconds (it did not crash on startup)
  2. it created its files inside the extracted folder (config/ beside the EXE),
     and never in a data/ folder
  3. (Windows) it did not create the OneClient URL-handler registry key, an
     autostart entry, or a Polyfrost folder under %APPDATA% / %LOCALAPPDATA%

With --transferred-folders a stand-in for a copied OneClient folder (metadata/ and
clusters/, see make_fixture.py) is placed beside the EXE before it starts. Then also:
  4. every file in it is still there afterwards, with the same contents
  5. the launcher adopted the copied instances instead of creating its own copy
  6. no second assets/libraries/versions/java tree appeared beside the EXE

Reported but not gating unless --require-window is given:
  * a visible top-level window owned by the process
  * a screenshot of the desktop (smoke-results/screenshot.png)

Everything else (Microsoft sign-in, downloading Minecraft) needs a real account
and cannot be exercised in CI.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

FOLDER = "Minecraft OneClick"
EXE = "MinecraftOneClick.exe"
# Folders the launcher is allowed to create beside the EXE. A second assets/, libraries/,
# versions/ or java/ here would mean it ignored the metadata/ folder it was given.
ROOT_FOLDERS_OK = {"config", "metadata", "clusters", "shared", ".minecraft", ".trash", ".import", ".reset-backups"}
DUPLICATE_TREES = {"assets", "libraries", "versions", "java", "natives", "packages", "caches", "data"}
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


def file_hashes(root: Path) -> dict[str, str]:
    """sha256 of every file under root, keyed by its path relative to root's parent."""
    hashes: dict[str, str] = {}
    if not root.is_dir():
        return hashes
    for path in sorted(root.rglob("*")):
        if path.is_file():
            hashes[path.relative_to(root.parent).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    return hashes


def all_paths(folder: Path) -> set[str]:
    """Every path in the extracted folder, except the big EXE and DLLs that were shipped."""
    return {p.relative_to(folder).as_posix() for p in folder.rglob("*")}


def compare_fixture(before: dict[str, str], after: dict[str, str]) -> tuple[list[str], list[str]]:
    """(failures, warnings). A deleted or rewritten file is a failure; the launcher's own
    bookkeeping files (names starting with a dot, and metadata/caches/) may be touched, which is only a warning."""
    failures: list[str] = []
    warnings: list[str] = []
    for rel, digest in before.items():
        now = after.get(rel)
        # The launcher refreshes its own downloaded lists in metadata/caches/ (the first CI run
        # saw it replace caches/versions.json); those are not game or player files.
        bookkeeping = Path(rel).name.startswith(".") or rel.startswith("metadata/caches/")
        if now is None:
            (warnings if bookkeeping else failures).append(f"{rel} was deleted")
        elif now != digest:
            (warnings if bookkeeping else failures).append(f"{rel} was rewritten")
    return failures, warnings


def adopted_instances(db: Path) -> list[dict] | None:
    """Rows of the launcher's cluster table, or None when the database cannot be read."""
    if not db.is_file():
        return None
    try:
        con = sqlite3.connect(db.resolve().as_uri() + "?mode=ro", uri=True, timeout=5)
        try:
            cur = con.execute("select folder_name, mc_version, mc_loader_version from clusters")
            return [{"folder": r[0], "mc_version": r[1], "loader_version": r[2]} for r in cur.fetchall()]
        finally:
            con.close()
    except sqlite3.Error:
        return None


def run(zip_path: Path, out: Path, seconds: float, require_window: bool, transferred: bool = False) -> dict:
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

        fixture_before: dict[str, str] = {}
        if transferred:
            sys.path.insert(0, str(Path(__file__).resolve().parent))
            import make_fixture

            make_fixture.build(folder)
            fixture_before = {**file_hashes(folder / "metadata"), **file_hashes(folder / "clusters")}
            result["fixture_files"] = len(fixture_before)
        paths_before = all_paths(folder)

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

        created = sorted(all_paths(folder) - paths_before)
        result["data_entries"] = created[:50]
        in_config = [p for p in created if p == "config" or p.startswith("config/")]
        result["checks"]["portable_data_created"] = bool(in_config)
        if not in_config:
            fail("nothing was created in the config/ folder beside the EXE: portable mode is not in effect, or startup never got that far")
        if (folder / "data").exists() and not transferred:
            fail("a data/ folder appeared: the launcher is not using the metadata/ and clusters/ layout beside the EXE")
        if transferred and (folder / "data").exists():
            fail("a data/ folder appeared next to the copied metadata/ and clusters/ folders")

        stray = sorted(
            name for name in os.listdir(folder)
            if (folder / name).is_dir() and name in DUPLICATE_TREES
        )
        result["checks"]["no_duplicate_trees"] = not stray
        for name in stray:
            fail(f"a second '{name}' folder appeared beside the EXE instead of using metadata/")

        if transferred:
            after = {**file_hashes(folder / "metadata"), **file_hashes(folder / "clusters")}
            lost, touched = compare_fixture(fixture_before, after)
            result["checks"]["copied_files_untouched"] = not lost
            result["files_changed_by_launcher_bookkeeping"] = touched
            for line in lost:
                fail(f"a copied file was not left alone: {line}")
            for line in touched:
                result["warnings"].append(f"launcher bookkeeping file: {line}")

            rows = adopted_instances(folder / "user_data.db") or adopted_instances(folder / "config" / "user_data.db")
            result["adopted_instances"] = rows
            adopted = {row["folder"] for row in rows or []}
            result["checks"]["copied_instances_adopted"] = "Simply Optimized new one (2)" in adopted
            if "Simply Optimized new one (2)" not in adopted:
                fail("the launcher did not adopt the copied instance 'Simply Optimized new one (2)'"
                     + ("" if rows is not None else " (its database could not be read)"))

        changes = host_changes(before, host_snapshot())
        result["host_changes"] = changes
        result["checks"]["no_registry_or_appdata_changes"] = not changes
        for change in changes:
            fail(f"portable mode leaked outside its folder: {change}")

        logs = folder / "config" / "logs"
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
    ap.add_argument("--transferred-folders", action="store_true",
                    help="place a stand-in for a copied OneClient metadata/ and clusters/ beside the EXE first")
    args = ap.parse_args()

    result = run(Path(args.zip), Path(args.out), args.seconds, args.require_window, args.transferred_folders)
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
