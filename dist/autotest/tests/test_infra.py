"""F-QA-19/20: the `net:` and `seed:` headers of a scenario are validated, the fakes of a group are the union, and `prepare` clears the logs before the seed."""
import os
import sys
import tempfile
import unittest
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import infra  # noqa: E402
import netfakes  # noqa: E402
import run  # noqa: E402
import builtin_scenarios  # noqa: E402,F401


class Dev:
    def __init__(self):
        self.calls = []

    def run(self, *a, input=None):
        self.calls.append(a)
        return 0, "ok"

    def sh(self, s):
        self.calls.append(("sh", s))
        return 0, "ok"


def entry(**meta):
    return {"file": "/x/F-T-1.scn", "meta": meta, "rows": ["F-T-1"], "targets": ["qemu"], "steps": []}


class Headers(unittest.TestCase):
    def test_the_scenario_headers_are_known_to_the_scn_reader(self):
        self.assertIn("net", builtin_scenarios.HEADER_KEYS)
        self.assertIn("seed", builtin_scenarios.HEADER_KEYS)

    def test_a_seed_implies_the_fake_it_needs(self):
        self.assertEqual(infra.scenario_nets(entry(net="git", seed="flow provider")), ["git", "web", "model"])

    def test_a_group_needs_the_union_once(self):
        self.assertEqual(infra.group_net([entry(net="model web"), entry(net="web git"), entry()]), ["model", "web", "git"])

    def test_an_unknown_fake_or_seed_item_is_a_format_problem_of_the_runner(self):
        self.assertEqual(infra.header_problems(entry(net="model")), [])
        self.assertIn("nonsense", infra.header_problems(entry(net="nonsense"))[0])
        self.assertIn("store-catalogue", infra.header_problems(entry(seed="store-catalogue"))[0])
        self.assertTrue(any("F-T-1.scn" in b for b in run.problems([dict(entry(net="nonsense"), meta={"net": "nonsense", "clause": ["c"]})])))


class Prepare(unittest.TestCase):
    def test_logs_are_cleared_and_the_seed_applied_with_the_guest_urls(self):
        with netfakes.NetProfile(["web", "model"], base_port=38600) as p, tempfile.TemporaryDirectory() as td:
            urllib.request.urlopen(p["web"].url("/healthz")).read()
            self.assertEqual(len(p["web"].requests()), 1)
            dev = Dev()
            done = infra.prepare(entry(seed="provider flow"), p, dev, td)
            self.assertEqual(p["web"].requests(), [])
            self.assertEqual(len(done), 2)
            prov = [c for c in dev.calls if c[:3] == ("config", "provider", "add")][0]
            self.assertIn("http://10.0.2.2:%d/v1" % p["model"].port, prov)

    def test_no_seed_means_nothing_is_called(self):
        dev = Dev()
        self.assertEqual(infra.prepare(entry(), None, dev, "/nonexistent"), [])
        self.assertEqual(dev.calls, [])


if __name__ == "__main__":
    unittest.main()
