import json
import subprocess
import tempfile
import unittest
from pathlib import Path

from check_crate_boundaries import violations


class CrateBoundariesTest(unittest.TestCase):
    def test_compilable_fixture_distinguishes_inward_and_outward_dependencies(self):
        for origin, destination, should_pass in (
            ("sleek-adapters", "sleek-core", True),
            ("sleek-core", "sleek-adapters", False),
        ):
            with self.subTest(origin=origin), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / "Cargo.toml").write_text(
                    '[workspace]\nmembers = ["sleek-core", "sleek-adapters"]\nresolver = "2"\n',
                    encoding="utf-8",
                )
                for name in (origin, destination):
                    crate = root / name
                    (crate / "src").mkdir(parents=True)
                    (crate / "src" / "lib.rs").write_text("", encoding="utf-8")
                    manifest = f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
                    if name == origin:
                        manifest += (
                            f'[dependencies]\naliased = {{ package = "{destination}", '
                            f'path = "../{destination}" }}\n'
                        )
                    (crate / "Cargo.toml").write_text(manifest, encoding="utf-8")
                subprocess.run(
                    ["cargo", "check", "--workspace", "--offline", "--quiet"],
                    cwd=root, check=True, capture_output=True,
                )
                metadata = subprocess.check_output(
                    ["cargo", "metadata", "--offline", "--no-deps", "--format-version", "1"],
                    cwd=root, text=True,
                )
                errors = violations(json.loads(metadata)["packages"])
                if should_pass:
                    self.assertEqual([], errors)
                else:
                    self.assertEqual(1, len(errors))
                    self.assertIn(
                        "forbidden Sleek crate dependency: sleek-core -> sleek-adapters", errors[0]
                    )


if __name__ == "__main__":
    unittest.main()
