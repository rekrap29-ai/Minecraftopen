#!/usr/bin/env python3
"""Starts a REAL Minecraft client against REAL local servers and reports what happened

What this proves, and what it does not
  * An OFFLINE session (the exact arguments the launcher builds, taken from the launcher's
    own code) joins a local server that has online-mode=false.
  * The same session is REFUSED by a local server that has online-mode=true. Nothing here
    fakes a Microsoft token or gets past an ownership check.
  * It does not use the player's own modpack or account.

Runs on a Linux GitHub runner: Xvfb and software OpenGL stand in for a screen and a
graphics card. Standard library only.

usage: offline_multiplayer.py --launcher-args-bin <path> --out <dir> [--loader fabric|vanilla]
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import signal
import subprocess
import sys
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

MC = "1.21.11"
FABRIC_LOADER = "0.18.1"
PORT = 25565
USERNAME = "OneClickTest"

MOJANG_MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
FABRIC_PROFILE = f"https://meta.fabricmc.net/v2/versions/loader/{MC}/{FABRIC_LOADER}/profile/json"
FABRIC_MAVEN = "https://maven.fabricmc.net/"


def log(msg: str) -> None:
    print(msg, flush=True)


def http_get(url: str) -> bytes:
    last: Exception | None = None
    for attempt in range(4):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "minecraft-oneclick-ci"})
            with urllib.request.urlopen(req, timeout=60) as resp:
                return resp.read()
        except Exception as exc:  # noqa: BLE001 - retried, then reported
            last = exc
            time.sleep(2 * (attempt + 1))
    raise RuntimeError(f"could not download {url}: {last}")


def get_json(url: str):
    return json.loads(http_get(url))


def download(url: str, dest: Path) -> Path:
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(http_get(url))
    return dest


def library_applies(lib: dict) -> bool:
    """Mojang's rules for a library, for 64-bit Linux"""
    rules = lib.get("rules")
    if not rules:
        return True
    allowed = False
    for rule in rules:
        os_rule = rule.get("os")
        matches = True
        if os_rule:
            matches = os_rule.get("name") in (None, "linux") and os_rule.get("arch") in (
                None,
                "x86_64",
                "amd64",
            )
        if matches:
            allowed = rule["action"] == "allow"
    return allowed


def maven_path(coordinate: str) -> str:
    parts = coordinate.split(":")
    group, artifact, version = parts[0], parts[1], parts[2]
    classifier = f"-{parts[3]}" if len(parts) > 3 else ""
    return f"{group.replace('.', '/')}/{artifact}/{version}/{artifact}-{version}{classifier}.jar"


def prepare_client(root: Path, loader: str) -> tuple[Path, list[Path], str, dict]:
    """Downloads the client, its libraries and (for Fabric) the loader. Returns the
    version.json path, the class path, the main class and the version JSON"""
    manifest = get_json(MOJANG_MANIFEST)
    entry = next(v for v in manifest["versions"] if v["id"] == MC)
    version = get_json(entry["url"])

    versions = root / "versions" / MC
    version_json = versions / f"{MC}.json"
    versions.mkdir(parents=True, exist_ok=True)
    version_json.write_text(json.dumps(version))
    client_jar = download(version["downloads"]["client"]["url"], versions / f"{MC}.jar")

    libs = root / "libraries"
    classpath: list[Path] = []
    for lib in version["libraries"]:
        if not library_applies(lib):
            continue
        artifact = lib.get("downloads", {}).get("artifact")
        if not artifact:
            continue
        classpath.append(download(artifact["url"], libs / artifact["path"]))

    main_class = version["mainClass"]
    if loader == "fabric":
        profile = json.loads(http_get(FABRIC_PROFILE))
        for lib in profile["libraries"]:
            base = lib.get("url", FABRIC_MAVEN)
            rel = maven_path(lib["name"])
            classpath.append(download(base + rel, libs / rel))
        main_class = profile["mainClass"]
    classpath.append(client_jar)

    # the asset index and every object it lists, as the launcher's own install does
    assets = root / "assets"
    index = version["assetIndex"]
    index_path = download(index["url"], assets / "indexes" / f"{index['id']}.json")
    objects = json.loads(index_path.read_text())["objects"]
    todo = sorted({o["hash"] for o in objects.values()})
    log(f"downloading {len(todo)} asset objects")

    def fetch_object(h: str) -> None:
        download(f"https://resources.download.minecraft.net/{h[:2]}/{h}", assets / "objects" / h[:2] / h)

    with ThreadPoolExecutor(max_workers=16) as pool:
        list(pool.map(fetch_object, todo))
    return version_json, classpath, main_class, version


