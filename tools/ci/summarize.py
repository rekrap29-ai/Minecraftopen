#!/usr/bin/env python3
"""Write a short Markdown report of what a CI run actually verified (for the
GitHub job summary). Reads the JSON written by package.py and smoke_test.py."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


def mark(ok) -> str:
    return "PASS" if ok else "FAIL"


def build(package: dict | None, smoke: dict | None) -> str:
    lines = ["## Minecraft OneClick - what this run verified", ""]
    if not package:
        lines += ["**No ZIP was produced** - see the failed step above.", ""]
        return "\n".join(lines)

    exe = package["exe"]
    lines += [
        f"**ZIP:** `{package['zip']}` ({package['bytes'] / 1e6:.1f} MB)  ",
        f"**SHA-256:** `{package['sha256']}`",
        "",
        "| Check | Result |",
        "|---|---|",
        f"| EXE is a Windows x64 program | {mark(exe['machine'] == 'x64')} |",
        f"| EXE does not ask for administrator rights | {mark(not exe['asks_for_admin'])} |",
        f"| Every VC++ runtime DLL the EXE imports ships beside it ({', '.join(exe['vc_runtime_imports']) or 'none needed'}) | PASS |",
        "| LICENSE, ATTRIBUTION, CHANGES, third-party notices, SOURCE.txt included | PASS |",
    ]
    if smoke is None:
        lines += ["| Start-up smoke test | NOT RUN |"]
    else:
        checks = smoke.get("checks", {})
        lines += [
            f"| EXE started from the extracted ZIP and kept running ({checks.get('still_running_after_s', '?')} s) | {mark(checks.get('alive'))} |",
            f"| It created its files inside `data/` beside the EXE | {mark(checks.get('portable_data_created'))} |",
            f"| No registry URL-handler / autostart entry, no `%APPDATA%` folder created | {mark(checks.get('no_registry_or_appdata_changes'))} |",
            f"| A visible window appeared | {'PASS' if checks.get('window_found') else 'not detected (see screenshot)'} |",
        ]
        if smoke.get("failures"):
            lines += ["", "**Failures:**", *[f"- {f}" for f in smoke["failures"]]]
        if smoke.get("warnings"):
            lines += ["", "**Warnings:**", *[f"- {w}" for w in smoke["warnings"]]]
    lines += [
        "",
        "_Not verifiable in CI: Microsoft sign-in, downloading Minecraft, and actually "
        "playing. That needs a real Minecraft: Java Edition account._",
        "",
    ]
    return "\n".join(lines)


def load(path: str | None):
    if path and Path(path).is_file():
        return json.loads(Path(path).read_text(encoding="utf-8"))
    return None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--package")
    ap.add_argument("--smoke")
    args = ap.parse_args()
    print(build(load(args.package), load(args.smoke)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
