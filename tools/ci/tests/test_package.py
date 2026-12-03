import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent
REAL_EXE = Path("/usr/local/lib/python3.13/dist-packages/setuptools/cli-64.exe")
sys.path.insert(0, str(TOOLS))

import test_pe_info  # noqa: E402


def make_repo(root: Path):
    (root / "Cargo.toml").write_text('[workspace]\n\n[workspace.package]\nauthors = ["x"]\nversion = "2.14.0"\nedition = "2024"\n\n[profile.release]\nlto = "fat"\n')
    for name in ("LICENSE", "ATTRIBUTION.md", "CHANGES-MINECRAFT-ONECLICK.md"):
        (root / name).write_text(name + " body\n")


def pad_exe(path: Path, data: bytes):
    path.write_bytes(data + b"\0" * max(0, 1_100_000 - len(data)))


def run(args):
    return subprocess.run([sys.executable, "-I", str(TOOLS / "package.py"), *map(str, args)], capture_output=True, text=True)


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.repo = self.tmp / "repo"
        self.repo.mkdir()
        make_repo(self.repo)
        self.crt = self.tmp / "crt"
        self.crt.mkdir()
        for dll in ("vcruntime140.dll", "msvcp140.dll", "vcruntime140_1.dll"):
            (self.crt / dll).write_bytes(b"MZ" + b"\0" * 64)
        self.notices = self.tmp / "n.txt"
        self.notices.write_text("notices")
        self.out = self.tmp / "dist"

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def package(self, exe, crt=None):
        return run(["--exe", exe, "--out", self.out, "--notices", self.notices, "--repo-root", self.repo,
                    "--crt-dir", crt or self.crt, "--commit", "abcdef1234567", "--source-url", "https://example.invalid/repo"])

    def test_good_x64_exe_produces_a_complete_zip(self):
        exe = self.tmp / "app.exe"
        pad_exe(exe, test_pe_info.make_pe())
        result = self.package(exe)
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

        zips = list(self.out.glob("*.zip"))
        self.assertEqual([z.name for z in zips], ["MinecraftOneClick-2.14.0-abcdef1-windows-x64.zip"])
        with zipfile.ZipFile(zips[0]) as z:
            names = set(z.namelist())
            self.assertIsNone(z.testzip())
            top = "Minecraft OneClick/"
            for required in ("MinecraftOneClick.exe", "vcruntime140.dll", "msvcp140.dll", "README.txt", "LICENSE",
                             "ATTRIBUTION.md", "CHANGES-MINECRAFT-ONECLICK.md", "THIRD_PARTY_NOTICES.txt", "SOURCE.txt", "metadata/", "clusters/"):
                self.assertIn(top + required, names)
            self.assertIn("2.14.0-abcdef1", z.read(top + "README.txt").decode())
            self.assertIn("https://example.invalid/repo", z.read(top + "SOURCE.txt").decode())
        report = json.loads((self.out / "package-result.json").read_text())
        self.assertEqual(report["exe"]["machine"], "x64")
        self.assertIn(report["sha256"], (self.out / "SHA256SUMS.txt").read_text())

    def test_real_msvc_built_exe_is_accepted_when_its_runtime_is_shipped(self):
        if not REAL_EXE.exists():
            self.skipTest("no real PE available")
        exe = self.tmp / "real.exe"
        pad_exe(exe, REAL_EXE.read_bytes())
        result = self.package(exe)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("vcruntime140.dll", result.stdout)

    def test_missing_runtime_dll_is_a_hard_failure(self):
        exe = self.tmp / "app.exe"
        pad_exe(exe, test_pe_info.make_pe(imports=("KERNEL32.dll", "VCRUNTIME140.dll", "MSVCP140_9.dll")))
        result = self.package(exe)
        self.assertEqual(result.returncode, 1)
        self.assertIn("msvcp140_9.dll", result.stderr)
        self.assertEqual(list(self.out.glob("*.zip")), [])

    def test_wrong_cpu_is_rejected(self):
        exe = self.tmp / "app.exe"
        pad_exe(exe, test_pe_info.make_pe(machine=test_pe_info.pe_info.MACHINE_X86, plus=False))
        result = self.package(exe)
        self.assertEqual(result.returncode, 1)
        self.assertIn("not a Windows x64", result.stderr)

    def test_admin_manifest_is_rejected(self):
        exe = self.tmp / "app.exe"
        pad_exe(exe, test_pe_info.make_pe() + b'<requestedExecutionLevel level="requireAdministrator"/>')
        result = self.package(exe)
        self.assertEqual(result.returncode, 1)
        self.assertIn("administrator", result.stderr)

    def test_not_an_exe_is_rejected(self):
        exe = self.tmp / "app.exe"
        pad_exe(exe, b"#!/bin/sh\n")
        self.assertEqual(self.package(exe).returncode, 1)

    def test_missing_licence_file_blocks_packaging(self):
        (self.repo / "LICENSE").unlink()
        exe = self.tmp / "app.exe"
        pad_exe(exe, test_pe_info.make_pe())
        result = self.package(exe)
        self.assertEqual(result.returncode, 1)
        self.assertIn("LICENSE", result.stderr)


if __name__ == "__main__":
    unittest.main()
