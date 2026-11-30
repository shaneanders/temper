#!/usr/bin/env -S python3 -I
"""Check that a release tag matches the version everywhere it is recorded.

A tag `vX.Y.Z[-suffix]` needs `version = "X.Y.Z[-suffix]"` in the workspace
Cargo.toml and a matching <release> in the AppStream metainfo. Prints
`prerelease=true|false` on success, for the release workflow. Standard library only.
"""

import re
import sys
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
METAINFO = ROOT / "crates/temper/data/io.github.shaneanders.Temper.metainfo.xml"
TAG = re.compile(r"v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)")


def problems(tag: str, cargo_toml: str, metainfo: str) -> list[str]:
    m = TAG.fullmatch(tag)
    if not m:
        return [f"tag {tag!r} is not vMAJOR.MINOR.PATCH[-suffix]"]
    version = m.group(1)
    found = []
    cargo = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    if cargo != version:
        found.append(f"Cargo.toml has version {cargo}, tag says {version}")
    releases = [r.get("version") for r in ET.fromstring(metainfo).iter("release")]
    if version not in releases:
        found.append(f"metainfo has no <release version=\"{version}\">")
    return found


def main() -> int:
    if len(sys.argv) != 2:
        print("usage: release_check.py vX.Y.Z", file=sys.stderr)
        return 2
    tag = sys.argv[1]
    found = problems(tag, (ROOT / "Cargo.toml").read_text(), METAINFO.read_text())
    for p in found:
        print(f"error: {p}", file=sys.stderr)
    if found:
        return 1
    print(f"prerelease={'true' if '-' in tag else 'false'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
