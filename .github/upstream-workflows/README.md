# Upstream workflows (disabled)

These are Polyfrost's own release/maintenance workflows, copied unchanged from
OneClient/OneLauncher. They live here, outside `.github/workflows/`, so GitHub does
**not** run them in a Minecraft OneClick repository: they need Polyfrost's secrets and
signing keys, build five platforms on every push, or run on a timer.

Only `.github/workflows/minecraft-oneclick.yml` is active.
