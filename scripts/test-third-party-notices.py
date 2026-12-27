"""Run with python3 scripts/test-third-party-notices.py (no network or GUI)."""

import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

notices = runpy.run_path(str(Path(__file__).with_name("third-party-notices.py")))
build = notices["build_notices"]


class NoticesTests(unittest.TestCase):
    def test_missing_empty_or_metadata_only_fails_by_name(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package = {"manifest_path": str(root / "Cargo.toml"), "license_file": None, "license": "MIT"}
            (root / "NOTICE").write_text("Attribution")
            (root / "LICENSE.spdx").write_text("SPDXVersion: SPDX-2.1")
            for content in (None, "  \n", "MIT", "SPDX-License-Identifier: MIT"):
                if content is not None:
                    (root / "LICENSE").write_text(content)
                with self.assertRaisesRegex(SystemExit, "objc2 99.0.0"):
                    notices["crate_texts"](package, "objc2 99.0.0", {})

    def test_platform_and_feature_gate(self):
        # Use the CI toolchain's actual copyright and license files.
        with patch.dict(build.__globals__, runtime_packages=lambda *_: []):
            for target, features, enabled in [
                ("aarch64-apple-darwin", "win7", False),
                ("x86_64-pc-windows-msvc", "", False),
                ("x86_64-pc-windows-msvc", "win7", True),
                ("i686-pc-windows-msvc", "win7", True),
            ]:
                result = build(target, features)
                self.assertIn("Rust standard library", result)
                self.assertIn("COPYRIGHT-library.html", result)
                for project, version, license_id in notices["WIN7_LIBRARIES"]:
                    text = (notices["SCRIPTS"] / "licenses" / f"{project}.txt").read_text(encoding="utf-8").strip()
                    self.assertEqual(f"{project} {version} ({license_id})" in result, enabled)
                    self.assertEqual(f"{project}/archive/refs/tags/{version}.zip" in result, enabled)
                    self.assertEqual(text in result, enabled)


if __name__ == "__main__":
    unittest.main()
