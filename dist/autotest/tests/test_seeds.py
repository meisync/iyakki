"""F-QA-20: the seed header parses, plans the right operations from nothing but `dev` calls, refuses what it cannot seed, and stops at the first failed step."""
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import seeds as S  # noqa: E402

URLS = {"model": "http://10.0.2.2:30000", "web": "http://10.0.2.2:30001"}


class FakeDev:
    def __init__(self, fail_at=None):
        self.calls, self.fail_at = [], fail_at

    def _rc(self):
        return (1, "boom") if self.fail_at is not None and len(self.calls) - 1 == self.fail_at else (0, "ok")

    def run(self, *args, input=None):
        self.calls.append(("run",) + args + ((input,) if input else ()))
        return self._rc()

    def sh(self, script):
        self.calls.append(("sh", script))
        return self._rc()


class Parse(unittest.TestCase):
    def test_items_with_and_without_arguments(self):
        self.assertEqual(S.parse_header("dashboard flow:my-flow config:time.seconds=true"), [("dashboard", ""), ("flow", "my-flow"), ("config", "time.seconds=true")])

    def test_an_unknown_item_is_an_error_not_ignored(self):
        with self.assertRaises(S.SeedError):
            S.parse_header("dashboard store-catalogue")

    def test_the_fakes_a_seed_needs(self):
        self.assertEqual(S.needed_fakes(S.parse_header("flow provider chat-model dashboard")), ["web", "model"])


class Plan(unittest.TestCase):
    def test_dashboard_is_a_valid_looking_document_in_the_dashboards_folder(self):
        (op,) = S.plan([("dashboard", "")], URLS)
        self.assertEqual(op[:2], ("push", "Dashboards/seed-board.json"))
        d = json.loads(op[2])
        self.assertEqual((d["id"], d["version"], len(d["panels"])), ("seed-board", 1, 2))
        self.assertTrue(all(p["visual"] == "text" and set(p["grid"]) == {"x", "y", "w", "h"} for p in d["panels"]))

    def test_flow_calls_the_web_fake_and_needs_it(self):
        (op,) = S.plan([("flow", "f1")], URLS)
        self.assertEqual(op[1], "Flows/f1/flow.json")
        f = json.loads(op[2])
        self.assertEqual(f["nodes"][1]["config"]["url"], "http://10.0.2.2:30001/healthz")
        self.assertEqual(f["triggers"][0]["kind"], "manual")
        self.assertEqual([n["kind"] for n in f["nodes"]], ["start", "http", "end"], "the editor refuses a flow without a start node")
        self.assertEqual([(e["from"], e["to"]) for e in f["edges"]], [("s", "n1"), ("n1", "e")])
        with self.assertRaises(S.SeedError):
            S.plan([("flow", "")], {})

    def test_repository_and_workspace_are_repo_operations_in_the_right_folders(self):
        (a,) = S.plan([("git-repo", "r")], URLS)
        (b,) = S.plan([("ide-workspace", "w")], URLS)
        self.assertEqual((a[0], a[1]), ("repo", "Documents/r"))
        self.assertEqual((b[0], b[1]), ("repo", "Workspaces/w"))
        self.assertIn("F-DEMO-02", dict(b[2])["FEATURES.md"])

    def test_a_built_repository_has_two_commits_a_clean_tree_no_hooks_and_the_files(self):
        import shutil
        import subprocess
        if not shutil.which("git"):
            self.skipTest("no git")
        with tempfile.TemporaryDirectory() as td:
            S.build_repo(os.path.join(td, "r"), [("a.txt", "1\n"), ("b.txt", "2\n")])
            log = subprocess.run(["git", "-C", os.path.join(td, "r"), "log", "--format=%an %s"], capture_output=True, text=True).stdout.strip().split("\n")
            self.assertEqual(log, ["Seed seed commit 2", "Seed seed commit 1"])
            self.assertEqual(subprocess.run(["git", "-C", os.path.join(td, "r"), "status", "--short"], capture_output=True, text=True).stdout, "")
            self.assertFalse(os.path.exists(os.path.join(td, "r", ".git", "hooks")))

    def test_the_board_text_has_nine_columns_in_every_row(self):
        rows = [l for l in S.features_md().split("\n") if l.startswith("| F-")]
        self.assertEqual(len(rows), 3)
        self.assertTrue(all(len(l.strip().strip("|").split("|")) == 9 for l in rows))

    def test_provider_and_chat_model_and_config(self):
        ops = S.plan(S.parse_header("provider chat-model:fakeai/fake-large config:time.seconds=true"), URLS)
        self.assertEqual(ops[0], ("provider", "fakeai", "http://10.0.2.2:30000/v1"))
        self.assertEqual(ops[1], ("config", "model.chat", "fakeai/fake-large"))
        self.assertEqual(ops[2], ("config", "time.seconds", "true"))
        with self.assertRaises(S.SeedError):
            S.plan([("config", "no-equals")], URLS)
        with self.assertRaises(S.SeedError):
            S.plan([("provider", "")], {})


class Apply(unittest.TestCase):
    def test_pushes_make_the_folder_first_and_providers_get_the_key_on_stdin(self):
        with tempfile.TemporaryDirectory() as td:
            dev = FakeDev()
            done = S.apply(S.plan(S.parse_header("dashboard provider"), URLS), dev, td)
            self.assertEqual(len(done), 2)
            self.assertEqual(dev.calls[0][:3], ("run", "files", "mkdir"))
            self.assertEqual(dev.calls[1][:4], ("run", "files", "push", "--force"))
            self.assertEqual(dev.calls[2][:4], ("run", "config", "provider", "add"))
            self.assertEqual(dev.calls[2][-1], "seed-key")

    def test_a_repo_seed_pushes_the_whole_folder_with_its_dot_git(self):
        import shutil
        if not shutil.which("git"):
            self.skipTest("no git")
        with tempfile.TemporaryDirectory() as td:
            dev = FakeDev()
            S.apply(S.plan([("ide-workspace", "w")], URLS), dev, td)
            push = [c for c in dev.calls if c[:3] == ("run", "files", "push")][0]
            self.assertEqual(push[-1], "Workspaces/w")
            self.assertTrue(os.path.isdir(os.path.join(push[-2], ".git")))

    def test_the_first_failed_step_stops_the_seed_and_names_the_step(self):
        with tempfile.TemporaryDirectory() as td:
            dev = FakeDev(fail_at=1)   # the push of the dashboard
            with self.assertRaises(S.SeedError) as cm:
                S.apply(S.plan(S.parse_header("dashboard config:time.seconds=true"), URLS), dev, td)
            self.assertIn("seed step 1", str(cm.exception))
            self.assertFalse(any(c[:3] == ("run", "config", "set") for c in dev.calls), "nothing runs after the failure")


if __name__ == "__main__":
    unittest.main()
