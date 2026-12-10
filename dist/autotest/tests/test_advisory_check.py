"""The advisory gate and the security section of the release notes (owner 2026-12-09): the shell suites do the work with saved cargo-deny output."""
import os
import subprocess
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))


class AdvisoryCheck(unittest.TestCase):
    def _suite(self, name):
        r = subprocess.run(["sh", os.path.join(ROOT, "dist/release", name)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("failed 0", r.stdout)

    def test_advisory_gate_and_notes(self):
        self._suite("test-advisory-check.sh")

    def test_stage_release_carries_the_security_section(self):
        self._suite("test-stage-release.sh")


if __name__ == "__main__":
    unittest.main()
