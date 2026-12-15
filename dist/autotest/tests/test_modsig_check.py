"""The module signature gate (KI-3944): a release root whose kernel modules are unsigned is refused (Secure Boot locks the kernel down and rejects
them), lean-image.sh and repack.sh will not make an unsigned release image, and sign-modules-in-root.sh repairs a finished root. The shell test does the work."""
import os
import subprocess
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))


class ModsigCheck(unittest.TestCase):
    def test_shell_suite(self):
        r = subprocess.run(["bash", os.path.join(ROOT, "dist/release/test-modsig-check.sh")], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("test-modsig-check: ok", r.stdout)


if __name__ == "__main__":
    unittest.main()
