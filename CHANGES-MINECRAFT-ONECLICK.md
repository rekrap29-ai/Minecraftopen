# Changes made for Minecraft OneClick

Minecraft OneClick is a modified version of **OneClient / OneLauncher**
(<https://github.com/Polyfrost/OneLauncher>), Copyright (C) 2023~CURRENT Polyfrost
and Contributors, licensed **GPL-3.0-only**. This file is the notice of
modification required by section 5(a) of the GPL. Modifications dated
**2026-12-01** unless stated otherwise; everything not listed is unchanged upstream code.

The upstream `LICENSE`, `ATTRIBUTION.md` and all per-file licence headers are kept as they were.
The upstream README is kept as `README-UPSTREAM.md`.

## Behaviour changes (all behind the `portable` Cargo feature)

A build without `--features portable` behaves like upstream OneClient.

| Area | Change |
|---|---|
| Portable data | `metadata/` (versions, libraries, assets, natives, Java, packages, caches) and `clusters/` sit directly beside the EXE, the same tree an installed OneClient keeps, so a copied OneClient folder works unchanged. Settings, sign-in and launcher logs go in `config/`. Chosen before any path lookup (`paths::portable_layout`, `main.rs`); nothing resolves to AppData. An earlier portable build's `data/` folder keeps being used when it exists and the new folders do not. Legacy-data adoption, the data-location picker and relocation are skipped. Every game path (`libraries_dir`, `assets_dir`, `natives_dir`, `java_dir`, `packages_cache_dir`, `clusters_dir`, ...) is derived from this one root. |
| Pre-launch check | In portable builds, before each launch a read-only check (`oneclient_core::preflight`) looks for the Minecraft/Fabric profile, client jar, asset index and objects, libraries, natives, the required Java major and the files an instance lists, and tells the player exactly what is missing and whether it is downloadable. It writes `config/preflight-report.txt` and never blocks or alters anything. |
| Last-used for copied instances | An instance adopted from copied folders has no last-played time, so the newest game log in each instance folder decides what auto-launch starts (`autolaunch.rs`). |
| No registry | The `oneclient://` URL-handler registration is skipped (`main.rs`). *(Present in the source when this work started.)* |
| No self-update | The updater never runs: startup and manual checks skip it (`events.rs`, `main.rs`), and `updater::spawn_update_check` itself now returns immediately so no code path can download and run an installer (`updater.rs`). |
| **Auto-launch last instance** | New module `autolaunch.rs`. After the launcher has started, the most recently played instance (`last_played`) is queued through the existing shortcut-launch path, so account renewal, update checks and sign-in behave as for a normal launch. It is skipped on first run, when onboarding or newer terms still need attention, when `--launch`/`--share` is given, and with `--no-autolaunch` or `--manage`. Re-opening the window from the tray never starts a game. (`main.rs`, `autolaunch.rs`, `utils.rs::last_played_cluster`, `lib.rs`) |
| Own single-instance pipe | On Windows the named pipe used to forward a second start to the running launcher was machine-wide, so a portable copy would have handed over to an installed OneClient (or another portable copy) and exited. In portable builds the pipe name includes a hash of the data folder (`ipc.rs`). |
| Minimal UI while playing | New installs default to the existing "hide while playing" launcher behaviour: the launcher window closes once the game is running and returns when the game exits. Implemented as a `portable` Cargo feature on `oneclient_core` (forwarded from `oneclient_app`) that changes only the default of `LauncherSettings::launch_behaviour`; players can change it in Settings (`oneclient_core/Cargo.toml`, `oneclient_core/src/settings/launcher.rs`, `oneclient_app/Cargo.toml`). |
| Branding | Window title / tray tooltip "Minecraft OneClick"; Windows file properties "Minecraft OneClick" / `MinecraftOneClick.exe` (`constants.rs`, `build.rs`). |

## Changes dated 2026-12-09

| Area | Change |
|---|---|
| Offline account without Microsoft | The upstream rule "offline accounts need a Microsoft account on this launcher first" is removed in all three places that enforced it: `CredentialsStore::insert_offline_account`, `CredentialsStore::default_account` and `AuthService::account_for_launch`; the `AuthError::OfflineRequiresMicrosoft` variant is gone. An offline account is a local name and the standard `OfflinePlayer:<name>` UUID with no token. It never claims ownership, an entitlement or a Microsoft session (the game gets `userType legacy`, token `0`). |
| First-run choice | The onboarding Account step has a second button, **Use offline account**, that opens the existing offline dialog (`view/onboarding/account.rs`, reusing `settings/accounts.rs::offline_dialog`). "Next" is enabled once any account exists. |
| Microsoft stays optional | Sign-in, token renewal, entitlement checks and Microsoft launch sessions are untouched. With both kinds of account the selected one is used. |
| Wording | The onboarding subtitle and offline dialog now say offline play does not check that the game is owned and is for a copy the player owns (`en_us.json`). |

New/changed tests: `tests/offline.rs` (offline-first store, default account, username rules, Microsoft unchanged).

## Changes dated 2026-12-08

| Area | Change |
|---|---|
| Offline session identity | An offline account (and a Microsoft account that is signed out and holds no token) is no longer launched as a Microsoft session. `arguments::SessionKind` makes the game receive `userType legacy`, access token `0`, client id `0` and xuid `0` instead of `msa` and OneClient's Microsoft client id, so an offline player is never presented as an authenticated one. Microsoft sessions are unchanged. (`oneclient_mc/src/arguments.rs`, `oneclient_core/src/game/launch.rs`) |
| Offline dialog text (superseded 2026-12-09: the Microsoft-first rule was later removed) | The "Add offline" dialog says what offline play cannot do (no Xbox, Realms or account-checking servers) and the Microsoft-first requirement now explains itself (`en_us.json`, `settings/accounts.rs`). The requirement itself - one earlier Microsoft sign-in before offline accounts can be added - is upstream's and is kept: it is what ties offline play to a licensed game. |
| Sign-in diagnostics | A web page (or any non-JSON answer from another site) where a Microsoft, Xbox or Minecraft sign-in endpoint's JSON belongs is now reported as `MinecraftAuthError::InterceptedResponse` - "something on the network answered" - instead of a JSON decoding error that was explained as a clock problem. The page is summarised (status, content type, title, redirect host), never dumped into the message. A Microsoft HTML error page with an error status from the right host stays a service error. (`oneclient_auth/src/response_kind.rs` new, `msa.rs`, `error.rs`, `diagnostics.rs`) |
| Network advice | The sign-in help no longer suggests a phone hotspot or Cloudflare WARP to get around a network; on school or workplace networks it points to the network's administrator. |
| Saved sign-in on a filtered network | A filter's page during token renewal now keeps the saved sign-in, as an unreachable network already did, so a lapsed token no longer blocks launching (`store.rs::is_transient_auth_error`). |

New tests: `response_kind` (10), `msa::interception_tests` (7), `store::transient_tests` (2),
`arguments` offline-session tests (3).

### Separate project: `auth-repair/`

`OneClientAuthRepair.exe`, a standalone diagnostic that checks the sign-in servers and reports
whether Microsoft or something on the network answers. Own Cargo workspace, own workflow
(`.github/workflows/auth-repair.yml`), own release tag (`auth-repair-*`); it shares no source with
the launcher and the launcher does not depend on it. See `auth-repair/README.md`.

## Tests added

* `autolaunch.rs` - opt-out flags, explicit-request precedence, terms/onboarding gating.
* `utils.rs` - last-played instance selection.
* `ipc.rs` - portable pipe name is separate from the installed launcher's (Windows).
* `tools/ci/tests/` - PE inspection, packaging, licence notices, smoke test (Python).

## Build / release tooling (new files)

* `.github/workflows/minecraft-oneclick.yml` - build, test, package, smoke-test, release on a GitHub Windows runner.
* `tools/ci/` - `package.py`, `smoke_test.py`, `third_party_notices.py`, `pe_info.py`, `summarize.py`, templates.
* `BUILDING.md`, `README.md` (new), `README-UPSTREAM.md` (the original README).
* Upstream's own release/maintenance workflows were moved to `.github/upstream-workflows/` so they do not run in this repository. They are unchanged.
* `.gitignore` - build output directories added.

## Removed

* `PORTABLE_BUILD.md`, `build-portable-windows.ps1`, `.github/workflows/portable-windows.yml` - superseded by the files above.

## Not changed on purpose

* Microsoft sign-in and Minecraft ownership checks are exactly upstream's.
* Game files, libraries, assets and Java runtimes are downloaded from the same official sources as upstream.
* Upstream's optional crash reporting (Sentry) and Discord presence settings are untouched and keep their upstream defaults and consent flow.
