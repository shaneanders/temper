import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from release_check import problems  # noqa: E402

CARGO = '[workspace.package]\nversion = "{}"\n'
META = '<component><releases>{}</releases></component>'


def release(v):
    return f'<release version="{v}" date="2026-11-30"/>'


class ReleaseCheck(unittest.TestCase):
    def test_matching_versions_pass(self):
        self.assertEqual(problems("v0.2.0", CARGO.format("0.2.0"), META.format(release("0.2.0"))), [])

    def test_prerelease_suffix_must_match_too(self):
        self.assertEqual(
            problems("v0.2.0-rc.1", CARGO.format("0.2.0-rc.1"), META.format(release("0.2.0-rc.1"))), []
        )

    def test_cargo_mismatch(self):
        found = problems("v0.2.0", CARGO.format("0.1.0"), META.format(release("0.2.0")))
        self.assertEqual(len(found), 1)
        self.assertIn("Cargo.toml", found[0])

    def test_missing_metainfo_release(self):
        found = problems("v0.2.0", CARGO.format("0.2.0"), META.format(release("0.1.0")))
        self.assertEqual(len(found), 1)
        self.assertIn("metainfo", found[0])

    def test_bad_tag(self):
        self.assertEqual(len(problems("0.2.0", CARGO.format("0.2.0"), META.format(""))), 1)


if __name__ == "__main__":
    unittest.main()
