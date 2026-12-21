"""Tests of dist/features/raise-from-run.py (the run result -> FEATURES.md rows). No device, no build.
Run: python3 -m unittest discover dist/features/tests"""
import contextlib, importlib.util, io, json, os, subprocess, sys, tempfile, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))


def load():
    spec = importlib.util.spec_from_file_location("raise_from_run", os.path.join(ROOT, "dist/features/raise-from-run.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


rfr = load()

HEAD = ("| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n")


def row(i, impl_test="100/50", manual="needed", tests="`a::b::c`", notes="Ran fakes.", status="partial"):
    return "| %s | Feature %s | P5 | %s | P2 | %s | %s | %s | %s |\n" % (i, i, status, impl_test, manual, tests, notes)


SCN = "dist/devtest/steps/one.json"
SCN2 = "dist/devtest/steps/two.json"


class Env:
    def __init__(self, rows, entries, run, git_time=None):
        self.dir = tempfile.mkdtemp()
        os.makedirs(os.path.join(self.dir, "dist/devtest/steps"))
        for s in (SCN, SCN2):
            open(os.path.join(self.dir, s), "w").write('{"steps": []}')
        self.features = os.path.join(self.dir, "FEATURES.md")
        open(self.features, "w").write("# Features\n\n" + HEAD + "".join(rows))
        self.map = os.path.join(self.dir, "row-map.json")
        json.dump({"schema": 1, "entries": entries}, open(self.map, "w"))
        self.result = os.path.join(self.dir, "result.json")
        json.dump(run, open(self.result, "w"))
        if git_time:
            env = dict(os.environ, GIT_AUTHOR_DATE=git_time, GIT_COMMITTER_DATE=git_time, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@e", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@e")
            for c in (["init", "-q"], ["add", "."], ["commit", "-q", "-m", "x"]):
                subprocess.run(["git"] + c, cwd=self.dir, env=env, check=True, capture_output=True)

    def text(self):
        return open(self.features).read()

    def run(self, *extra):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = rfr.main([self.result, "--features", self.features, "--map", self.map, "--root", self.dir, "--no-migrate"] + list(extra))
        return code, out.getvalue() + err.getvalue()


def run_json(status="PASS", target="real", scenario=SCN, finished="2026-12-16T12:00:00+00:00", caps=("desktop",), rows=None, machine="mini2018", image="0.1.0-beta.2"):
    r = {"scenario": scenario, "status": status}
    if rows is not None:
        r["rows"] = rows
    return {"schema": 1, "machine": machine, "target": target, "image": image, "date": finished[:10], "finished": finished, "capabilities": list(caps), "runs": [r]}


def entry(rows, needs=("desktop",)):
    return {"rows": rows, "needs": list(needs)}


class RaiseTests(unittest.TestCase):
    def test_pass_on_a_real_device_raises_and_notes_and_cites(self):
        e = Env([row("F-SDK-1"), row("F-SDK-2", "100/30")], {SCN: entry({"F-SDK-1": 70})}, run_json())
        code, out = e.run()
        self.assertEqual(code, 0, out)
        t = e.text()
        line = [l for l in t.splitlines() if l.startswith("| F-SDK-1 ")][0]
        cells = [c.strip() for c in line.strip("|").split("|")]
        self.assertEqual(len(cells), 9)
        self.assertEqual(cells[5], "100/70")
        self.assertIn("`a::b::c`", cells[7])
        self.assertIn("script:" + SCN, cells[7])
        self.assertTrue(cells[8].startswith("Ran fakes."))
        self.assertIn("Ran 2026-12-16 on mini2018 (0.1.0-beta.2): scenario " + SCN, cells[8])
        self.assertEqual(cells[6], "needed")
        self.assertIn("| F-SDK-2 | Feature F-SDK-2 | P5 | partial | P2 | 100/30 |", t)

    def test_fail_never_raises(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(status="FAIL"))
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 0)
        self.assertEqual(e.text(), before)
        self.assertIn("FAIL", out)

    def test_fake_target_is_refused(self):
        for t in ("fake", "memory", "in-memory", "unknown", ""):
            e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(target=t))
            before = e.text()
            code, out = e.run()
            self.assertEqual(code, 2, t)
            self.assertEqual(e.text(), before)
            self.assertIn("target", out)

    def test_qemu_counts_as_real_for_a_row_that_needs_no_hardware(self):
        e = Env([row("F-SDK-1", "100/70")], {SCN: entry({"F-SDK-1": 100})}, run_json(target="qemu"))
        code, out = e.run()
        self.assertEqual(code, 0, out)
        self.assertIn("| 100/100 |", e.text())
        self.assertIn("scenario " + SCN, e.text())

    def test_qemu_never_raises_a_row_that_needs_a_hardware_part(self):
        e = Env([row("F-SDK-1", "100/70")], {SCN: entry({"F-SDK-1": 100}, needs=("camera",))}, run_json(target="qemu"))
        code, out = e.run()
        self.assertEqual(code, 0, out)
        self.assertIn("| 100/70 |", e.text())
        self.assertNotIn("scenario " + SCN, e.text())

    def test_more_than_30_points_refuses_everything(self):
        e = Env([row("F-SDK-1", "100/50"), row("F-SDK-2", "100/50")], {SCN: entry({"F-SDK-1": 70, "F-SDK-2": 100})}, run_json())
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertEqual(e.text(), before)
        self.assertIn("F-SDK-2", out)
        self.assertIn("30", out)

    def test_exactly_30_points_is_allowed(self):
        e = Env([row("F-SDK-1", "100/70")], {SCN: entry({"F-SDK-1": 100})}, run_json())
        code, out = e.run()
        self.assertEqual(code, 0, out)
        self.assertIn("| 100/100 |", e.text())

    def test_done_by_this_would_be_refused(self):
        e = Env([row("F-SDK-1", "100/70", manual="none")], {SCN: entry({"F-SDK-1": 100})}, run_json())
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertEqual(e.text(), before)
        self.assertIn("done", out)

    def test_mapping_names_a_row_that_is_not_in_features(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70, "F-SDK-99": 70})}, run_json())
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertEqual(e.text(), before)
        self.assertIn("F-SDK-99", out)

    def test_run_older_than_the_row_edit_is_refused(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(finished="2026-12-10T12:00:00+00:00"), git_time="2026-12-12T10:00:00+00:00")
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertEqual(e.text(), before)
        self.assertIn("older", out)

    def test_run_newer_than_the_row_edit_is_fine(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(finished="2026-12-16T12:00:00+00:00"), git_time="2026-12-12T10:00:00+00:00")
        code, out = e.run()
        self.assertEqual(code, 0, out)
        self.assertIn("| 100/70 |", e.text())

    def test_scenario_not_in_the_map_is_skipped_loudly(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(scenario=SCN2))
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 0)
        self.assertEqual(e.text(), before)
        self.assertIn("not in the map", out)

    def test_missing_capability_skips(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70}, needs=("desktop", "k3s"))}, run_json())
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 0)
        self.assertEqual(e.text(), before)
        self.assertIn("k3s", out)

    def test_run_that_claims_a_row_the_map_does_not_have_is_refused(self):
        e = Env([row("F-SDK-1"), row("F-SDK-3")], {SCN: entry({"F-SDK-1": 70})}, run_json(rows=["F-SDK-1", "F-SDK-3"]))
        before = e.text()
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertEqual(e.text(), before)

    def test_missing_scenario_file_is_refused(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json())
        os.remove(os.path.join(e.dir, SCN))
        code, out = e.run()
        self.assertEqual(code, 2)
        self.assertIn("does not exist", out)

    def test_dry_run_prints_a_diff_and_writes_nothing(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json())
        before = e.text()
        code, out = e.run("--dry-run")
        self.assertEqual(code, 0)
        self.assertEqual(e.text(), before)
        self.assertIn("-| F-SDK-1 ", out)
        self.assertIn("+| F-SDK-1 ", out)

    def test_second_run_changes_nothing(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json())
        e.run()
        once = e.text()
        e.run()
        self.assertEqual(e.text(), once)

    def test_the_scenario_is_not_cited_twice(self):
        e = Env([row("F-SDK-1", tests="`a::b::c`<br>script:" + SCN)], {SCN: entry({"F-SDK-1": 70})}, run_json())
        e.run()
        self.assertEqual(e.text().count("script:" + SCN), 1)

    def test_machine_and_image_cannot_break_the_cell(self):
        e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json(machine="a|b\nc", image="x|y"))
        code, out = e.run()
        self.assertEqual(code, 0, out)
        line = [l for l in e.text().splitlines() if l.startswith("| F-SDK-1 ")][0]
        self.assertEqual(len(line.strip("|").split("|")), 9)

    def test_other_rows_stay_byte_identical(self):
        other = row("F-SDK-2", "100/30", notes="Odd   spacing  kept.")
        e = Env([row("F-SDK-1"), other], {SCN: entry({"F-SDK-1": 70})}, run_json())
        e.run()
        self.assertIn(other, e.text())

    def test_migrate_script_is_called_unless_told_not_to(self):
        calls = []
        orig = rfr.run_migrate
        rfr.run_migrate = lambda path: calls.append(path) or 0
        try:
            e = Env([row("F-SDK-1")], {SCN: entry({"F-SDK-1": 70})}, run_json())
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rfr.main([e.result, "--features", e.features, "--map", e.map, "--root", e.dir])
        finally:
            rfr.run_migrate = orig
        self.assertEqual(calls, [e.features])


if __name__ == "__main__":
    unittest.main()
