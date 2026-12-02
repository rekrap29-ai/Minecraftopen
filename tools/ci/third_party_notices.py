#!/usr/bin/env python3
"""Generate THIRD_PARTY_NOTICES.txt: every Rust crate that ends up in the build,
with its licence expression and the licence text(s) shipped in its own source.

Runs `cargo metadata` for the given target, so only crates that are really part
of that build are listed. Workspace members (the OneClient/OneLauncher code
itself) are GPL-3.0-only and covered by the LICENSE file instead.

Usage: third_party_notices.py --repo-root . --out THIRD_PARTY_NOTICES.txt
       third_party_notices.py --metadata metadata.json ...   (offline / tests)
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-pc-windows-msvc"
LICENSE_FILE = re.compile(
    r"^(licen[sc]e|copying|unlicen[sc]e|notice)([-_.].*)?$", re.IGNORECASE
)

# Bundled non-code assets with their own licence files in the repository.
ASSET_LICENSES = [
    ("Poppins font (SIL Open Font License 1.1)", "packages/oneclient_app/assets/fonts/Poppins/OFL.txt"),
    ("JetBrains Mono font (SIL Open Font License 1.1)", "packages/oneclient_app/assets/fonts/JetBrainsMono/OFL.txt"),
]

ASSET_NOTES = """\
Other bundled assets
--------------------
* "Minecraft" typeface files and the Steve/Alex head images used inside the
  launcher interface come from the upstream OneClient/OneLauncher source tree.
  That tree does not ship a separate licence file for them. Minecraft is a
  trademark of Mojang Synergies AB / Microsoft; this project is not affiliated
  with, endorsed by, or sponsored by Mojang or Microsoft.
* Icons and Polyfrost branding in the upstream tree are "All rights reserved,
  Copyright (C) 2022~CURRENT Polyfrost" (see ATTRIBUTION.md).
"""


def run_metadata(repo_root: Path) -> dict:
    cmd = [
        "cargo", "metadata", "--format-version", "1", "--locked",
        "--filter-platform", TARGET,
    ]
    out = subprocess.run(cmd, cwd=repo_root, check=True, capture_output=True, text=True)
    return json.loads(out.stdout)


def reachable_packages(meta: dict) -> list[dict]:
    """Packages in the resolved dependency graph for the target, minus workspace members."""
    by_id = {pkg["id"]: pkg for pkg in meta["packages"]}
    resolve = meta.get("resolve")
    ids = {node["id"] for node in resolve["nodes"]} if resolve else set(by_id)
    workspace = set(meta.get("workspace_members", []))
    chosen = [by_id[i] for i in ids if i in by_id and i not in workspace]
    return sorted(chosen, key=lambda p: (p["name"].lower(), p["version"]))


def is_license_file(path: Path) -> bool:
    if not path.is_file():
        return False
    if path.suffix.lower() in {"", ".md", ".txt", ".rst"}:
        return bool(LICENSE_FILE.match(path.stem if path.suffix else path.name))
    # GPL-style "COPYING.LESSER"; but never source files such as license_gen.rs
    return bool(re.match(r"^copying\.[a-z]+$", path.name, re.IGNORECASE))


def license_files(pkg: dict) -> list[Path]:
    root = Path(pkg["manifest_path"]).parent
    if not root.is_dir():
        return []
    return [path for path in sorted(root.iterdir()) if is_license_file(path)]


def build_notice(packages: list[dict], repo_root: Path) -> tuple[str, dict]:
    texts: dict[str, dict] = {}  # digest -> {"text": str, "crates": [..]}
    missing: list[str] = []
    listing: list[str] = []

    for pkg in packages:
        label = f'{pkg["name"]} {pkg["version"]}'
        expr = pkg.get("license") or (f'see {pkg["license_file"]}' if pkg.get("license_file") else "UNSPECIFIED")
        repo = pkg.get("repository") or ""
        listing.append(f"* {label} - {expr}" + (f" - {repo}" if repo else ""))

        files = license_files(pkg)
        if not files:
            missing.append(f"{label} ({expr})")
            continue
        for path in files:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            if not text:
                continue
            digest = hashlib.sha256(re.sub(r"\s+", " ", text).encode()).hexdigest()
            entry = texts.setdefault(digest, {"text": text, "crates": []})
            if label not in entry["crates"]:
                entry["crates"].append(label)

    out = [
        "THIRD-PARTY NOTICES - Minecraft OneClick",
        "=" * 60,
        "",
        "Minecraft OneClick is a modified version of OneClient / OneLauncher by",
        "Polyfrost and contributors, licensed GPL-3.0-only (see LICENSE).",
        "It is built from the open-source Rust libraries listed below, each under",
        "its own licence. The licence texts follow the list.",
        "",
        f"Rust libraries in this build ({len(packages)}):",
        "",
        *listing,
        "",
    ]

    for title, rel in ASSET_LICENSES:
        path = repo_root / rel
        if path.is_file():
            out += ["", "=" * 60, title, "=" * 60, "", path.read_text(encoding="utf-8", errors="replace").strip(), ""]

    out += ["", ASSET_NOTES]

    out += ["", "=" * 60, "Licence texts for the Rust libraries", "=" * 60]
    for entry in sorted(texts.values(), key=lambda e: e["crates"][0].lower()):
        out += ["", "-" * 60, "Used by: " + ", ".join(entry["crates"]), "-" * 60, "", entry["text"], ""]

    if missing:
        out += [
            "", "=" * 60, "Libraries whose source ships no separate licence file", "=" * 60,
            "These declare the licence below in their package metadata; the standard",
            "text of that licence applies (https://spdx.org/licenses/).", "",
            *[f"* {m}" for m in missing], "",
        ]

    stats = {"crates": len(packages), "licence_texts": len(texts), "without_file": missing}
    return "\n".join(out) + "\n", stats


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo-root", default=".")
    ap.add_argument("--out", required=True)
    ap.add_argument("--metadata", help="use a saved `cargo metadata` JSON instead of running cargo")
    args = ap.parse_args()

    root = Path(args.repo_root).resolve()
    meta = json.loads(Path(args.metadata).read_text()) if args.metadata else run_metadata(root)
    packages = reachable_packages(meta)
    if not packages:
        print("error: no third-party packages found; refusing to write an empty notice", file=sys.stderr)
        return 1

    text, stats = build_notice(packages, root)
    Path(args.out).write_text(text, encoding="utf-8")
    print(f"wrote {args.out}: {stats['crates']} crates, {stats['licence_texts']} distinct licence texts")
    if stats["without_file"]:
        print(f"note: {len(stats['without_file'])} crates ship no licence file (listed in the notice):")
        for item in stats["without_file"]:
            print(f"  - {item}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
