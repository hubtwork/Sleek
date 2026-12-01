#!/usr/bin/env python3
"""Build and verify binary-only Sleek archives with their required MIT notice."""
from argparse import ArgumentParser
import gzip
from io import BytesIO
from pathlib import Path
import re
import stat
import tarfile
import zipfile


RELEASE_TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
)
TAG_PATTERN = r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$"


def artifact(tag: str, target: str) -> tuple[str, str]:
    if not re.fullmatch(TAG_PATTERN, tag):
        raise ValueError("tag must be a stable version like v1.2.3")
    if target not in RELEASE_TARGETS:
        raise ValueError(f"unknown release target {target}")
    windows = target.endswith("-windows-msvc")
    extension = "zip" if windows else "tar.gz"
    binary = "sleek.exe" if windows else "sleek"
    return f"sleek-{tag}-{target}.{extension}", binary


def build_archive(output: Path, binary: Path, license_file: Path, name: str) -> None:
    files = ((name, binary.read_bytes(), 0o755), ("LICENSE", license_file.read_bytes(), 0o644))
    if output.suffix == ".zip":
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, body, mode in files:
                info = zipfile.ZipInfo(name)
                info.create_system = 3
                info.external_attr = (stat.S_IFREG | mode) << 16
                archive.writestr(info, body, compress_type=zipfile.ZIP_DEFLATED)
    else:
        with output.open("wb") as raw:
            with gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode="w") as archive:
                    for name, body, mode in files:
                        info = tarfile.TarInfo(name)
                        info.size = len(body)
                        info.mode = mode
                        archive.addfile(info, BytesIO(body))


def verify_archive(path: Path, binary: str, license_body: bytes) -> None:
    allowed = sorted((binary, "LICENSE"))
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            members = archive.infolist()
            if sorted(member.filename for member in members) != allowed:
                raise ValueError(f"{path.name}: expected exactly {allowed}")
            if any(member.is_dir() or (member.create_system == 3
                   and not stat.S_ISREG(member.external_attr >> 16)) for member in members):
                raise ValueError(f"{path.name}: all ZIP entries must be regular files")
            if archive.testzip() is not None:
                raise ValueError(f"{path.name}: corrupt ZIP data")
            actual = archive.read("LICENSE")
    else:
        with tarfile.open(path, "r:gz") as archive:
            members = archive.getmembers()
            if sorted(member.name for member in members) != allowed:
                raise ValueError(f"{path.name}: expected exactly {allowed}")
            if not all(member.isfile() for member in members):
                raise ValueError(f"{path.name}: all tar entries must be regular files")
            if not archive.getmember(binary).mode & stat.S_IXUSR:
                raise ValueError(f"{path.name}: Sleek must be executable")
            notice = archive.extractfile("LICENSE")
            assert notice is not None  # LICENSE is known to be a regular file.
            with notice:
                actual = notice.read()
    if actual != license_body:
        raise ValueError(f"{path.name}: LICENSE differs from the repository notice")


def main() -> None:
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--license", type=Path, default=Path("LICENSE"))
    jobs = parser.add_subparsers(dest="command", required=True)
    build = jobs.add_parser("build")
    build.add_argument("--target", required=True, choices=RELEASE_TARGETS)
    build.add_argument("--binary", required=True, type=Path)
    verify = jobs.add_parser("verify")
    verify.add_argument("--target", choices=RELEASE_TARGETS)
    args = parser.parse_args()

    try:
        if args.command == "build":
            archive, name = artifact(args.tag, args.target)
            args.directory.mkdir(parents=True, exist_ok=True)
            build_archive(args.directory / archive, args.binary, args.license, name)
            verify_archive(args.directory / archive, name, args.license.read_bytes())
        else:
            targets = (args.target,) if args.target else RELEASE_TARGETS
            expected = dict(artifact(args.tag, target) for target in targets)
            actual = {path.name for path in args.directory.iterdir()}
            if not args.target and actual != set(expected):
                raise ValueError(
                    f"unexpected release files; missing={sorted(set(expected) - actual)}, "
                    f"extra={sorted(actual - set(expected))}"
                )
            license_body = args.license.read_bytes()
            for path, binary in expected.items():
                verify_archive(args.directory / path, binary, license_body)
                print(f"verified {path}: {binary}, LICENSE")
    except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as error:
        parser.exit(1, f"Invalid release package: {error}\n")


if __name__ == "__main__":
    main()
