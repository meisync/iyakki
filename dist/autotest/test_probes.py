"""Unit tests for the behaviour probes (dist/autotest/probes.py, run by evidencerun.Runner.run_probe). No device: a ProbeFake replays the
HAND-WRITTEN states of dist/autotest/fixtures/probes.json (see its _header: nothing there is a recording).

Run from the repository root:
    python3 -m unittest dist/autotest/test_probes.py
"""
import io
import json
import os
import re
import sys
import tempfile
import unittest
import contextlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import evidencerun as E  # noqa: E402
import probes as P  # noqa: E402
import evidencerows as R  # noqa: E402
from test_evidence_run import png  # noqa: E402

FIXTURE = os.path.join(HERE, "fixtures", "probes.json")


def load_fixtures():
    with open(FIXTURE) as f:
        return json.load(f)


def expand_state(c):
    """A compact fixture state (lines as texts, buttons as labels) as a `dev state --json` document (the geometry is made up)."""
    st = {"app": "Widgets", "page": "", "screen": [1920, 1080], "cut": False, "focused": "", "focused_secret": False, "text_hidden": False}
    st["lines"] = [{"text": t, "x": 330, "y": 40 + 30 * i} for i, t in enumerate(c.get("lines", []))]
    st["buttons"] = [{"label": b, "secret": False, "x": 60, "y": 100 + 40 * i, "w": 240, "h": 36} for i, b in enumerate(c.get("buttons", []))]
    for k in ("focused_secret", "app"):
        if k in c:
            st[k] = c[k]
    return st


class ProbeFake:
    """Replays the hand-written states of one pane. `start` may be a whole state (a dict) for a test that needs another screen; `moves` overrides
    the fixture's moves. Every call is kept in `calls`."""

    def __init__(self, pane, start=None, moves=None, states=None):
        fx = load_fixtures()[pane]
        self.states = {n: expand_state(c) for n, c in fx["states"].items()}
        self.states.update({n: expand_state(c) for n, c in (states or {}).items()})
        self.moves = {(a, k): b for a, k, b in (moves if moves is not None else fx["moves"])}
        self.current = start if start is not None else fx["start"]
        self.calls = []

    def action_key(self, args):
        if args[:2] == ["input", "key"]:
            return "key:" + args[2]
        if args[:2] == ["input", "click"]:
            return "click:" + args[2]
        if args[:2] == ["input", "swipe"]:
            return "swipe"
        return None

    def run(self, args):
        self.calls.append(list(args))
        if args[:2] == ["state", "--json"]:
            return 0, json.dumps(self.states[self.current])
        if args[0] == "screenshot":
            with open(args[args.index("-o") + 1], "wb") as f:
                f.write(png())
            return 0, ""
        if args[0] == "doctor":
            return 0, ""
        if args[:1] == ["input"]:
            act = self.action_key(args)
            self.current = self.moves.get((self.current, act), self.current)
            return 0, "Sent to the shell on the device's screen."
        return 1, "unknown call %r" % (args,)

    def sent(self, *kinds):
        return [c for c in self.calls if c[:1] == ["input"] and len(c) > 1 and c[1] in kinds]


class Quiet:
    """A Runner with no waiting and a fixed clock."""

    def __init__(self, fake, results, probes=True):
        self.runner = E.Runner(fake.run, "dev1", results, sleep=lambda s: None, now=lambda: "t", settle=1, probes=probes)


