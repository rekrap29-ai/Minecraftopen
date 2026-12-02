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
Settings, your sign-in, instances, worlds, game files, libraries, assets,
Java runtimes and logs are all kept in the  data  folder next to the EXE.
Move or copy the whole "Minecraft OneClick" folder (EXE + DLLs + data) to
another place or another PC and it keeps working. Delete the folder to remove
everything.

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
* Logs: data\logs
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
