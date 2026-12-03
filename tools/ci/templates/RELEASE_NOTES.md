## Minecraft OneClick - portable, Windows x64

**Download the `MinecraftOneClick-...-windows-x64.zip`, extract the whole thing, run `MinecraftOneClick.exe`.**
Nothing to install. Everything (settings, sign-in, game files, Java) stays in the folders beside the EXE (`metadata`, `clusters`, `config`). You can drop an OneClient `metadata` + `clusters` folder from another PC in as it is.

### First start (one time)
1. Sign in with the Microsoft account that owns **Minecraft: Java Edition**. Ownership is checked by Microsoft/Mojang as usual; nothing is bypassed.
2. Pick what to play. The official game files, libraries, assets and a Java runtime are downloaded then (internet and a few hundred MB of disk needed).
3. Press Play once. After that, starting the EXE launches the instance you played last. Start it with `--no-autolaunch` to open the full launcher instead.

### Windows warning on first run
The EXE is **not code-signed** (signing certificates cost money and need an identity). Windows SmartScreen may say *"Windows protected your PC"*: click **More info -> Run anyway**. If a downloaded ZIP's files are blocked, right-click the ZIP -> Properties -> **Unblock** before extracting.
Compare the file's SHA-256 with `SHA256SUMS.txt` if you want to be sure it is the file this release built.

### Licence
GPL-3.0-only, based on OneClient/OneLauncher by Polyfrost and contributors. Complete source for this exact build is attached (`MinecraftOneClick-source-*.zip`). Not affiliated with Mojang, Microsoft or Polyfrost.
