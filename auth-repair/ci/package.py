#!/usr/bin/env python3
"""Check the built EXE and put it in the download ZIP.

    package.py --exe target/release/OneClientAuthRepair.exe --out dist \
               --repo-root .. --commit <sha> --source-url <url>

Refuses to produce a ZIP unless the file is a Windows x64 program of a believable
size that does not ask for administrator rights.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import struct
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent
FOLDER = "OneClient Auth Repair"
EXE_NAME = "OneClientAuthRepair.exe"
MIN_SIZE = 1_000_000


class PackagingError(RuntimeError):
    pass


def check_exe(data: bytes) -> None:
    if data[:2] != b"MZ":
        raise PackagingError("not a Windows program (no MZ header)")
    (pe,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe:pe + 4] != b"PE\0\0":
        raise PackagingError("not a Windows program (no PE signature)")
    (machine,) = struct.unpack_from("<H", data, pe + 4)
    (magic,) = struct.unpack_from("<H", data, pe + 24)
    if machine != 0x8664 or magic != 0x20B:
        raise PackagingError(f"not a Windows x64 program (machine 0x{machine:04x})")
    if len(data) < MIN_SIZE:
        raise PackagingError(f"only {len(data)} bytes: too small to be the real program")
    if b"requireAdministrator" in data or b"highestAvailable" in data:
        raise PackagingError("the program asks for administrator rights")


def cargo_version() -> str:
    text = (PROJECT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    if not match:
        raise PackagingError("no version in Cargo.toml")
    return match.group(1)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--repo-root", required=True, type=Path)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--source-url", required=True)
    args = ap.parse_args()

    data = args.exe.read_bytes()
    check_exe(data)
    version = cargo_version()
    short = args.commit[:7]
    args.out.mkdir(parents=True, exist_ok=True)

    readme = (PROJECT / "templates" / "README.txt").read_text(encoding="utf-8")
    source = (
        "OneClient Auth Repair - source\n\n"
        f"Built from commit {args.commit}\n{args.source_url}\n\n"
        "The source of this program is the auth-repair/ folder of that repository.\n"
        "GPL-3.0-only. The licence text is in LICENSE.\n"
    )
    zip_path = args.out / f"OneClientAuthRepair-{version}-{short}-windows-x64.zip"
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr(f"{FOLDER}/{EXE_NAME}", data)
        z.writestr(f"{FOLDER}/README.txt", readme.replace("{version}", version))
        z.writestr(f"{FOLDER}/SOURCE.txt", source)
        z.write(args.repo_root / "LICENSE", f"{FOLDER}/LICENSE")

    digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
    (args.out / "SHA256SUMS.txt").write_text(f"{digest}  {zip_path.name}\n", encoding="utf-8")
    result = {
        "version": version,
        "zip": zip_path.name,
        "zip_bytes": zip_path.stat().st_size,
        "exe_bytes": len(data),
        "sha256": digest,
        "machine": "x86-64",
        "asks_for_admin": False,
    }
    (args.out / "package-result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(json.dumps(result, indent=2))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except PackagingError as err:
        print(f"PACKAGING FAILED: {err}", file=sys.stderr)
        sys.exit(1)