class Table(unittest.TestCase):
    """The probe table: only the allowed keys, only panes of the widget app, every check points at a step, nothing types."""

    def test_every_probe_is_a_widget_pane_with_a_fixture(self):
        panes = {cid for cid, _g, _t in E.WIDGET_COMPONENTS}
        fx = load_fixtures()
        self.assertTrue(P.PROBES)
        for pane in P.PROBES:
            self.assertIn(pane, panes)
            self.assertIn(pane, fx, "no hand-written fixture for %s" % pane)

    def test_the_panes_the_task_names_are_there_and_the_skipped_ones_are_not(self):
        for pane in ("listview", "listview_multi", "treeview", "tabs", "formrows", "dialog", "picker", "scrollarea", "toasts", "statusline", "modalform"):
            self.assertIn(pane, P.PROBES)
        for pane in ("tooltip", "multiline"):
            self.assertNotIn(pane, P.PROBES, "%s cannot be probed (hover, or typing)" % pane)

    def test_the_table_passes_its_own_validation(self):
        for pane, spec in P.PROBES.items():
            self.assertEqual(P.validate(spec), [], pane)

    def test_only_the_allowed_keys_and_no_text_or_q(self):
        for pane, spec in P.PROBES.items():
            for kind, value in spec["steps"]:
                self.assertIn(kind, ("click", "key", "swipe"), pane)
                if kind == "key":
                    self.assertIn(value, P.ALLOWED_KEYS, pane)
                    self.assertNotIn(value.lower(), ("q", "text"), pane)
        self.assertEqual(set(P.ALLOWED_KEYS), {"Down", "Up", "Left", "Right", "Space", "Enter", "Esc", "Tab"})

    def test_validation_refuses_q_text_and_a_check_on_a_missing_step(self):
        self.assertTrue(P.validate({"steps": [("key", "q")], "checks": []}))
        self.assertTrue(P.validate({"steps": [("text", "hello")], "checks": []}))
        self.assertTrue(P.validate({"steps": [("key", "Down")], "checks": [{"step": 3, "kind": "appears", "regex": "x"}]}))
        self.assertTrue(P.validate({"steps": [("key", "Down")], "checks": [{"step": 0, "kind": "sometimes", "regex": "x"}]}))
        self.assertTrue(P.validate({"steps": [("key", "Down")], "checks": [{"step": 0, "kind": "appears", "regex": "("}]}))

    def test_every_probe_has_at_least_one_check(self):
        for pane, spec in P.PROBES.items():
            self.assertTrue(spec["checks"], pane)

    def test_the_swipe_is_inside_the_content_pane(self):
        x1, y1, x2, y2 = P.swipe_coords({"screen": [1920, 1080]})
        self.assertGreaterEqual(min(x1, x2), E.CONTENT_X)
        self.assertGreater(y1, y2)

    def test_the_fixtures_say_plainly_they_are_real_states_from_the_device(self):
        self.assertIn("REAL STATES", load_fixtures()["_header"])
        self.assertIn("NOT HAND-WRITTEN", load_fixtures()["_header"])
        self.assertIn("Mac mini", load_fixtures()["_header"])


class Fixtures(unittest.TestCase):
    def test_every_move_goes_between_states_that_exist(self):
        for pane, fx in load_fixtures().items():
            if pane.startswith("_"):
                continue
            for a, _k, b in fx["moves"]:
                self.assertIn(a, fx["states"], pane)
                self.assertIn(b, fx["states"], pane)
            self.assertIn(fx["start"], fx["states"], pane)


