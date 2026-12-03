import json
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
FAKE_OK = """#!/bin/sh
mkdir -p config/logs
echo started > config/logs/latest.log
: > user_data.db
sleep 60
"""

FAKE_DATA_FOLDER = """#!/bin/sh
mkdir -p data/logs config
sleep 60
"""

# Pretends to be a launcher that adopts the copied instances; `EXTRA` is spliced in to
# misbehave. It is a Python script so it can write a real SQLite database.
FAKE_ADOPTER = """#!/usr/bin/env python3
import os, sqlite3, time
os.makedirs("config/logs", exist_ok=True)
open("config/logs/latest.log", "w").write("up\\n")
EXTRA
con = sqlite3.connect("user_data.db")
con.execute("create table clusters (folder_name text, mc_version text, mc_loader_version text)")
con.execute("insert into clusters values (?,?,?)", ("Simply Optimized new one (2)", "1.21.11", "0.19.5"))
con.commit(); con.close()
time.sleep(60)
"""
FAKE_CRASH = "#!/bin/sh\necho boom >&2\nexit 3\n"
FAKE_NO_DATA = "#!/bin/sh\nsleep 60\n"


def build_zip(tmp: Path, script: str) -> Path:
    path = tmp / "t.zip"
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("Minecraft OneClick/MinecraftOneClick.exe", script)
        z.writestr("Minecraft OneClick/metadata/", "")
        z.writestr("Minecraft OneClick/clusters/", "")
    return path


def smoke(zip_path: Path, out: Path, seconds="3", *extra):
    proc = subprocess.run(
        [sys.executable, "-I", str(TOOLS / "smoke_test.py"), "--zip", str(zip_path), "--out", str(out), "--seconds", seconds,
         *extra],
        capture_output=True, text=True,
    )
    return proc, json.loads((out / "smoke-test-result.json").read_text())


class SmokeTests(unittest.TestCase):
    def test_a_healthy_portable_app_passes_and_logs_are_kept(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_OK), tmp / "out")
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertTrue(result["passed"])
            self.assertTrue(result["checks"]["alive"])
            self.assertIn("user_data.db", result["data_entries"])
            self.assertTrue((tmp / "out" / "logs" / "latest.log").is_file())

    def test_a_crash_on_startup_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_CRASH), tmp / "out")
            self.assertEqual(proc.returncode, 1)
            self.assertEqual(result["exit_code"], 3)
            self.assertTrue(any("exited by itself" in f for f in result["failures"]))

    def test_an_app_that_writes_nothing_to_data_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_NO_DATA), tmp / "out")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("config/" in f for f in result["failures"]))

    def test_a_data_folder_means_the_old_layout_is_still_in_use(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_DATA_FOLDER), tmp / "out")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("data/" in f for f in result["failures"]))

    def test_copied_folders_that_are_left_alone_and_adopted_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_ADOPTER.replace("EXTRA", "")), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertTrue(result["checks"]["copied_files_untouched"])
            self.assertTrue(result["checks"]["copied_instances_adopted"])
            self.assertGreater(result["fixture_files"], 10)

    def test_a_deleted_world_is_a_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            evil = 'os.remove("clusters/Simply Optimized new one (2)/saves/My World/level.dat")'
            proc, result = smoke(build_zip(tmp, FAKE_ADOPTER.replace("EXTRA", evil)), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("level.dat" in f for f in result["failures"]))

    def test_a_rewritten_library_is_a_failure_but_bookkeeping_is_only_a_warning(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            evil = (
                'open("metadata/libraries/example/lib/1.0/lib-1.0.jar", "w").write("x")\n'
                'open("clusters/Simply Optimized new one (2)/.instance.json", "w").write("{}")'
            )
            proc, result = smoke(build_zip(tmp, FAKE_ADOPTER.replace("EXTRA", evil)), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("lib-1.0.jar" in f for f in result["failures"]))
            self.assertFalse(any(".instance.json" in f for f in result["failures"]))
            self.assertTrue(any(".instance.json" in w for w in result["warnings"]))

    def test_a_refreshed_download_cache_is_only_a_warning(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            evil = 'open("metadata/caches/versions.json", "w").write("[]")'
            proc, result = smoke(build_zip(tmp, FAKE_ADOPTER.replace("EXTRA", evil)), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertTrue(any("caches/versions.json" in w for w in result["warnings"]))

    def test_instances_that_were_not_adopted_fail(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            proc, result = smoke(build_zip(tmp, FAKE_OK), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("did not adopt" in f for f in result["failures"]))

    def test_a_second_assets_tree_beside_the_exe_is_a_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            evil = 'os.makedirs("assets/objects", exist_ok=True)'
            proc, result = smoke(build_zip(tmp, FAKE_ADOPTER.replace("EXTRA", evil)), tmp / "out", "3", "--transferred-folders")
            self.assertEqual(proc.returncode, 1)
            self.assertTrue(any("'assets'" in f for f in result["failures"]))

    def test_a_zip_without_the_exe_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            bad = tmp / "bad.zip"
            with zipfile.ZipFile(bad, "w") as z:
                z.writestr("Minecraft OneClick/readme.txt", "x")
            proc, result = smoke(bad, tmp / "out")
            self.assertEqual(proc.returncode, 1)

    def test_host_change_detection(self):
        sys.path.insert(0, str(TOOLS))
        import smoke_test
        self.assertEqual(smoke_test.host_changes({"k": False}, {"k": False}), [])
        self.assertEqual(len(smoke_test.host_changes({"k": False, "r": ["a"]}, {"k": True, "r": ["a"]})), 1)
        self.assertEqual(len(smoke_test.host_changes({"r": ["a"]}, {"r": ["a", "b"]})), 1)


if __name__ == "__main__":
    unittest.main()
