# Building Minecraft OneClick (in the cloud, from a web browser)

You do **not** need Rust, Java, Visual Studio or Git on your computer. GitHub compiles the
program on its own Windows machines and hands you the finished ZIP.

## What you need

* A free GitHub account.
* This project as a single file: `MinecraftOneClick-source.zip`.
* The workflow file `minecraft-oneclick.yml` (it is also inside the ZIP at `.github/workflows/`).

## Steps

1. On github.com click **+ -> New repository**. Name it e.g. `minecraft-oneclick`.
   Choose **Public** (build minutes are free for public repositories and the code is open source
   anyway). A private repository works too but uses your monthly free minutes, and Windows minutes
   count double - one build can use a few hundred.
2. In the new empty repository click **uploading an existing file**, drag `MinecraftOneClick-source.zip`
   into the page (keep it zipped - do not extract it), and press **Commit changes**.
3. Click **Add file -> Create new file**. In the name box type exactly
   `.github/workflows/minecraft-oneclick.yml` (typing the `/` creates the folders), paste the
   complete contents of `minecraft-oneclick.yml`, and press **Commit changes**.
4. That commit starts the first build by itself. Open the **Actions** tab and click the running
   workflow. Expect **roughly 40-90 minutes** the first time (it compiles the whole Rust
   dependency graph including the Skia graphics library); later runs are faster thanks to the cache.
5. When everything is green:
   * the run's **Summary** lists exactly what was verified,
   * **Artifacts** at the bottom has `Minecraft-OneClick-Windows-x64` - download it, extract once;
     inside is `MinecraftOneClick-...-windows-x64.zip` (the portable app) plus `SHA256SUMS.txt`
     and the matching source ZIP.
6. To get a proper download page: **Actions -> Minecraft OneClick... -> Run workflow**, tick
   **Publish a GitHub Release**, run it. The ZIP then appears under **Releases**.

## If a step fails

Open the red step, copy the last ~80 lines of its log and send them over. The usual suspects are
a compiler error in the Rust changes (the changed code could not be compiled where it was written),
a test that fails on a hosted runner, or the start-up smoke test. The `smoke-test-results`
artifact has the screenshot and the launcher's own logs.

## What the pipeline checks

| Job | What it does | Blocks the ZIP? |
|---|---|---|
| Packaging tooling self-tests | Python tests of the packaging and checking scripts | yes |
| Tests (Windows) | the unit tests of the Minecraft OneClick code; then the whole upstream suite | first part yes, full suite informational |
| Build | `cargo build --locked --release -p oneclient_app --features portable`, licence notices | yes |
| Package | EXE is x64, asks for no admin rights, ships every VC++ runtime DLL it imports; licence files present | yes |
| Smoke test | extracts the ZIP into a fresh folder, starts the EXE, requires it to keep running 30 s, to create its files in `config/` beside the EXE, and to leave no registry URL-handler/autostart entry or `%APPDATA%` folder | yes |

Not covered by CI (needs a real Minecraft account): Microsoft sign-in, downloading Minecraft, playing.

## Tags and releases

Pushing a tag such as `v1.0.0` builds and publishes a release automatically.

## Reproducing the checks locally (optional, needs Python only)

```
python -I -m unittest discover -s tools/ci/tests -v
```

## About the EXE being unsigned

The EXE is not code-signed, so Windows SmartScreen may warn on first run
(**More info -> Run anyway**). Signing needs a paid certificate; the release page publishes SHA-256
sums instead.

## The separate Auth Repair program

`OneClientAuthRepair.exe` (folder `auth-repair/`) has its own workflow,
`.github/workflows/auth-repair.yml`, and its own downloads. It builds in about ten minutes, runs its
unit tests, then runs the real EXE from the packaged ZIP against Microsoft's servers and against
simulated filtering networks served from the build machine. A commit that only touches
`auth-repair/` does not rebuild the launcher, and the other way round. **Actions -> OneClient Auth
Repair -> Run workflow** with *Publish a GitHub Release* ticked puts the ZIP under **Releases**
(tag `auth-repair-build-N`).
