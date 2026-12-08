# OneClient Auth Repair

A separate project from the portable launcher in this repository. Its own folder, its own
Cargo workspace, its own workflow ([`auth-repair.yml`](../.github/workflows/auth-repair.yml)),
its own program (`OneClientAuthRepair.exe`) and its own releases (tag `auth-repair-*`).

## The problem it answers

OneClient failed signing in with

```
failed to deserialize JSON during MSA step ... expected value at line 1 column 1 ... status 200 OK
body begins: <!doctype html>
```

The step before it (the Microsoft login) had worked, and the Xbox step got **a web page with
status 200**. Microsoft's sign-in endpoints answer in JSON, errors included; a web page with 200 OK
is what a **web filter, proxy or captive portal** serves in place of a blocked site. The OneClient
code for this flow follows the current Microsoft -> Xbox Live -> XSTS -> Minecraft protocol, so the
fault was in what sat between the computer and Xbox, not in the protocol - and the old error text
(blaming the clock) sent people the wrong way.

## What it does

`OneClientAuthRepair.exe` asks each sign-in server one question and records what answers:
DNS, the TCP connection, the **certificate issuer**, the HTTP status, content type, page title,
redirect host, and whether Microsoft's own front-door headers are present. It also compares the
computer's clock with Microsoft's, and lists proxy variables and hosts-file entries. It then says
which of these it is:

| Result | Meaning |
|---|---|
| Something answers in Microsoft's place | a page, or an answer from another site, where data belongs - a filter/proxy/captive portal |
| Secure connection altered | a certificate not from Microsoft's authorities - TLS inspection |
| Names do not resolve normally | DNS, hosts file, DNS-level blocking |
| Cannot be reached | firewall / blocked / offline |
| Clock out of step | the computer's clock is minutes off |
| Microsoft's service reported a problem | 5xx or rate limit |
| No interference found | the problem is on the account side |

The same classification rules are used inside the launcher (`oneclient_auth::response_kind`), so
the launcher now reports this situation in plain words as well.

## What it does not do

* It changes nothing - no settings, registry or files except its report - and needs no
  administrator rights.
* It sends **no account details**: the Xbox servers are asked about a made-up ticket (a real server
  refuses it with data, a filter shows a page). Nothing is uploaded.
* It does **not** get around filters, proxies or network rules, and it does not fake or bypass a
  Microsoft login or the Minecraft ownership check. On a school or workplace network the right fix
  is the network administrator's, and the report is what you give them.

## Use

Double-click `OneClientAuthRepair.exe`, read the result, find `OneClientAuthRepair-report.txt`
beside it. `--help` lists the options (`--out`, `--probe <url> --expect <domain>`, `--no-pause`).
Exit code: 0 nothing found, 1 warnings, 2 a problem, 3 could not run.

## Build

On GitHub Actions (nothing to install). Locally, with Rust: `cargo test` and
`cargo build --release` in this folder. `ci/e2e.py` runs the finished EXE against the real servers
and simulated filters; `ci/package.py` checks that it is a real Windows x64 program and zips it.

GPL-3.0-only. Not affiliated with Mojang, Microsoft or Polyfrost.
