# Minecraft OneClick

A **portable Windows launcher for real Minecraft: Java Edition** that starts the instance you
played last with one double-click. No installer, no administrator rights, no registry entries.

It is a modified build of [OneClient / OneLauncher](https://github.com/Polyfrost/OneLauncher)
(Polyfrost and contributors, GPL-3.0-only) - the launcher code, Microsoft sign-in and game
downloading are theirs. See [`CHANGES-MINECRAFT-ONECLICK.md`](CHANGES-MINECRAFT-ONECLICK.md) for
exactly what was changed and [`README-UPSTREAM.md`](README-UPSTREAM.md) for the original README.

> Not an official Minecraft product. Not affiliated with Mojang, Microsoft or Polyfrost.
> You need your own Minecraft: Java Edition licence. Nothing here bypasses ownership checks.

## Using it

Download the ZIP from the Releases page, **extract the whole folder**, run `MinecraftOneClick.exe`.
Details, first-start steps and troubleshooting are in the ZIP's `README.txt`
(source: [`tools/ci/templates/README-portable.txt`](tools/ci/templates/README-portable.txt)).

| | |
|---|---|
| Every start after the first | launches the last played instance straight away |
| `MinecraftOneClick.exe --no-autolaunch` | opens the full launcher instead |
| Where is everything? | `metadata/` (game files), `clusters/` (instances) and `config/` (settings, sign-in) next to the EXE - copy the folder, copy your setup. An OneClient `metadata` + `clusters` folder from another PC can be dropped in as it is |
| First start (once) | Choose Microsoft sign-in (the account that owns Minecraft) or an offline account. Official game files and a Java runtime are downloaded only if they are not already in `metadata/` |

## Offline account

On the first start, the Account step offers **Use offline account**: pick any username and carry on
without signing in to Microsoft. Later: Settings -> Accounts -> **Add offline**. It is an honest local
session (no Xbox, no Realms, no account-checking servers) and it does **not** check that you own
Minecraft: Java Edition - use it only with a copy you own. Signing in with Microsoft stays available
and is needed for anything that checks accounts. Details in the ZIP's `README.txt`.

## Sign-in fails with "status 200 OK ... `<!doctype html>`"?

A web page arrived where Microsoft's data should be: a filter, proxy or captive portal on the
network is answering. The launcher now says so plainly. The separate project
[`auth-repair/`](auth-repair/README.md) builds `OneClientAuthRepair.exe`, which checks every sign-in
server and writes a report that shows what answered. Neither tool gets around network rules.

## Building it (no tools on your computer)

The EXE is built on GitHub's Windows machines by the workflow in
[`.github/workflows/minecraft-oneclick.yml`](.github/workflows/minecraft-oneclick.yml).
Step-by-step instructions that only need a web browser: **[BUILDING.md](BUILDING.md)**.

## Licence

GPL-3.0-only. See [LICENSE](LICENSE), [ATTRIBUTION.md](ATTRIBUTION.md) and, in the release ZIP,
`THIRD_PARTY_NOTICES.txt` (generated from the exact crates in the build).
