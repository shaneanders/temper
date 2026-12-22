import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from release_check import problems  # noqa: E402

CARGO = '[workspace.package]\nversion = "{}"\n'


class ReleaseCheck(unittest.TestCase):
    def test_matching_version_passes(self):
        self.assertEqual(problems("v0.2.0", CARGO.format("0.2.0")), [])

    def test_prerelease_suffix_must_match_too(self):
        self.assertEqual(problems("v0.2.0-rc.1", CARGO.format("0.2.0-rc.1")), [])
        self.assertEqual(len(problems("v0.2.0-rc.1", CARGO.format("0.2.0"))), 1)

    def test_mismatch(self):
        found = problems("v0.2.0", CARGO.format("0.1.0"))
        self.assertEqual(len(found), 1)
        self.assertIn("Cargo.toml", found[0])

    def test_bad_tag(self):
        self.assertEqual(len(problems("0.2.0", CARGO.format("0.2.0"))), 1)


if __name__ == "__main__":
    unittest.main()
