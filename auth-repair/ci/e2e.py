#!/usr/bin/env python3
"""End-to-end test of the built OneClientAuthRepair.exe.

  1. --version works.
  2. The real check against Microsoft's servers (the only scenario that needs the internet).
     It must not end in "could not run" or "problem found" from an ordinary connection.
  3. Simulated networks, served from this machine, that must be recognised:
       a web filter that answers 200 OK with a block page   -> problem, "web page"
       the same page with 403                               -> problem
       a server that answers with JSON (a real-looking one) -> warning only, never a problem
       nothing listening                                    -> problem, "cannot be reached"

    e2e.py --exe path/to/OneClientAuthRepair.exe --out results [--skip-real]
"""

from __future__ import annotations

import argparse
import http.server
import json
import os
import socket
import subprocess
import sys
import threading
from pathlib import Path

BLOCK_PAGE = (
    b"<!doctype html><html><head><title>Site Blocked</title></head>"
    b"<body>This site is blocked by your network's web filter.</body></html>"
)
JSON_BODY = (
    b'{"Identity":"0","XErr":2148916238,"Message":"",'
    b'"Redirect":"https://start.ui.xboxlive.com/AddChildToFamily"}'
)
REPORT = "OneClientAuthRepair-report.txt"


class Handler(http.server.BaseHTTPRequestHandler):
    mode = "html"

    def _answer(self) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        if length:
            self.rfile.read(length)
        status, ctype, body = {
            "html": (200, "text/html; charset=utf-8", BLOCK_PAGE),
            "html403": (403, "text/html; charset=utf-8", BLOCK_PAGE),
            "json": (401, "application/json", JSON_BODY),
        }[self.mode]
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = _answer

    def log_message(self, *args) -> None:  # keep the log readable
        pass


def serve(mode: str):
    handler = type("H", (Handler,), {"mode": mode})
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, server.server_address[1]


def closed_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def run(exe: Path, out: Path, *extra: str) -> tuple[int, str, str]:
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, NO_PROXY="127.0.0.1,localhost", no_proxy="127.0.0.1,localhost")
    proc = subprocess.run(
        [str(exe), "--no-pause", "--out", str(out), *extra],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
        timeout=300, env=env,
    )
    report = out / REPORT
    return proc.returncode, proc.stdout, report.read_text(encoding="utf-8") if report.exists() else ""


class Results:
    def __init__(self) -> None:
        self.rows: list[dict] = []

    def check(self, name: str, ok: bool, detail: str = "") -> None:
        self.rows.append({"check": name, "ok": ok, "detail": detail})
        print(f"{'PASS' if ok else 'FAIL'}  {name}" + (f"  - {detail}" if detail and not ok else ""))

    @property
    def failed(self) -> bool:
        return any(not r["ok"] for r in self.rows)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--skip-real", action="store_true")
    args = ap.parse_args()
    exe, out = args.exe.resolve(), args.out.resolve()
    res = Results()

    version = subprocess.run([str(exe), "--version"], capture_output=True, text=True, timeout=30)
    res.check("--version prints the version", version.returncode == 0 and "OneClientAuthRepair" in version.stdout, version.stdout + version.stderr)
    bad = subprocess.run([str(exe), "--nonsense"], capture_output=True, text=True, timeout=30)
    res.check("an unknown option is refused with exit code 3", bad.returncode == 3, str(bad.returncode))

    if not args.skip_real:
        code, stdout, report = run(exe, out / "real")
        print(stdout)
        res.check("real servers: the check ran and found no problem (exit 0 or 1)", code in (0, 1), f"exit {code}")
        res.check("real servers: a report was written", "SERVERS CHECKED" in report)
        res.check("real servers: all four sign-in servers are listed",
                  all(n in report for n in ("login.microsoftonline.com", "user.auth.xboxlive.com", "xsts.auth.xboxlive.com", "api.minecraftservices.com")))

    server, port = serve("html")
    code, stdout, report = run(exe, out / "filter-200", "--probe", f"http://127.0.0.1:{port}/user/authenticate", "--expect", "xboxlive.com")
    server.shutdown()
    res.check("filter page with 200 OK: exit code 2", code == 2, f"exit {code}")
    res.check("filter page with 200 OK: says a web page answered", "web page instead of data" in report, report[:600])
    res.check("filter page with 200 OK: shows the page title", 'Page title: "Site Blocked"' in report)
    res.check("filter page with 200 OK: blames the network, not the account",
              "Something on the network answers in Microsoft's place" in report and "administrator" in report)
    res.check("filter page with 200 OK: promises not to bypass", "does not bypass filters" in report)

    server, port = serve("html403")
    code, _, report = run(exe, out / "filter-403", "--probe", f"http://127.0.0.1:{port}/", "--expect", "xboxlive.com")
    server.shutdown()
    res.check("filter page with 403: exit code 2", code == 2, f"exit {code}")

    server, port = serve("json")
    code, _, report = run(exe, out / "json", "--probe", f"http://127.0.0.1:{port}/", "--expect", "xboxlive.com")
    server.shutdown()
    res.check("a JSON answer is never reported as a problem", code == 1 and "[PROBLEM]" not in report, f"exit {code}")

    code, _, report = run(exe, out / "refused", "--probe", f"http://127.0.0.1:{closed_port()}/", "--expect", "xboxlive.com")
    res.check("nothing listening: exit code 2 and 'cannot be reached'", code == 2 and "cannot be reached" in report, f"exit {code}")

    (out / "e2e-results.json").write_text(json.dumps(res.rows, indent=2), encoding="utf-8")
    print(f"\n{sum(r['ok'] for r in res.rows)}/{len(res.rows)} checks passed")
    return 1 if res.failed else 0


if __name__ == "__main__":
    sys.exit(main())
