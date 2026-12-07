"""The split-proof summary never hides a failure: a missing result, a group that did not boot and a FAIL all make the run fail; a SKIP does not, and is listed."""
import json, os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import split_proof_summary as S  # noqa: E402


def run(groups, results):
    d = tempfile.mkdtemp()
    json.dump({"date": "2026-11-29", "image": "/x", "groups": groups}, open(os.path.join(d, "groups.json"), "w"))
    for name, rs in results.items():
        os.makedirs(os.path.join(d, name))
        json.dump({"results": rs}, open(os.path.join(d, name, "results.json"), "w"))
    return d


def r(n, st, ev="e"):
    return {"name": n, "status": st, "seconds": 1, "evidence": ev, "rows": ["F-X-1"]}


class T(unittest.TestCase):
    def test_all_pass_is_ok_and_a_skip_is_listed_not_failed(self):
        d = run([{"name": "g", "checks": ["a", "b"], "exit": 0}], {"g": [r("a", "PASS"), r("b", "SKIP", "skipped: not built")]})
        self.assertEqual(S.main(["x", d]), 0)
        md = open(os.path.join(d, "summary.md")).read()
        self.assertIn("not built", md)
        self.assertIn("NO FAILURE", md)

    def test_a_fail_fails_the_run(self):
        d = run([{"name": "g", "checks": ["a"], "exit": 1}], {"g": [r("a", "FAIL", "boom")]})
        self.assertEqual(S.main(["x", d]), 1)

    def test_a_check_nobody_reported_is_missing_and_fails(self):
        d = run([{"name": "g", "checks": ["a", "b"], "exit": 0}], {"g": [r("a", "PASS")]})
        self.assertEqual(S.main(["x", d]), 1)
        self.assertEqual([x["status"] for x in json.load(open(os.path.join(d, "results.json")))["results"]], ["PASS", "MISSING"])

    def test_a_group_that_did_not_boot_fails_every_check_of_it(self):
        d = run([{"name": "g", "checks": ["a", "b"], "exit": 2}], {})
        self.assertEqual(S.main(["x", d]), 1)
        m = json.load(open(os.path.join(d, "results.json")))
        self.assertEqual(m["counts"]["MISSING"], 2)
        self.assertTrue(m["problems"])

    def test_a_group_the_runner_skipped_is_all_skips_with_its_reason(self):
        d = run([{"name": "g", "checks": ["a"], "skipped": "no builds folder"}], {})
        self.assertEqual(S.main(["x", d]), 0)
        self.assertIn("no builds folder", open(os.path.join(d, "summary.md")).read())


if __name__ == "__main__":
    unittest.main()
