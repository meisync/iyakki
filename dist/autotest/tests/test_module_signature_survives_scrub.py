"""The path scrub of post-build must not leave a kernel module with a signature that no longer matches (KI-1050 context: Secure Boot refused
nvidia.ko on a Lenovo Legion Pro 5, "Key was rejected by service"). The shell test does the work; this runs it in the gate."""
import os
import subprocess
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))


class ModuleSignatureSurvivesScrub(unittest.TestCase):
    def test_a_module_changed_by_the_scrub_loses_its_old_signature(self):
        r = subprocess.run(["sh", os.path.join(ROOT, "dist/buildroot/test-scrub-signed-module.sh")], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("ok", r.stdout)

    def test_the_repack_drops_and_renews_the_signature_of_out_of_tree_modules(self):
        text = open(os.path.join(ROOT, "dist/buildroot/repack.sh")).read()
        self.assertIn("strip-modsig.sh", text, "the repack must drop an old signature before it signs the modules under updates/")
        self.assertLess(text.index("strip-modsig.sh"), text.index("nalready=$((nalready + 1))"), "strip first, then sign what carries no signature")


if __name__ == "__main__":
    unittest.main()