def launcher_session(binary: Path, version_json: Path, root: Path) -> tuple[str, list[str]]:
    game_dir = root / "game"
    game_dir.mkdir(parents=True, exist_ok=True)
    out = subprocess.run(
        [str(binary), str(version_json), USERNAME, str(game_dir), str(root / "assets")],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip().splitlines()[-1]
    data = json.loads(out)
    # No graphics card here: Mesa draws every frame on the same few CPU cores that load the game's
    # resources. Without a frame limit it draws as fast as it can and the load never finishes
    (game_dir / "options.txt").write_text(
        "\n".join(
            [
                "maxFps:5",
                "enableVsync:false",
                "renderDistance:2",
                "simulationDistance:5",
                "mipmapLevels:0",
                "menuBackgroundBlurriness:0",
                "particles:2",
                "onboardAccessibility:false",
                "skipMultiplayerWarning:true",
                "joinedFirstServer:true",
                "tutorialStep:none",
                "",
            ]
        )
    )
    return data["uuid"], data["args"]


def write_server_files(server_dir: Path, online_mode: bool) -> None:
    server_dir.mkdir(parents=True, exist_ok=True)
    (server_dir / "eula.txt").write_text("eula=true\n")
    # enforce-secure-profile is left at its default (true): it must not matter for an
    # offline-mode server, and a launcher that needed it off would be hiding a problem
    (server_dir / "server.properties").write_text(
        "\n".join(
            [
                f"online-mode={'true' if online_mode else 'false'}",
                f"server-port={PORT}",
                "level-type=minecraft\\:flat",
                "spawn-protection=0",
                "view-distance=2",
                "simulation-distance=2",
                "max-tick-time=-1",
                "motd=OneClick CI",
                "",
            ]
        )
    )
    # a server left over from an earlier run must not remember the player
    for stale in ("world", "usercache.json", "whitelist.json", "ops.json"):
        target = server_dir / stale
        if target.is_dir():
            shutil.rmtree(target)
        elif target.exists():
            target.unlink()


def wait_for(path: Path, pattern: str, seconds: float, proc: subprocess.Popen | None = None) -> str | None:
    rx = re.compile(pattern)
    deadline = time.time() + seconds
    while time.time() < deadline:
        if path.exists():
            for line in path.read_text(errors="replace").splitlines():
                if rx.search(line):
                    return line
        if proc is not None and proc.poll() is not None:
            break
        time.sleep(2)
    return None


def thread_dump(main_class: str, note: str) -> None:
    """Asks the client's JVM for a thread dump (it lands in the client log) and shows load"""
    log(f"--- {note}: what is the machine doing?")
    subprocess.run("ps -eo pid,pcpu,pmem,etime,args --sort=-pcpu | cut -c1-200 | head -8", shell=True, check=False)
    subprocess.run(["pkill", "-3", "-f", main_class], check=False)
    time.sleep(6)


def stop(proc: subprocess.Popen | None) -> None:
    if proc is None or proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
        proc.wait(timeout=20)
    except Exception:  # noqa: BLE001
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except Exception:  # noqa: BLE001
            pass


def start_server(server_jar: Path, server_dir: Path, log_path: Path) -> subprocess.Popen:
    out = open(log_path, "wb")
    return subprocess.Popen(
        ["java", "-Xmx1G", "-jar", str(server_jar), "nogui"],
        cwd=server_dir,
        stdout=out,
        stderr=subprocess.STDOUT,
        stdin=subprocess.DEVNULL,
        start_new_session=True,
    )


def start_client(
    classpath: list[Path], main_class: str, args: list[str], game_dir: Path, log_path: Path
) -> subprocess.Popen:
    natives = game_dir / "natives"
    natives.mkdir(parents=True, exist_ok=True)
    cmd = [
        "xvfb-run",
        "-a",
        "-s",
        "-screen 0 1280x720x24 +extension GLX +render -noreset",
        "java",
        "-Xmx1536M",
        f"-Djava.library.path={natives}",
        "-Dminecraft.launcher.brand=minecraft-oneclick-ci",
        "-cp",
        os.pathsep.join(str(p) for p in classpath),
        main_class,
        *args,
        # what a player does by clicking Multiplayer and the server in the list
        "--quickPlayMultiplayer",
        f"localhost:{PORT}",
    ]
    env = dict(os.environ)
    env.update(
        LIBGL_ALWAYS_SOFTWARE="1",
        MESA_GL_VERSION_OVERRIDE="4.5",
        MESA_GLSL_VERSION_OVERRIDE="450",
    )
    out = open(log_path, "wb")
    return subprocess.Popen(
        cmd, cwd=game_dir, env=env, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
        start_new_session=True,
    )


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--launcher-args-bin", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--loader", choices=["fabric", "vanilla"], default="fabric")
    ap.add_argument("--join-seconds", type=int, default=600)
    ap.add_argument("--refuse-seconds", type=int, default=75)
    opts = ap.parse_args()

    out = opts.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    root = out / "mc"
    results: list[dict] = []

    def record(check: str, ok: bool, detail: str = "") -> None:
        results.append({"check": check, "ok": ok, "detail": detail})
        log(f"{'PASS' if ok else 'FAIL'}  {check}  {detail}")

    log(f"machine: {platform.platform()}  loader: {opts.loader}")
    version_json, classpath, main_class, version = prepare_client(root, opts.loader)
    server_jar = download(version["downloads"]["server"]["url"], root / "server" / "server.jar")
    uuid, session_args = launcher_session(opts.launcher_args_bin.resolve(), version_json, root)
    (out / "launcher-session-args.json").write_text(json.dumps({"uuid": uuid, "args": session_args}, indent=2))

    log("session arguments from the launcher: " + " ".join(session_args))

    def value(option: str) -> str | None:
        return session_args[session_args.index(option) + 1] if option in session_args else None

    record("launcher passes the offline user name", value("--username") == USERNAME)
    record("launcher passes the vanilla offline UUID", (value("--uuid") or "").replace("-", "") == uuid.replace("-", ""), uuid)
    record("no unresolved ${...} placeholder is left in the arguments", not any("${" in a for a in session_args))
    # a version that does not list --userType simply does not get one
    record(
        "offline session is not labelled Microsoft",
        value("--userType") in (None, "legacy") and value("--accessToken") == "0",
        f"userType={value('--userType')} accessToken={value('--accessToken')}",
    )

    # ------------------------------------------------ online-mode=false: must join
    server_dir = out / "server-offline"
    write_server_files(server_dir, online_mode=False)
    server = start_server(server_jar, server_dir, out / "server-offline.log")
    client = None
    try:
        started = wait_for(out / "server-offline.log", r"Done \(", 240, server)
        record("local server (online-mode=false) started", started is not None, started or "no 'Done' line")
        if started:
            client = start_client(classpath, main_class, session_args, out / "client-offline-game", out / "client-offline.log")
            joined = wait_for(out / "server-offline.log", rf"{USERNAME} joined the game", opts.join_seconds, client)
            record("offline account JOINED the online-mode=false server", joined is not None, joined or "never joined")
            if joined is None:
                thread_dump(main_class, "client never joined")
    finally:
        stop(client)
        stop(server)

    # the server writes who it let in when it shuts down
    try:
        cache = json.loads((out / "server-offline" / "usercache.json").read_text())
        seen = next((e["uuid"] for e in cache if e["name"] == USERNAME), None)
    except Exception as exc:  # noqa: BLE001
        seen = None
        log(f"could not read the server's user cache: {exc}")
    record(
        "server and launcher agree on the player's UUID",
        seen is not None and seen.replace("-", "") == uuid.replace("-", ""),
        f"server={seen} launcher={uuid}",
    )

    # --------------------------------------------------- online-mode=true: must refuse
    server_dir = out / "server-online"
    write_server_files(server_dir, online_mode=True)
    server = start_server(server_jar, server_dir, out / "server-online.log")
    client = None
    try:
        started = wait_for(out / "server-online.log", r"Done \(", 240, server)
        record("local server (online-mode=true) started", started is not None, started or "no 'Done' line")
        if started:
            client = start_client(classpath, main_class, session_args, out / "client-online-game", out / "client-online.log")
            reached = wait_for(out / "client-online.log", rf"Connecting to localhost, {PORT}", opts.join_seconds, client)
            record("client tried to connect to the online-mode=true server", reached is not None)
            why = wait_for(
                out / "client-online.log",
                r"Invalid session|Failed to log ?in|Authentication servers|Not authenticated|Failed to verify|Disconnected",
                45,
                client,
            )
            log(f"what the client said about the online-mode=true server: {why}")
            joined = wait_for(out / "server-online.log", rf"{USERNAME} joined the game", opts.refuse_seconds, client)
            record(
                "offline account was REFUSED by the online-mode=true server",
                joined is None,
                "joined (this must never happen)" if joined else "not joined",
            )
    finally:
        stop(client)
        stop(server)

    (out / "offline-multiplayer-results.json").write_text(json.dumps(results, indent=2))
    failed = [r for r in results if not r["ok"]]
    log(f"{len(results) - len(failed)}/{len(results)} checks passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
