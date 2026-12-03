MINECRAFT ONECLICK  {version}  (Windows x64, portable)
=====================================================

Start MinecraftOneClick.exe. That's it - there is nothing to install.

* Every start after the first one launches the Minecraft instance you played
  last, straight away.
* The launcher window closes once the game is running and comes back when you
  quit the game (Settings -> Launcher -> "while playing" changes this).
* To open the full launcher instead (pick another instance, change settings),
  start it with the switch  --no-autolaunch  - e.g. make a shortcut to
  MinecraftOneClick.exe and add  --no-autolaunch  after the path.

FIRST START (unavoidable, one time)
-----------------------------------
1. Sign in with the Microsoft account that owns Minecraft: Java Edition.
   Minecraft OneClick does not bypass or fake ownership checks - without a
   licensed account the game will not start.
2. Accept the terms, pick what to play. Minecraft OneClick then downloads the
   official game files (client, libraries, assets) from Mojang/Microsoft and
   a Java runtime. This needs an internet connection and several hundred MB of
   disk space, and only happens when a file is missing.
3. Press Play once. From then on, starting the EXE launches that instance.

PORTABLE = EVERYTHING LIVES IN THIS FOLDER
------------------------------------------
Beside the EXE:

    metadata\   game files: versions, libraries, assets, natives, Java runtimes
    clusters\   your instances and modpacks, worlds, mods, resource packs
    config\     this launcher's settings, your sign-in and its logs

Nothing is read from or written to your AppData folder. Move or copy the whole
"Minecraft OneClick" folder to another place or another PC and it keeps
working. Delete the folder to remove everything.

USING AN ONECLIENT FOLDER FROM ANOTHER COMPUTER
-----------------------------------------------
An installed OneClient keeps its files in
    C:\Users\<you>\AppData\Roaming\Polyfrost\OneClient
Copy its  metadata  and  clusters  folders into this folder, next to the EXE,
exactly as they are. Do not rename anything. Then start the EXE:

* Your instances are found automatically and files that are already there
  (libraries, assets, natives, Java, mods, resource packs, worlds) are reused,
  not downloaded again. Only missing or damaged official files are fetched.
* Before a launch, a short check lists anything that is missing and says
  whether it will be downloaded (official game files) or whether it is yours
  and cannot be fetched (for example a mod that was not copied). The full list
  is saved in  config\preflight-report.txt.
* Minecraft needs a specific Java version for each game version (21 for
  1.21.11). A different Java is never substituted, so if the copied
  metadata\java folder has no Java 21, the launcher downloads one.
* Copy only  metadata  and  clusters.  Do NOT copy auth.json, user_data.db
  or any sign-in data: sign in again here with your own Microsoft account.
  Copying settings.json into  config  is optional (it holds preferences only).
* Keep a backup of your worlds first. The launcher is written not to delete or
  overwrite copied files, but a backup costs nothing.

An earlier version of Minecraft OneClick kept everything in a  data  folder.
If that folder is present and metadata\ and clusters\ are not, it is still
used as it is, so nothing is lost when you upgrade.

Minecraft OneClick does not register itself in the Windows registry (the
normal OneClient build adds a "oneclient://" link handler; this build skips
it), does not ask for administrator rights, installs no services, does not
start at login and does not update itself. Windows itself, graphics drivers
and antivirus tools may still keep their own records of a program being run -
that is outside this program.

The Microsoft Visual C++ runtime DLLs next to the EXE are included so the
program does not require the Visual C++ Redistributable to be installed.

TROUBLESHOOTING
---------------
* "Windows protected your PC" (SmartScreen) on first start: the program is not
  code-signed (certificates cost money). Click "More info" -> "Run anyway".
  If Windows blocks files from a downloaded ZIP, right-click the ZIP ->
  Properties -> Unblock, then extract it again.
* Logs: config\logs
* Nothing happens at start: make sure the folder is NOT inside a read-only
  location (such as a ZIP viewer's temporary folder); extract it first.
* To forget the last-played instance, open the launcher with --no-autolaunch.

LICENSE
-------
Minecraft OneClick is based on OneClient / OneLauncher by Polyfrost and
contributors and is free software under the GNU General Public License v3
(GPL-3.0-only). See LICENSE, ATTRIBUTION.md, CHANGES-MINECRAFT-ONECLICK.md,
THIRD_PARTY_NOTICES.txt and SOURCE.txt (how to get the matching source code).

Minecraft is a trademark of Mojang Synergies AB / Microsoft. This project is
not an official Minecraft product and is not affiliated with Mojang, Microsoft
or Polyfrost.
