OneClient Auth Repair {version}
================================

What it is
----------
A small check for "sign-in does not work". It asks the Microsoft, Xbox and Minecraft
sign-in servers one question each and writes down WHAT ANSWERED:

  * Microsoft's own servers (even when they say "no" for an account reason), or
  * something on your network answering in their place: a school or workplace web
    filter, a proxy, a captive portal (a network that wants you to log in first),
    antivirus "HTTPS scanning", a hosts-file entry.

That difference decides what to do next, and it is exactly what the error
    failed to deserialize JSON ... status 200 OK ... <!doctype html>
means: a web page arrived where Microsoft's data should have been.

How to use it
-------------
Double-click OneClientAuthRepair.exe. Wait a few seconds. Read the RESULT and WHAT TO DO
sections. The same text is saved as OneClientAuthRepair-report.txt next to the program.
Give that file to whoever manages the network if you need to ask for access.

  OneClientAuthRepair.exe --help       shows the options
  exit code: 0 nothing found, 1 warnings only, 2 a problem was found, 3 could not run

What it does NOT do
-------------------
 * It changes nothing: no settings, no registry, no files except the report. It needs
   no installation and no administrator rights.
 * It sends no account details. The Xbox servers are asked about a made-up ticket,
   which they always refuse. Nothing is uploaded anywhere.
 * It does not get around filters, proxies or network rules, and will not. If a school
   or workplace network blocks sign-in, that is the network owner's decision; the
   report helps you ask them about it.
 * It does not fake or bypass a Microsoft login or the ownership check for Minecraft.

Licence: GPL-3.0-only (see LICENSE). Not affiliated with Mojang, Microsoft or Polyfrost.
