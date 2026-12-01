#!/usr/bin/env python3
"""Render the Sleek Homebrew formula from the exact archives being published."""
from argparse import ArgumentParser
from pathlib import Path
import hashlib
import re


TARGETS = {
    "macos": {"arm": "aarch64-apple-darwin", "intel": "x86_64-apple-darwin"},
    "linux": {
        "arm": "aarch64-unknown-linux-gnu",
        "intel": "x86_64-unknown-linux-gnu",
    },
}
TAG_PATTERN = r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
REPO_PATTERN = r"[a-zA-Z0-9-]+/[a-zA-Z0-9_.-]+"


def render(repository: str, tag: str, directory: Path) -> str:
    if not re.fullmatch(REPO_PATTERN, repository):
        raise ValueError("repository must have owner/name format")
    if not re.fullmatch(TAG_PATTERN, tag):
        raise ValueError("tag must be a stable version like v1.2.3")

    homepage = f"https://github.com/{repository}"
    version = tag[1:]
    lines = [
        "class Sleek < Formula",
        '  desc "Shared repository workflows for coding agents"',
        f'  homepage "{homepage}"',
        f'  version "{version}"',
        '  license "MIT"',
        "",
    ]
    for system, arches in TARGETS.items():
        lines.append(f"  on_{system} do")
        for arch, target in arches.items():
            archive = f"sleek-{tag}-{target}.tar.gz"
            checksum = hashlib.sha256((directory / archive).read_bytes()).hexdigest()
            lines.extend([
                f"    on_{arch} do",
                f'      url "{homepage}/releases/download/{tag}/{archive}"',
                f'      sha256 "{checksum}"',
                "    end",
                "",
            ])
        lines[-1] = "  end"
        lines.append("")

    lines.extend([
        "  def install",
        '    bin.install "sleek"',
        '    pkgshare.install "LICENSE"',
        "  end",
        "",
        "  def caveats",
        "    <<~EOS",
        "      Run sleek setup --dry-run to preview setup.",
        "      Run sleek setup --apply to initialize ~/.sleek and attach selected agents.",
        "    EOS",
        "  end",
        "",
        "  test do",
        '    assert_equal "sleek #{version}", shell_output("#{bin}/sleek --version").strip',
        '    assert_predicate pkgshare/"LICENSE", :file?',
        '    ENV["SLEEK_HOME"] = (testpath/".sleek").to_s',
        '    shell_output("#{bin}/sleek setup --dry-run")',
        '    refute (testpath/".sleek").exist?',
        "  end",
        "end",
        "",
    ])
    return "\n".join(lines)


def main() -> None:
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--repository", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    try:
        print(render(args.repository, args.tag, args.directory), end="")
    except (ValueError, OSError) as error:
        parser.exit(1, f"formula generation failed: {error}\n")


if __name__ == "__main__":
    main()
