"""Tests of the scoring functions of dist/features/test-score.py (text only). Run: python3 -m unittest discover dist/features/tests"""
import importlib.util, os, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
spec = importlib.util.spec_from_file_location("test_score", os.path.join(ROOT, "features", "test-score.py"))
ts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ts)


def row(id="F-SET-01", title="A page", pri="P2", it="100/50", manual="none", tests="`a::b::c`", notes=""):
    return ts.Row([id, title, "P1", "partial", pri, it, manual, tests, notes])


class Scoring(unittest.TestCase):
    def test_value_buckets(self):
        self.assertEqual([ts.value_from_points(p) for p in (0, 1, 2, 3, 4, 5, 6, 7, 8, 20)], [1, 1, 2, 2, 3, 3, 4, 4, 5, 5])

    def test_security_title_p0_and_bar_make_value_5(self):
        r = row(id="F-VAULT-05", title="Vault unlock at sign-in", pri="P0")
        pts, _ = ts.value_points(r, {"F-VAULT-05": "BUG"}, {"F-VAULT-05"})
        self.assertGreaterEqual(ts.value_from_points(pts), 5)

    def test_plain_row_is_low_value(self):
        pts, _ = ts.value_points(row(id="F-ZZZ-01", title="A colour"), {}, set())
        self.assertEqual(ts.value_from_points(pts), 1)

    def test_known_issue_class_counts(self):
        a, _ = ts.value_points(row(id="F-ZZZ-01"), {"F-ZZZ-01": "BUG"}, set())
        b, _ = ts.value_points(row(id="F-ZZZ-01"), {"F-ZZZ-01": "UNPROVEN"}, set())
        self.assertEqual((a, b), (2, 1))

    def test_effort_classes(self):
        self.assertEqual(ts.effort_of(row(notes="Fakes only."))[0], 1)
        self.assertEqual(ts.effort_of(row())[0], 2)
        self.assertEqual(ts.effort_of(row(), has_scn=True)[0], 3)
        self.assertEqual(ts.effort_of(row(manual="needed", notes="Manual needed: hear the sound on the speaker."))[0], 4)
        self.assertEqual(ts.effort_of(row(manual="needed", notes="needs an Android phone"))[0], 5)
        self.assertEqual(ts.effort_of(row(notes="Not seen on a real screen."))[0], 4)

    def test_priority_and_ranking(self):
        a, b = row(id="F-A-1", it="100/30"), row(id="F-A-2", it="100/50")
        for r, v, e in ((a, 4, 2), (b, 4, 2)):
            r.value, r.effort = v, e
            r.priority = v * 2 - e
        self.assertEqual(sorted([b, a], key=ts.rank_key)[0].id, "F-A-1")  # tie goes to the lower Test

    def test_never_reach_100(self):
        self.assertTrue(ts.never_reach_100(row(manual="needed", notes="needs an Android phone")))
        self.assertEqual(ts.never_reach_100(row(notes="Fakes only")), "")

    def test_split_cells_and_parse(self):
        c = ts.split_cells("| F-X-1 | a \\| b | P1 | done | P0 | 100/100 | none | `t` | n |")
        self.assertEqual((len(c), c[1]), (9, "a | b"))
        self.assertEqual(row(it="100/70").test, 70)

    def test_lanes_cover_every_row_once(self):
        rows = [row(id="F-%s-%d" % (a, i)) for a in ("AA", "BB", "CC", "DD", "EE") for i in range(1, 4)]
        for r in rows:
            r.value = 1
        bins, key = ts.lanes(rows, 4)
        areas = [k for _, ks in bins for k in ks]
        self.assertEqual(sorted(areas), sorted(set(key.values())))


if __name__ == "__main__":
    unittest.main()
