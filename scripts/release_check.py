#!/usr/bin/env -S python3 -I
"""Check that a release tag matches the workspace version.

A tag `vX.Y.Z[-suffix]` needs `version = "X.Y.Z[-suffix]"` in the workspace
Cargo.toml. Prints `version=` and `prerelease=true|false` on success, for the
release workflow. Standard library only.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TAG = re.compile(r"v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)")


def problems(tag: str, cargo_toml: str) -> list[str]:
    m = TAG.fullmatch(tag)
    if not m:
        return [f"tag {tag!r} is not vMAJOR.MINOR.PATCH[-suffix]"]
    version = m.group(1)
    cargo = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    if cargo != version:
        return [f"Cargo.toml has version {cargo}, tag says {version}"]
    return []


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: release_check.py vX.Y.Z", file=sys.stderr)
        return 2
    tag = sys.argv[1]
    found = problems(tag, (ROOT / "Cargo.toml").read_text())
    for p in found:
        print(f"error: {p}", file=sys.stderr)
    if found:
        return 1
    print(f"version={tag.removeprefix('v')}")
    print(f"prerelease={'true' if '-' in tag else 'false'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
