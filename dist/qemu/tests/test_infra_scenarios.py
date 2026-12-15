"""The infra scenarios (F-QA-19/20/21) are well formed without booting anything: ids unique, rows in FEATURES.md, fakes known, seeds plannable, helpers pure."""
import os
import re
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
sys.path.insert(0, os.path.join(HERE, "..", "..", "autotest"))
import core_scenarios as C  # noqa: E402
import infra_scenarios as S  # noqa: E402
import netfakes  # noqa: E402
import cluster  # noqa: E402,F401

ROOT = os.path.join(HERE, "..", "..", "..")


class Wellformed(unittest.TestCase):
    def test_ids_are_unique_and_registered_in_the_core_harness_with_their_rows(self):
        ids = [i for i, _, _ in S.INFRA]
        self.assertEqual(len(ids), len(set(ids)))
        reg = {sid: rows for sid, rows, _ in C.SCENARIOS}
        for sid, rows, _ in S.INFRA:
            self.assertEqual(reg[sid], rows, sid)

    def test_every_row_a_scenario_names_is_in_the_feature_matrix(self):
        text = open(os.path.join(ROOT, "FEATURES.md")).read()
        for sid, rows, _ in S.INFRA:
            self.assertTrue(rows, sid)
            for r in rows:
                self.assertRegex(text, r"(?m)^\| %s \|" % re.escape(r), "%s names %s" % (sid, r))

    def test_needs_are_known_fakes_or_the_cluster(self):
        for sid, _, needs in S.INFRA:
            for n in needs:
                self.assertIn(n, netfakes.FAKES, "%s needs %s" % (sid, n))

    def test_at_least_five_infra_scenarios_exist(self):
        self.assertGreaterEqual(len(S.INFRA), 5)

    def test_the_seed_helper_plans_with_the_account_home_and_the_guest_urls(self):
        class P:
            names = ["model"]

            def guest_url(self, n):
                return "http://10.0.2.2:1"
        S.NET = P()
        try:
            from seeds import plan, parse_header
            ops = plan(parse_header("provider"), {n: S.NET.guest_url(n) for n in S.NET.names}, home="/home/%s" % C.ADMIN)
            self.assertEqual(ops[0][2], "http://10.0.2.2:1/v1")
        finally:
            S.NET = None


if __name__ == "__main__":
    unittest.main()
