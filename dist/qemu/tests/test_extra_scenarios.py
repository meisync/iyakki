import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import all_scenarios  # noqa: E402,F401  (registers every scenario)
import core_scenarios as C  # noqa: E402
import extra_scenarios as E  # noqa: E402
import scenario_candidates as SC  # noqa: E402


class Extra(unittest.TestCase):
    def test_a_page_body_is_its_long_sentences_not_the_sidebar(self):
        words = ["Settings", "Models", "Pick a model for the next message in the chat.", "Preview: squircle icons, gradient style, launcher paged", "Save"]
        self.assertEqual(E.page_body(words), ["Pick a model for the next message in the chat."])

    def test_every_scenario_names_rows_that_exist_in_the_matrix(self):
        feats = SC.feature_rows(os.path.join(SC.ROOT, "FEATURES.md"))
        for sid, rows, _fn in C.SCENARIOS:
            for r in rows:
                if r.endswith("*"):
                    self.assertTrue([f for f in feats if f.startswith(r[:-1])], "%s names %s: no such rows" % (sid, r))
                else:
                    self.assertIn(r, feats, "%s names the row %s, which is not in FEATURES.md" % (sid, r))

    def test_scenario_ids_are_unique(self):
        ids = [s[0] for s in C.SCENARIOS]
        self.assertEqual(len(ids), len(set(ids)))


if __name__ == "__main__":
    unittest.main()
