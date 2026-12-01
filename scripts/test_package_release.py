from io import BytesIO
from pathlib import Path
import stat
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import unittest
import zipfile

from package_release import RELEASE_TARGETS, artifact, build_archive, verify_archive


class BinaryArchiveTest(unittest.TestCase):
    def test_build_contains_only_executable_and_mit_notice_on_each_platform(self) -> None:
        with TemporaryDirectory() as files:
            root = Path(files)
            license_file = root / "LICENSE"
            license_file.write_bytes(b"MIT notice fixture\n")
            binary = root / "built-executable"
            binary.write_bytes(b"binary fixture")
            archives = root / "archives"
            archives.mkdir()
            for target in RELEASE_TARGETS:
                name, executable = artifact("v1.2.3", target)
                archive = archives / name
                build_archive(archive, binary, license_file, executable)
                verify_archive(archive, executable, license_file.read_bytes())
                first = archive.read_bytes()
                build_archive(archive, binary, license_file, executable)
                self.assertEqual(first, archive.read_bytes())

            args = [
                sys.executable, str(Path(__file__).with_name("package_release.py")),
                "--tag", "v1.2.3", "--directory", str(archives),
                "--license", str(license_file), "verify",
            ]
            result = subprocess.run(args, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.count("verified "), len(RELEASE_TARGETS))

            (archives / "README.md").write_text("not an artifact")
            result = subprocess.run(args, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("README.md", result.stderr)

    def test_zip_rejects_docs_duplicates_symlinks_and_wrong_notice(self) -> None:
        with TemporaryDirectory() as files:
            path = Path(files) / "sleek.zip"
            for bad in ("README.md", "LICENSE", "symlink", "wrong notice"):
                with self.subTest(bad=bad):
                    with zipfile.ZipFile(path, "w") as archive:
                        if bad == "symlink":
                            info = zipfile.ZipInfo("sleek.exe")
                            info.create_system = 3
                            info.external_attr = stat.S_IFLNK << 16
                            archive.writestr(info, "../elsewhere")
                        else:
                            archive.writestr("sleek.exe", "executable")
                        if bad != "LICENSE":
                            archive.writestr("LICENSE", "altered" if bad == "wrong notice" else "notice")
                        if bad == "README.md":
                            archive.writestr("README.md", "do not distribute")
                        elif bad == "LICENSE":
                            archive.writestr("LICENSE", "notice")
                            with self.assertWarns(UserWarning):
                                archive.writestr("LICENSE", "notice")
                    with self.assertRaises(ValueError):
                        verify_archive(path, "sleek.exe", b"notice")

    def test_tar_rejects_doc_and_non_executable_binary(self) -> None:
        with TemporaryDirectory() as files:
            path = Path(files) / "sleek.tar.gz"
            for mode, entries in ((0o755, ("LICENSE", "sleek", "docs/readme.md")),
                                  (0o644, ("LICENSE", "sleek"))):
                with self.subTest(mode=mode):
                    with tarfile.open(path, "w:gz") as archive:
                        for entry in entries:
                            info = tarfile.TarInfo(entry)
                            info.size = len(b"notice")
                            info.mode = mode
                            archive.addfile(info, BytesIO(b"notice"))
                    with self.assertRaises(ValueError):
                        verify_archive(path, "sleek", b"notice")


if __name__ == "__main__":
    unittest.main()
