import json
import subprocess
import sys
from pathlib import Path

ALLOWED = {
    "sleek-core": set(),
    "sleek-adapters": {"sleek-core"},
    "sleek": {"sleek-core", "sleek-adapters"},
}


def violations(packages):
    names = {package["name"] for package in packages}
    errors = [f"undeclared Sleek crate: {name}" for name in sorted(names - ALLOWED.keys())]
    for package in packages:
        origin = package["name"]
        if origin not in ALLOWED:
            continue
        destinations = {dep["name"] for dep in package["dependencies"]} & (names | ALLOWED.keys())
        for destination in sorted(destinations - ALLOWED[origin]):
            errors.append(
                f"forbidden Sleek crate dependency: {origin} -> {destination}; "
                "place the contract in core and wire the implementation at the CLI entrypoint"
            )
    return errors


def main():
    manifest = Path(__file__).resolve().parents[1] / "Cargo.toml"
    cargo = subprocess.run(
        ["cargo", "metadata", "--manifest-path", str(manifest), "--offline",
         "--no-deps", "--format-version", "1"],
        capture_output=True, text=True,
    )
    if cargo.returncode:
        print(cargo.stderr, file=sys.stderr, end="")
        return cargo.returncode
    errors = violations(json.loads(cargo.stdout)["packages"])
    for error in errors:
        print(error, file=sys.stderr)
    if not errors:
        print("Sleek crate boundaries: passed")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
