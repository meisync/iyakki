"""dist/autotest/evidencerows.py: which FEATURES.md rows could cite which check. Pure; reads rows and result files, edits nothing."""
import json, os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import evidencerows as R  # noqa: E402

ROWS = """# x
| F-SDK-1 | UI SDK widget `ListView` with one choice and the `TreeView` | P5 | partial | P2 | 100/50 | none | `a::b::c` | n |
| F-SDK-2 | The DOCTOR shows the firewall is off | P5 | partial | P2 | 100/30 | none | | n |
| F-SDK-3 | Camera pane draws live pictures from a real camera | P5 | partial | P2 | 100/30 | needed | | n |
| F-SDK-4 | A thing nobody checks | P5 | partial | P2 | 100/30 | none | | n |
| F-CORE-1 | The DOCTOR report | P5 | done | P2 | 100/100 | none | | n |
| F-BROW-1 | The browser does something | P5 | partial | P2 | 100/50 | none | | n |
| F-SDK-5 | Old thing | P5 | deprecated | P2 | 100/30 | none | | n |
"""


class Rows(unittest.TestCase):
    def test_only_live_core_and_sdk_rows_with_test_under_100_are_considered(self):
        ids = [r["id"] for r in R.parse_rows(ROWS)]
        self.assertEqual(ids, ["F-SDK-1", "F-SDK-2", "F-SDK-3", "F-SDK-4"])

    def test_widget_names_map_to_pane_checks(self):
        r = R.parse_rows(ROWS)[0]
        self.assertEqual(R.cites(r), ["pane:listview", "pane:listview_multi", "pane:treeview"])

    def test_doctor_words_map_to_doctor_rules(self):
        r = R.parse_rows(ROWS)[1]
        self.assertIn("doctor:firewall-off", R.cites(r))
        self.assertIn("doctor:doctor-report", R.cites(r))

    def test_classes(self):
        by = {r["id"]: R.classify(r) for r in R.parse_rows(ROWS)}
        self.assertEqual(by["F-SDK-1"], "coverable")
        self.assertEqual(by["F-SDK-3"], "needs-hardware-or-decision")
        self.assertEqual(by["F-SDK-4"], "no-check")


class Report(unittest.TestCase):
    def test_only_passing_results_count_as_citable(self):
        with tempfile.TemporaryDirectory() as d:
            for name, st in (("pane_listview", "pass"), ("pane_treeview", "could-not-run"), ("doctor_firewall-off", "fail")):
                with open(os.path.join(d, name + ".json"), "w") as f:
                    json.dump({"check": name.replace("_", ":", 1), "device": "dev", "status": st, "time": "T", "observed": ["o"], "reason": "r"}, f)
            lines = R.report(R.parse_rows(ROWS), R.load_results(d))
            row1 = [l for l in lines if l.startswith("F-SDK-1 ")][0]
            self.assertIn("pass: pane:listview |", row1)
            self.assertIn("could-not-run: pane:treeview |", row1)
            row2 = [l for l in lines if l.startswith("F-SDK-2 ")][0]
            self.assertIn("pass: - |", row2)
            self.assertIn("fail: doctor:firewall-off", row2)

    def test_a_broken_result_file_is_ignored_not_trusted(self):
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "x.json"), "w") as f:
                f.write("{not json")
            with open(os.path.join(d, "y.json"), "w") as f:
                json.dump({"check": "pane:listview", "status": "pass"}, f)  # no device, no time, no observation
            self.assertEqual(R.load_results(d), {})


if __name__ == "__main__":
    unittest.main()
