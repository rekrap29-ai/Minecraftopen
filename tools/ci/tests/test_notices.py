import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import third_party_notices as tpn  # noqa: E402


def write_crate(root: Path, name: str, version: str, license_expr: str, files: dict[str, str], deps=()):
    crate = root / name
    (crate / "src").mkdir(parents=True)
    dep_lines = "".join(f'{d} = {{ path = "../{d}" }}\n' for d in deps)
    (crate / "Cargo.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "{version}"\nedition = "2021"\n'
        + (f'license = "{license_expr}"\n' if license_expr else "")
        + f"[dependencies]\n{dep_lines}"
    )
    (crate / "src" / "lib.rs").write_text("")
    for fname, body in files.items():
        (crate / fname).write_text(body)
    return crate


class NoticeTests(unittest.TestCase):
    def test_lists_crates_dedupes_texts_and_flags_missing_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            mit = "MIT License\n\nCopyright (c) A\n\nPermission is hereby granted..."
            write_crate(tmp, "alpha", "1.0.0", "MIT OR Apache-2.0", {"LICENSE-MIT": mit, "LICENSE-APACHE": "Apache License 2.0 text"})
            write_crate(tmp, "beta", "2.1.0", "MIT", {"LICENSE": mit})
            write_crate(tmp, "gamma", "0.3.0", "BSD-3-Clause", {})
            # a workspace root that depends on all three (path deps, no network needed)
            (tmp / "app" / "src").mkdir(parents=True)
            (tmp / "app" / "Cargo.toml").write_text(
                '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\n'
                '[dependencies]\nalpha = { path = "../alpha" }\nbeta = { path = "../beta" }\ngamma = { path = "../gamma" }\n'
                "[workspace]\n"
            )
            (tmp / "app" / "src" / "main.rs").write_text("fn main(){}")

            meta = subprocess.run(
                ["cargo", "metadata", "--format-version", "1", "--offline"],
                cwd=tmp / "app", capture_output=True, text=True,
            )
            self.assertEqual(meta.returncode, 0, meta.stderr)
            data = json.loads(meta.stdout)

            packages = tpn.reachable_packages(data)
            self.assertEqual([p["name"] for p in packages], ["alpha", "beta", "gamma"])  # 'app' excluded

            text, stats = tpn.build_notice(packages, tmp)
            self.assertEqual(stats["crates"], 3)
            # alpha's MIT text and beta's identical MIT text collapse into one entry
            self.assertEqual(text.count("Copyright (c) A"), 1)
            self.assertIn("Used by: alpha 1.0.0, beta 2.1.0", text)
            self.assertIn("Apache License 2.0 text", text)
            self.assertEqual(stats["without_file"], ["gamma 0.3.0 (BSD-3-Clause)"])
            self.assertIn("* gamma 0.3.0 - BSD-3-Clause", text)
            self.assertIn("GPL-3.0-only", text)

    def test_licence_file_matching(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            names = {
                "LICENSE": True, "LICENSE-MIT": True, "LICENSE-APACHE": True, "LICENCE.md": True,
                "COPYING": True, "COPYING.LESSER": True, "UNLICENSE": True, "license.txt": True,
                "license_gen.rs": False, "licensing.rs": False, "Cargo.toml": False, "README.md": False,
            }
            for name in names:
                (tmp / name).write_text("x")
            for name, expected in names.items():
                self.assertEqual(tpn.is_license_file(tmp / name), expected, name)

    def test_cli_refuses_an_empty_notice(self):
        with tempfile.TemporaryDirectory() as tmp:
            meta = Path(tmp) / "m.json"
            meta.write_text(json.dumps({"packages": [], "workspace_members": [], "resolve": {"nodes": []}}))
            rc = subprocess.run(
                [sys.executable, "-I", str(HERE.parent / "third_party_notices.py"),
                 "--metadata", str(meta), "--out", str(Path(tmp) / "out.txt")],
                capture_output=True, text=True,
            )
            self.assertEqual(rc.returncode, 1)
            self.assertFalse((Path(tmp) / "out.txt").exists())


if __name__ == "__main__":
    unittest.main()
