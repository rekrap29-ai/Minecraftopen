#!/usr/bin/env python3
"""Assemble the portable "Minecraft OneClick" folder and ZIP.

    package.py --exe target/release/oneclient_app.exe --out dist \
               --notices THIRD_PARTY_NOTICES.txt --commit <sha> --source-url <url>

Layout of the ZIP (one top-level folder):

    Minecraft OneClick/
        MinecraftOneClick.exe
        vcruntime140.dll ...            app-local Visual C++ runtime
        data/                           all settings, accounts, game files
        README.txt LICENSE ATTRIBUTION.md CHANGES-MINECRAFT-ONECLICK.md
        THIRD_PARTY_NOTICES.txt SOURCE.txt

The script refuses to produce a ZIP unless the EXE is a Windows x64 program and
every Visual C++ runtime DLL it imports is present beside it.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pe_info  # noqa: E402

FOLDER_NAME = "Minecraft OneClick"
EXE_NAME = "MinecraftOneClick.exe"
DATA_PLACEHOLDER = "KEEP-THIS-FOLDER-NEXT-TO-THE-EXE.txt"
DOCS = ["LICENSE", "ATTRIBUTION.md", "CHANGES-MINECRAFT-ONECLICK.md"]

VSWHERE = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / (
    r"Microsoft Visual Studio\Installer\vswhere.exe"
)
CRT_PATTERN = r"VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\*.dll"


class PackagingError(RuntimeError):
    pass


def find_crt_dir() -> Path:
    if not VSWHERE.is_file():
        raise PackagingError(f"vswhere not found at {VSWHERE}; pass --crt-dir")
    out = subprocess.run(
        [str(VSWHERE), "-latest", "-products", "*", "-find", CRT_PATTERN],
        capture_output=True, text=True, check=True,
    ).stdout
    dirs = {Path(line).parent for line in out.splitlines() if line.strip()}
    if not dirs:
        raise PackagingError(f"vswhere found nothing matching {CRT_PATTERN}")
    return sorted(dirs, key=lambda p: p.parts)[-1]


def cargo_version(repo_root: Path) -> str:
    text = (repo_root / "Cargo.toml").read_text(encoding="utf-8")
    block = re.search(r"\[workspace\.package\](.*?)(?:\n\[|\Z)", text, re.S)
    match = re.search(r'^\s*version\s*=\s*"([^"]+)"', block.group(1) if block else "", re.M)
    if not match:
        raise PackagingError("could not read the workspace version from Cargo.toml")
    return match.group(1)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_exe(exe: Path, folder: Path) -> dict:
    """Hard failures: not x64. Soft (reported) failure: could not read the import table."""
    raw = exe.read_bytes()
    info = pe_info.parse_pe(raw)
    if b"requireAdministrator" in raw or b"highestAvailable" in raw:
        raise PackagingError(f"{exe.name} carries a manifest that asks for administrator rights")
    if not info.is_x64:
        raise PackagingError(
            f"{exe.name} is not a Windows x64 executable (machine=0x{info.machine:04x})"
        )
    shipped = {p.name.lower() for p in folder.iterdir() if p.is_file()}
    missing = [dll for dll in info.vc_runtime_imports if dll not in shipped]
    if missing:
        raise PackagingError(
            "the EXE imports Visual C++ runtime DLLs that are not shipped beside it: "
            + ", ".join(missing)
        )
    return {
        "machine": "x64",
        "asks_for_admin": False,
        "vc_runtime_imports": info.vc_runtime_imports,
        "all_imports": info.imports,
    }


def render(template: Path, **values: str) -> str:
    return template.read_text(encoding="utf-8").format(**values)


def stage(args: argparse.Namespace, repo_root: Path, out: Path, version: str) -> Path:
    exe = Path(args.exe)
    if not exe.is_file() or exe.stat().st_size < 1_000_000:
        raise PackagingError(f"{exe} is missing or implausibly small")

    folder = out / FOLDER_NAME
    if folder.exists():
        shutil.rmtree(folder)
    (folder / "data").mkdir(parents=True)

    shutil.copy2(exe, folder / EXE_NAME)

    crt_dir = Path(args.crt_dir) if args.crt_dir else find_crt_dir()
    dlls = sorted(crt_dir.glob("*.dll"))
    if not dlls:
        raise PackagingError(f"no DLLs in {crt_dir}")
    for dll in dlls:
        shutil.copy2(dll, folder / dll.name)

    for name in DOCS:
        source = repo_root / name
        if not source.is_file():
            raise PackagingError(f"required licence/attribution file is missing: {name}")
        shutil.copy2(source, folder / name)

    notices = Path(args.notices)
    if not notices.is_file():
        raise PackagingError(f"third-party notices not found: {notices}")
    shutil.copy2(notices, folder / "THIRD_PARTY_NOTICES.txt")

    templates = Path(__file__).resolve().parent / "templates"
    values = {"version": version, "commit": args.commit, "source_url": args.source_url}
    (folder / "README.txt").write_text(render(templates / "README-portable.txt", **values), encoding="utf-8", newline="\r\n")
    (folder / "SOURCE.txt").write_text(render(templates / "SOURCE.txt", **values), encoding="utf-8", newline="\r\n")
    (folder / "data" / DATA_PLACEHOLDER).write_text(
        "Minecraft OneClick keeps all of its settings and game files in this folder.\r\n"
        "Keep the 'data' folder next to MinecraftOneClick.exe.\r\n",
        encoding="utf-8",
    )
    return folder


def make_zip(folder: Path, zip_path: Path) -> None:
    if zip_path.exists():
        zip_path.unlink()
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        archive.write(folder, f"{folder.name}/")
        for path in sorted(folder.rglob("*")):
            arcname = f"{folder.name}/{path.relative_to(folder).as_posix()}"
            if path.is_dir():
                archive.write(path, arcname + "/")
            else:
                archive.write(path, arcname)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--exe", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--notices", required=True)
    ap.add_argument("--repo-root", default=".")
    ap.add_argument("--crt-dir", help="folder with the VC++ runtime DLLs (default: found via vswhere)")
    ap.add_argument("--version", help="default: workspace version from Cargo.toml")
    ap.add_argument("--commit", default="unknown")
    ap.add_argument("--source-url", default="(see the repository this ZIP was built from)")
    args = ap.parse_args()

    repo_root = Path(args.repo_root).resolve()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)

    try:
        base = args.version or cargo_version(repo_root)
        short = args.commit[:7] if args.commit and args.commit != "unknown" else ""
        version = f"{base}-{short}" if short and not args.version else base
        folder = stage(args, repo_root, out, version)
        report = verify_exe(folder / EXE_NAME, folder)
    except (PackagingError, ValueError, OSError, subprocess.CalledProcessError) as err:
        print(f"PACKAGING FAILED: {err}", file=sys.stderr)
        return 1

    zip_path = out / f"MinecraftOneClick-{version}-windows-x64.zip"
    make_zip(folder, zip_path)

    checksum = sha256(zip_path)
    (out / "SHA256SUMS.txt").write_text(f"{checksum}  {zip_path.name}\n", encoding="utf-8")
    result = {
        "zip": zip_path.name,
        "sha256": checksum,
        "bytes": zip_path.stat().st_size,
        "version": version,
        "exe": report,
        "files": sorted(p.relative_to(folder).as_posix() for p in folder.rglob("*") if p.is_file()),
    }
    (out / "package-result.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(f"packaged {zip_path.name} ({result['bytes'] / 1e6:.1f} MB)")
    print(f"  sha256 {checksum}")
    print(f"  x64 verified; VC++ runtime imports shipped: {', '.join(report['vc_runtime_imports']) or 'none'}")
    print(f"zip_path={zip_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
