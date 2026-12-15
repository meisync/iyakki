"""The `pair` profile of run.py: its scenarios, its own 60 GB disk guard, and that the other profiles are untouched."""
import os
import sys
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import run  # noqa: E402


def entry(rows, script):
    return {"rows": rows, "targets": ["qemu"], "file": "/x/%s.scn" % rows[0], "meta": {"host-script": script} if script else {}, "steps": []}


class PairProfileTests(unittest.TestCase):
    def test_pair_selects_only_the_pair_scenarios_and_qemu_leaves_them_out(self):
        a = entry(["F-FLEET-19"], "dist/qemu/pair-test.py")
        b = entry(["F-CORE-07"], None)
        run_pair, _ = run.select([a, b], "pair")
        run_qemu, _ = run.select([a, b], "qemu")
        self.assertEqual(run_pair, [a])
        self.assertEqual(run_qemu, [b])

    def test_the_pair_profile_is_a_qemu_level_result(self):
        self.assertEqual(run.TARGET_OF_PROFILE["pair"], "qemu")

    def test_pair_guard_wants_60_gb_free_and_ignores_the_percentage(self):
        u = mock.Mock(total=1800 * 2**30, used=1570 * 2**30, free=230 * 2**30)   # 87 percent used: the old rule refuses, the pair rule allows
        with mock.patch("shutil.disk_usage", return_value=u):
            self.assertFalse(run.disk_ok("/"))
            self.assertTrue(run.disk_ok_for("pair", "/"))
            self.assertFalse(run.disk_ok_for("qemu", "/"))

    def test_pair_guard_refuses_below_60_gb_free(self):
        u = mock.Mock(total=1800 * 2**30, used=1000 * 2**30, free=59 * 2**30)
        with mock.patch("shutil.disk_usage", return_value=u):
            self.assertFalse(run.disk_ok_for("pair", "/"))

    def test_pair_is_not_a_boot_profile(self):
        self.assertNotIn("pair", run.PROFILES)


if __name__ == "__main__":
    unittest.main()
