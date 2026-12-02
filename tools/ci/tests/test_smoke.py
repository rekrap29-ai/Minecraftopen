import json
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
FAKE_OK = """#!/bin/sh
mkdir -p data/logs
echo started > data/logs/latest.log
: > data/user_data.db
sleep 60
"""
FAKE_CRASH = "#!/bin/sh\necho boom >&2\nexit 3\n"
FAKE_NO_DATA = "#!/bin/sh\nsleep 60\n"


def build_zip(tmp: Path, script: str) -> Path:
    path = tmp / "t.zip"
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("Minecraft OneClick/MinecraftOneClick.exe", script)
        z.writestr("Minecraft OneClick/data/KEEP-THIS-FOLDER-NEXT-TO-THE-EXE.txt", "keep")
    return path


def smoke(zip_path: Path, out: Path, seconds="3"):
    proc = subprocess.run(
        [sys.executable, "-I", str(TOOLS / "smoke_test.py"), "--zip", str(zip_path), "--out", str(out), "--seconds", seconds],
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
            self.assertTrue(any("data/" in f for f in result["failures"]))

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
