import importlib.util
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("run_cycle", os.path.join(HERE, "..", "run-cycle.py"))
rc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rc)

BEFORE = {"scenario": "b.json", "status": "PASS", "steps": 10, "failed": 0, "report": "before ok"}
AFTER = {"scenario": "a.json", "status": "PASS", "steps": 16, "failed": 0, "rows": ["F-SDK-760"], "report": "after ok"}


class MergeTests(unittest.TestCase):
    def test_all_three_parts_must_pass(self):
        run = rc.merge(BEFORE, True, "restarted", AFTER, "a.json")
        self.assertEqual(run["status"], "PASS")
        self.assertEqual(run["scenario"], "a.json")
        self.assertEqual((run["steps"], run["failed"]), (26, 0))
        self.assertIn("restarted", run["report"])
        self.assertEqual(run["rows"], ["F-SDK-760"])

    def test_a_failed_before_part_fails_the_run(self):
        run = rc.merge(dict(BEFORE, status="FAIL", failed=1), True, "restarted", AFTER, "a.json")
        self.assertEqual(run["status"], "FAIL")
        self.assertEqual(run["failed"], 1)

    def test_a_failed_action_fails_the_run_and_counts_as_a_failed_step(self):
        run = rc.merge(BEFORE, False, "refused", AFTER, "a.json")
        self.assertEqual(run["status"], "FAIL")
        self.assertEqual(run["failed"], 1)
        self.assertIn("refused", run["report"])

    def test_a_failed_after_part_fails_the_run(self):
        run = rc.merge(BEFORE, True, "restarted", dict(AFTER, status="FAIL", failed=2), "a.json")
        self.assertEqual(run["status"], "FAIL")
        self.assertEqual(run["failed"], 2)


if __name__ == "__main__":
    unittest.main()
