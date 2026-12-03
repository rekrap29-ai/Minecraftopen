#!/usr/bin/env python3
"""Build a small stand-in for an OneClient folder copied from another computer.

    make_fixture.py DEST

DEST is the folder that holds the portable EXE. The script creates `metadata/` and
`clusters/` inside it with the same layout a real OneClient folder has:

    metadata/{assets,caches,java,libraries,natives,packages,versions}
    clusters/<instance>/{.instance.json, .dedicated_directory, mods, saves, ...}

The files are tiny and invented (no Mojang, Fabric or player data), but the names, the
folder structure and the JSON shapes match the real thing, which is what the launcher's
path handling and its adoption of existing instances depend on.
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

MC = "1.21.11"
LOADER = "0.20.1"
PROFILE_ID = f"{MC}-{LOADER}"
PACK = "Simply Optimized new one (2)"


def write(path: Path, data: bytes | str) -> bytes:
    path.parent.mkdir(parents=True, exist_ok=True)
    raw = data.encode("utf-8") if isinstance(data, str) else data
    path.write_bytes(raw)
    return raw


def build(dest: Path) -> list[Path]:
    """Create the tree under `dest`; returns every file written."""
    meta = dest / "metadata"
    clusters = dest / "clusters"

    asset = b"fake sound"
    asset_hash = hashlib.sha1(asset).hexdigest()
    library = b"fake library"
    client = b"fake client jar"

    profile = {
        "id": PROFILE_ID,
        "type": "release",
        "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
        "assets": "29",
        "assetIndex": {"id": "29", "sha1": "", "size": 0, "totalSize": 0, "url": ""},
        "javaVersion": {"component": "java-runtime-delta", "majorVersion": 21},
        "downloads": {"client": {"sha1": hashlib.sha1(client).hexdigest(), "size": len(client), "url": ""}},
        "libraries": [
            {
                "name": "example:lib:1.0",
                "downloads": {"artifact": {"path": "example/lib/1.0/lib-1.0.jar", "sha1": hashlib.sha1(library).hexdigest(),
                                           "size": len(library), "url": ""}},
                "downloadable": True,
                "include_in_classpath": True,
            },
            {"name": f"net.fabricmc:fabric-loader:{LOADER}", "downloads": None, "downloadable": True,
             "include_in_classpath": True},
        ],
    }

    written: list[Path] = []

    def put(path: Path, data: bytes | str) -> None:
        write(path, data)
        written.append(path)

    for loader in ("0.19.5", LOADER):
        pid = f"{MC}-{loader}"
        body = json.dumps({**profile, "id": pid}, indent=2)
        put(meta / "versions" / pid / f"{pid}.fabric.json", body)
        put(meta / "versions" / pid / f"{pid}.jar", client)

    put(meta / "assets" / "indexes" / "29.json",
        json.dumps({"objects": {"minecraft/sounds/x.ogg": {"hash": asset_hash, "size": len(asset)}}}))
    put(meta / "assets" / "objects" / asset_hash[:2] / asset_hash, asset)
    put(meta / "libraries" / "example" / "lib" / "1.0" / "lib-1.0.jar", library)
    put(meta / "libraries" / "net" / "fabricmc" / "fabric-loader" / LOADER / f"fabric-loader-{LOADER}.jar", b"loader")
    put(meta / "natives" / PROFILE_ID / "lwjgl.dll", b"native")
    put(meta / "caches" / "versions.json", "{}")
    put(meta / "packages" / "mods" / "README.txt", "package cache placeholder")
    for major in ("17.0.21.1", "25.0.5.1"):
        put(meta / "java" / f"microsoft-jdk-{major}-windows-x64" / "bin" / "java.exe", b"not a real java")

    def instance(name: str, kind: str, user_created: bool, loader_version: str | None, tags: list[str]) -> str:
        return json.dumps({
            "name": name, "mc_version": MC, "mc_loader": "Fabric", "mc_loader_version": loader_version,
            "kind": kind, "user_created": user_created, "description": None, "tags": tags,
            "cover_path": None, "takes_bundles": kind == "modded",
        }, indent=2)

    put(clusters / f"{MC} Fabric" / ".instance.json", instance(f"{MC} Fabric", "one_client", False, None, []))
    for sub in ("mods", "datapacks", "resourcepacks", "shaderpacks", "worlds"):
        (clusters / f"{MC} Fabric" / sub).mkdir(parents=True, exist_ok=True)

    pack = clusters / PACK
    put(pack / ".instance.json", instance(PACK, "modded", True, "0.19.5", ["PVP"]))
    put(pack / ".dedicated_directory", b"")
    put(pack / "mods" / "example-mod-1.0.jar", b"PK fake mod")
    put(pack / "resourcepacks" / "Example Pack.zip", b"PK fake pack")
    put(pack / "config" / "example.json", "{}")
    put(pack / "saves" / "My World" / "level.dat", b"world data that must survive")
    put(pack / "options.txt", "fov:90.0\n")
    put(pack / "servers.dat", b"servers")
    put(pack / "logs" / "latest.log", "[main/INFO]: played last\n")
    put(pack / ".oneclient-mods.json", json.dumps({
        "version": 1, "cluster_id": 9,
        "entries": [{"path": "mods/example-mod-1.0.jar", "hash": hashlib.sha1(b"PK fake mod").hexdigest()}],
    }, indent=2))
    return written


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    files = build(Path(sys.argv[1]))
    print(f"wrote {len(files)} files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