class Probes(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.tmp.cleanup()

    def probe(self, pane, fake=None):
        fake = fake or ProbeFake(pane)
        title = next(t for c, _g, t in E.WIDGET_COMPONENTS if c == pane)
        r = Quiet(fake, self.tmp.name).runner
        return r.run_probe(pane, title, E.expected_for(pane, title)), fake

    def test_every_probe_that_passed_on_the_device_passes_on_its_real_states(self):
        # The fixtures are copies of what the Mac mini showed (status_on_device says what that run gave). A probe that did not pass there
        # (a could-not-run, or a fail) is not asserted here: its real result is in the evidence folder, not in this test.
        ran = [p for p in P.PROBES if load_fixtures()[p].get("status_on_device") == "pass"]
        self.assertTrue(ran)
        for pane in ran:
            res, fake = self.probe(pane)
            self.assertEqual(res["status"], "pass", "%s: %s" % (pane, res.get("reason")))
            self.assertEqual(res["check"], "probe:" + pane)
            self.assertTrue(res["observed"])

    def test_the_result_file_is_probe_pane_json_in_the_pane_format(self):
        res, _ = self.probe("listview")
        self.assertEqual(E.result_filename(res["check"]), "probe_listview.json")
        path = E.write_result(self.tmp.name, res)
        with open(path) as f:
            saved = json.load(f)
        for k in ("check", "device", "time", "status", "reason", "what", "observed"):
            self.assertIn(k, saved)
        self.assertEqual(saved["status"], "pass")
        self.assertEqual(sorted(os.listdir(self.tmp.name)), ["probe_listview.json"])

    def test_a_pass_keeps_the_text_before_and_after_each_step(self):
        res, _ = self.probe("treeview")
        steps = res["steps"]
        self.assertEqual(len(steps), 2)
        # the real states: the node is open, a click on Documents closes it (Work goes), a second click opens it again
        self.assertIn("Work", steps[0]["before"])
        self.assertNotIn("Work", steps[0]["after"])
        self.assertNotIn("Work", steps[1]["before"])
        self.assertIn("Work", steps[1]["after"])

    def test_a_change_that_does_not_appear_is_a_fail_with_the_texts(self):
        # a click on Documents that changes nothing: the child rows do not go, so the gone check fails with both texts
        fake = ProbeFake("treeview", moves=[])
        res, _ = self.probe("treeview", fake)
        self.assertEqual(res["status"], "fail")
        self.assertIn("Work", res["reason"])
        self.assertEqual(res["steps"][0]["before"], res["steps"][0]["after"])
        self.assertIn("Documents", res["steps"][0]["after"])

    def test_the_pane_not_open_is_could_not_run_and_nothing_is_sent(self):
        fake = ProbeFake("dialog", start="a", states={"home": {"app": "Home", "lines": ["Home"], "buttons": ["Back"]}})
        fake.current = "home"
        res, _ = self.probe("dialog", fake)
        self.assertEqual(res["status"], "could-not-run")
        self.assertIn("not open", res["reason"])
        self.assertEqual(fake.sent("key", "click", "swipe"), [])

    def test_a_missing_button_is_could_not_run_with_the_reason(self):
        fx = load_fixtures()["dialog"]
        no_button = {"lines": ["Dialog (notice, confirm, danger)", "Nothing opened yet."], "buttons": ["Back"]}
        fake = ProbeFake("dialog", start="a", states={"a": no_button})
        res, _ = self.probe("dialog", fake)
        self.assertEqual(res["status"], "could-not-run")
        self.assertIn("Open notice", res["reason"])
        self.assertEqual(fake.sent("click"), [])
        self.assertTrue(fx)

    def test_a_secret_field_with_the_focus_is_could_not_run_and_no_key_is_sent(self):
        secret = {"lines": ["Modal form (text, secret, path, number, choice)", "Edit profile", "Passphrase"], "buttons": ["Cancel"], "focused_secret": True}
        fake = ProbeFake("modalform", start="b", states={"b": secret})
        res, _ = self.probe("modalform", fake)
        self.assertEqual(res["status"], "could-not-run")
        self.assertIn("secret", res["reason"])
        self.assertEqual(fake.sent("key"), [])

    def test_the_power_menu_stops_the_run_and_nothing_is_sent(self):
        fake = ProbeFake("listview", start="a", states={"a": {"app": "Power menu", "lines": ["Power menu"], "buttons": ["Restart", "Cancel"]}})
        with self.assertRaises(E.Refused):
            self.probe("listview", fake)
        self.assertEqual(fake.sent("key", "click", "swipe"), [])

    def test_esc_on_home_is_never_sent(self):
        fake = ProbeFake("modalform", states={"a": {"app": "Home", "lines": ["Home"], "buttons": ["Back"]}}, start="a")
        res, _ = self.probe("modalform", fake)
        self.assertNotEqual(res["status"], "pass")
        self.assertEqual(fake.sent("key"), [])

    def test_a_probe_key_outside_the_allowed_list_is_refused_before_it_is_sent(self):
        fake = ProbeFake("listview")
        r = Quiet(fake, self.tmp.name).runner
        with self.assertRaises(ValueError):
            r.send_step(("key", "q"), {"app": "Widgets"})
        self.assertEqual(fake.sent("key"), [])


class ProbeInTheRun(unittest.TestCase):
    """The runner calls the probe after the pane's open check, only with --probes."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.tmp.cleanup()

    def bench_then_dialog(self):
        bench = {"lines": ["Lists and trees", "Dialogs"], "buttons": ["Back", "Dialog (notice, confirm, danger)"]}
        fx = load_fixtures()["dialog"]
        fake = ProbeFake("dialog", start="bench", states={"bench": bench}, moves=[["bench", "click:Dialog (notice, confirm, danger)", fx["start"]]] + fx["moves"])
        return fake

    def test_off_by_default_no_probe_is_run_and_no_probe_file_is_written(self):
        fake = self.bench_then_dialog()
        r = E.Runner(fake.run, "dev1", self.tmp.name, sleep=lambda s: None, now=lambda: "t", settle=1)
        res = r.visit("pane:dialog", "Dialog (notice, confirm, danger)", E.expected_for("dialog", "Dialog (notice, confirm, danger)"))
        self.assertEqual(res["status"], "pass", res.get("reason"))
        self.assertEqual(len(fake.sent("click")), 1, "only the pane's own button was clicked")
        self.assertEqual(fake.sent("key"), [])
        self.assertFalse(any(n.startswith("probe_") for n in os.listdir(self.tmp.name)))

    def test_with_probes_the_probe_runs_after_the_open_check_and_writes_its_file(self):
        fake = self.bench_then_dialog()
        r = E.Runner(fake.run, "dev1", self.tmp.name, sleep=lambda s: None, now=lambda: "t", settle=1, probes=True)
        res = r.visit("pane:dialog", "Dialog (notice, confirm, danger)", E.expected_for("dialog", "Dialog (notice, confirm, danger)"))
        self.assertEqual(res["status"], "pass", res.get("reason"))
        self.assertIn("probe_dialog.json", os.listdir(self.tmp.name))
        with open(os.path.join(self.tmp.name, "probe_dialog.json")) as f:
            self.assertEqual(json.load(f)["status"], "pass")
        self.assertEqual([c[2] for c in fake.sent("key")], ["Esc"])

    def test_a_pane_that_did_not_open_gets_a_could_not_run_probe(self):
        fake = ProbeFake("dialog", start="bench", states={"bench": {"lines": ["Lists and trees"], "buttons": ["Back"]}})
        r = E.Runner(fake.run, "dev1", self.tmp.name, sleep=lambda s: None, now=lambda: "t", settle=1, probes=True)
        res = r.visit("pane:dialog", "Dialog (notice, confirm, danger)", E.expected_for("dialog", "Dialog (notice, confirm, danger)"))
        self.assertEqual(res["status"], "could-not-run")
        with open(os.path.join(self.tmp.name, "probe_dialog.json")) as f:
            probe = json.load(f)
        self.assertEqual(probe["status"], "could-not-run")
        self.assertIn("did not open", probe["reason"])


class DryRunProbes(unittest.TestCase):
    def load_cli(self):
        import importlib.util
        spec = importlib.util.spec_from_file_location("evidence_run_cli", os.path.join(HERE, "evidence-run.py"))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod

    def test_the_plan_lists_the_probe_steps_only_with_probes(self):
        self.assertFalse(any("probe" in s for s in E.plan_steps("dev1")))
        lines = E.plan_steps("dev1", probes=True)
        text = "\n".join(lines)
        self.assertIn("probe listview", text)
        self.assertIn("click 'Invoice 1'", text)
        self.assertIn("probe treeview", text)
        self.assertIn("key Esc", text)

    def test_dry_run_with_probes_prints_them_and_makes_no_device_call(self):
        cli = self.load_cli()
        real = E.dev_runner
        E.dev_runner = lambda *a, **k: (_ for _ in ()).throw(AssertionError("device called"))
        try:
            with tempfile.TemporaryDirectory() as d:
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    code = cli.main(["--dry-run", "--probes", "--device", "dev1", d])
                self.assertEqual(code, 0)
                self.assertIn("probe dialog", out.getvalue())
                self.assertEqual(os.listdir(d), [])
        finally:
            E.dev_runner = real


class RowMapping(unittest.TestCase):
    ROWS = """# x
| F-SDK-1 | UI SDK widget `ListView` with one choice and the `TreeView` | P5 | partial | P2 | 100/50 | none | `a::b::c` | n |
"""

    def test_a_widget_row_can_be_backed_by_its_probe(self):
        row = R.parse_rows(self.ROWS)[0]
        self.assertEqual(R.probe_cites(row), ["probe:listview", "probe:listview_multi", "probe:treeview"])
        # the existing pane mapping is unchanged
        self.assertEqual(R.cites(row), ["pane:listview", "pane:listview_multi", "pane:treeview"])

    def test_a_probe_pass_is_listed_as_a_pass_of_the_row(self):
        row = R.parse_rows(self.ROWS)[0]
        with tempfile.TemporaryDirectory() as d:
            res = E.make_result("probe:treeview", "dev1", "pass", "", "w", "2026-12-03T10:00:00", observed=["step 0: Work appears"])
            E.write_result(d, res)
            line = "\n".join(R.report([row], R.load_results(d)))
        self.assertIn("pass: probe:treeview", line)
        self.assertNotIn("pass: probe:treeview,", line)


if __name__ == "__main__":
    unittest.main()
