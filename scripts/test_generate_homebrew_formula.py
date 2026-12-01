from pathlib import Path
from tempfile import TemporaryDirectory
import hashlib
import unittest

from generate_homebrew_formula import TARGETS, render


class HomebrewFormulaTest(unittest.TestCase):
    def test_formula_points_to_each_matching_archive_with_its_digest(self) -> None:
        with TemporaryDirectory() as files:
            directory = Path(files)
            archives = {}
            for arches in TARGETS.values():
                for target in arches.values():
                    name = f"sleek-v1.2.3-{target}.tar.gz"
                    binary = target.encode()
                    (directory / name).write_bytes(binary)
                    archives[name] = hashlib.sha256(binary).hexdigest()

            formula = render("hubtwork/Sleek", "v1.2.3", directory)
            self.assertIn('version "1.2.3"', formula)
            self.assertIn('bin.install "sleek"', formula)
            self.assertIn('license "MIT"', formula)
            self.assertIn('pkgshare.install "LICENSE"', formula)
            self.assertIn("sleek setup --apply", formula)
            self.assertIn("sleek setup --dry-run", formula)
            self.assertIn('refute (testpath/".sleek").exist?', formula)
            for name, digest in archives.items():
                self.assertIn(
                    f'url "https://github.com/hubtwork/Sleek/releases/download/v1.2.3/{name}"\n'
                    f'      sha256 "{digest}"',
                    formula,
                )

    def test_missing_platform_and_unstable_tag_fail_instead_of_publishing(self) -> None:
        with TemporaryDirectory() as files:
            directory = Path(files)
            with self.assertRaises(FileNotFoundError):
                render("hubtwork/Sleek", "v1.2.3", directory)
            with self.assertRaises(ValueError):
                render("hubtwork/Sleek", "v1.2.3-rc.1", directory)
            with self.assertRaises(ValueError):
                render("invalid", "v1.2.3", directory)


if __name__ == "__main__":
    unittest.main()
