"""Tests of dist/devtest/run-rows.py and dist/devtest/rowmap.py. No device: the dev client is faked. Run: python3 -m unittest discover dist/devtest/tests"""
import contextlib, importlib.util, io, json, os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
DEVTEST = os.path.abspath(os.path.join(HERE, ".."))
ROOT = os.path.abspath(os.path.join(DEVTEST, "..", ".."))
sys.path.insert(0, DEVTEST)
import rowmap  # noqa: E402


def load(name, rel):
    spec = importlib.util.spec_from_file_location(name, os.path.join(ROOT, rel))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


rr = load("run_rows", "dist/devtest/run-rows.py")

GOOD = {"steps": [{"tap": "group Ask & Create"}, {"wait": 500}, {"tap": "CHAT"}, {"expect-text": "Chats"}, {"expect-control": "Send"}, {"expect-control": "Filter chats"}]}


def state(app="Home", buttons=(), lines=()):
    return {"app": app, "buttons": [{"label": b, "x": 0, "y": 0, "w": 10, "h": 10} for b in buttons], "lines": [{"text": t, "x": 0, "y": 0} for t in lines], "screen": [1920, 1080]}


class LintTests(unittest.TestCase):
    def test_good_file_passes(self):
        self.assertEqual(rowmap.lint_steps(GOOD), [])

    def test_type_is_refused_unless_a_field_was_named_after_leaving_home(self):
        # lane steptype: `type` is a step word now, with a guard the lint can see: the field is named by the tap or an expect-focus before it
        bad = {"steps": GOOD["steps"] + [{"type": "hello"}]}
        self.assertTrue(any("type" in p for p in rowmap.lint_steps(bad)))
        home = {"steps": [{"type": "hello"}] + GOOD["steps"]}
        self.assertTrue(any("Home" in p for p in rowmap.lint_steps(home)))

    def test_q_and_return_are_refused(self):
        for k in ("q", "Return", "Delete"):
            self.assertTrue(rowmap.lint_steps({"steps": GOOD["steps"] + [{"key": k}, {"expect-text": "x"}]}), k)

    def test_escape_only_after_leaving_home(self):
        on_home = {"steps": [{"tap": "group Build"}, {"key": "Esc"}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]}
        self.assertTrue(any("signs the person out" in p for p in rowmap.lint_steps(on_home)))
        self.assertEqual(rowmap.lint_steps({"steps": GOOD["steps"] + [{"key": "Escape"}, {"expect-text": "x"}]}), [])
        back_home = {"steps": GOOD["steps"] + [{"tap": "home"}, {"key": "Esc"}, {"expect-text": "x"}]}
        self.assertTrue(rowmap.lint_steps(back_home))

    def test_s_is_a_home_key_before_the_first_tap(self):
        ok = {"steps": [{"key": "s"}, {"wait": 2000}, {"tap": "Time"}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]}
        self.assertEqual(rowmap.lint_steps(ok), [])
        late = {"steps": GOOD["steps"] + [{"key": "s"}, {"expect-text": "x"}]}
        self.assertTrue(rowmap.lint_steps(late))

    def test_dangerous_tap_is_refused(self):
        for label in ("Power", "Shut down", "Delete chat", "Sign out", "Install", "Restart"):
            self.assertTrue(rowmap.lint_steps({"steps": GOOD["steps"] + [{"tap": label}, {"expect-text": "x"}]}), label)

    def test_power_is_allowed_only_as_the_settings_page_opened_by_s(self):
        # KI-26602: Settings (opened with `s` from Home) has a page named Power; the runner refuses the Power button of any other place
        ok = {"steps": [{"key": "s"}, {"wait": 2000}, {"tap": "Power"}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]}
        self.assertEqual(rowmap.lint_steps(ok), [])
        for bad in ("Shut down", "Restart", "Power off", "Sign out"):
            steps = [{"key": "s"}, {"tap": bad}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]
            self.assertTrue(rowmap.lint_steps({"steps": steps}), bad)
        left = {"steps": [{"key": "s"}, {"tap": "home"}, {"tap": "Power"}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]}
        self.assertTrue(rowmap.lint_steps(left))
        other = {"steps": [{"tap": "group Build"}, {"tap": "Power"}, {"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}]}
        self.assertTrue(rowmap.lint_steps(other))

    def test_lock_is_a_word_so_the_clock_tab_may_be_tapped(self):
        for label in ("Lock", "Lock screen", "lock"):
            self.assertTrue(rowmap.lint_steps({"steps": GOOD["steps"] + [{"tap": label}, {"expect-text": "x"}]}), label)
        for label in ("Clock & alarms", "Block list"):
            self.assertEqual(rowmap.lint_steps({"steps": GOOD["steps"] + [{"tap": label}, {"expect-text": "x"}]}), [], label)

    def test_taps_alone_are_not_a_test(self):
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "A"}, {"tap": "B"}, {"expect-text": "x"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"expect-text": "a"}, {"expect-text": "b"}, {"expect-text": "c"}, {"tap": "A"}]}))

    def test_unknown_verb_and_two_keys(self):
        self.assertTrue(rowmap.lint_steps({"steps": [{"click": "A"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "A", "wait": 3}]}))

    def test_wait_must_be_milliseconds(self):
        self.assertTrue(rowmap.lint_steps({"steps": GOOD["steps"] + [{"wait": "2"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": GOOD["steps"] + [{"wait": 600000}]}))


class MapFileTests(unittest.TestCase):
    """The real map in the repo: every row exists, every scenario file exists and passes the lint."""

    def test_the_repo_map_is_sound(self):
        data = rowmap.load_map()
        problems = rowmap.check_map(data, open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8").read(), ROOT)
        self.assertEqual(problems, [])
        self.assertGreaterEqual(len(data["entries"]), 15)

    def test_every_step_file_in_the_folder_is_in_the_map_or_is_older(self):
        data = rowmap.load_map()
        mapped = {os.path.basename(k) for k in data["entries"]}
        folder = os.path.join(DEVTEST, "steps")
        new = [f for f in os.listdir(folder) if f.endswith(".json") and f.startswith("m-") and f not in mapped]
        self.assertEqual(new, [], "a m-*.json scenario that no map entry names")

    def test_the_q2_map_is_sound_and_names_every_q2_step_file(self):
        path = os.path.join(DEVTEST, "row-map-q2.json")
        data = rowmap.load_map(path)
        problems = rowmap.check_map(data, open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8").read(), ROOT)
        self.assertEqual(problems, [])
        mapped = {os.path.basename(k) for k in data["entries"]}
        folder = os.path.join(DEVTEST, "steps")
        loose = [f for f in os.listdir(folder) if f.startswith("q2-") and f.endswith(".json") and f not in mapped]
        self.assertEqual(loose, [], "a q2-*.json scenario that no entry of row-map-q2.json names")
        # a scenario that is only the first half of a cycle must never raise a row alone
        for k, e in data["entries"].items():
            if os.path.basename(k).startswith("q2-before-"):
                self.assertIn("cycle-only", e["needs"], k)

    def test_check_map_finds_a_missing_row_and_file(self):
        feats = "| F-SDK-1 | f | P5 | partial | P2 | 100/50 | none | `a::b::c` | n |\n"
        data = {"schema": 1, "entries": {"dist/devtest/steps/nope.json": {"rows": {"F-SDK-1": 70, "F-SDK-2": 70}, "needs": []}}}
        text = "\n".join(rowmap.check_map(data, feats, ROOT))
        self.assertIn("F-SDK-2 is not in FEATURES.md", text)
        self.assertIn("does not exist", text)

    def test_shape_refuses_a_bad_allowed_value(self):
        data = {"schema": 1, "entries": {"x.json": {"rows": {"F-SDK-1": 50}, "needs": []}}}
        self.assertTrue(rowmap.shape_problems(data))


class StateGuardTests(unittest.TestCase):
    def refusal(self, st, steps=GOOD["steps"]):
        return rr.state_refusal(st, steps)

    def test_a_quiet_desktop_is_fine(self):
        self.assertIsNone(self.refusal(state("Home", ["CHAT", "group Ask & Create"])))

    def test_power_menu_open_is_refused(self):
        self.assertIn("power", self.refusal(state("Home", ["Shut down", "Restart", "Cancel"])).lower())
        self.assertIn("power", self.refusal(state("Home", [], ["Power menu"])).lower())

    def test_approval_card_is_refused(self):
        self.assertIn("approval", self.refusal(state("Chat", ["Approve", "Deny"])).lower())

    def test_signed_out_is_refused(self):
        self.assertIn("sign", self.refusal(state("Sign in", [])).lower())

    def test_secret_focus_is_refused(self):
        st = state("Chat", ["Send"])
        st["focused_secret"] = True
        self.assertIsNotNone(self.refusal(st))

    def test_home_with_a_sign_out_key_in_the_file_is_refused(self):
        steps = [{"key": "Esc"}, {"tap": "CHAT"}, {"expect-text": "a"}]
        self.assertIn("sign", self.refusal(state("Home", ["CHAT"]), steps).lower())
        self.assertIsNone(self.refusal(state("Chat", ["Send"]), steps))

    def test_a_sign_out_key_after_the_first_app_tap_is_fine_from_home(self):
        # Esc after a tap into an app closes a dialog there; it is not sent on Home (the screen is the app by then)
        steps = [{"tap": "group Build"}, {"tap": "SAMPLE"}, {"key": "Escape"}, {"expect-text": "a"}]
        self.assertIsNone(self.refusal(state("Home", ["CHAT"]), steps))

    def test_s_key_file_off_home_is_refused(self):
        steps = [{"key": "s"}, {"expect-text": "a"}]
        self.assertIsNotNone(self.refusal(state("Chat", ["Send"]), steps))
        self.assertIsNone(self.refusal(state("Home", ["CHAT"]), steps))

    def test_unreadable_state_is_refused(self):
        self.assertIsNotNone(rr.state_refusal(None, GOOD["steps"]))


REPORT_PASS = "steps: x\n1. PASS tap CHAT\n2. PASS expect-text Chats\nPASS: 2 steps\n"
REPORT_FAIL = "steps: x\n1. PASS tap CHAT\n2. FAIL expect-text Chats\n   why: no text\nFAIL: 1 of 2 steps\n"


class ReportTests(unittest.TestCase):
    def test_pass(self):
        self.assertEqual(rr.parse_report(REPORT_PASS, 0), ("PASS", 2, 0))

    def test_fail_even_when_exit_zero(self):
        self.assertEqual(rr.parse_report(REPORT_FAIL, 0)[0], "FAIL")

    def test_nonzero_exit_is_a_fail_and_an_empty_report_too(self):
        self.assertEqual(rr.parse_report(REPORT_PASS, 1)[0], "FAIL")
        self.assertEqual(rr.parse_report("", 0)[0], "FAIL")


class RunTests(unittest.TestCase):
    def setUp(self):
        self.out = tempfile.mkdtemp()
        self.calls = []

    def fake(self, st, report=REPORT_PASS, code=0):
        def call(args, timeout=120):
            self.calls.append(args)
            if "state" in args:
                return 0, json.dumps(st), ""
            return code, report, ""
        return call

    def main(self, call, *extra, entries=("m-chat-list-and-tools",)):
        argv = ["lenovo", *entries, "--target", "real", "--image", "0.1.0-beta.2", "--out", self.out, "--home", "/h", "--client", "/bin/true"] + list(extra)
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = rr.main(argv, call=call)
        return code, out.getvalue() + err.getvalue()

    def test_writes_the_result_json_for_raise_from_run(self):
        code, out = self.main(self.fake(state("Home", ["CHAT"])))
        self.assertEqual(code, 0, out)
        res = json.load(open(os.path.join(self.out, "run-result.json")))
        self.assertEqual(res["schema"], 1)
        self.assertEqual(res["machine"], "lenovo")
        self.assertEqual(res["target"], "real")
        self.assertEqual(res["image"], "0.1.0-beta.2")
        run = res["runs"][0]
        self.assertEqual(run["status"], "PASS")
        self.assertTrue(run["scenario"].endswith("m-chat-list-and-tools.json"))
        self.assertTrue(run["rows"])
        self.assertIn("desktop", res["capabilities"])

    def test_the_client_command_has_the_form_of_the_dev_client(self):
        seen = []

        class R:
            returncode, stdout, stderr = 0, "", ""
        orig = rr.subprocess.run
        rr.subprocess.run = lambda cmd, **kw: seen.append(cmd) or R()
        try:
            rr.make_call("/c/iyakki", "/h", "lenovo")(["steps", "F.json", "-o", "O"])
            rr.make_call("/c/iyakki", None, "lenovo")(["state", "--json"])
        finally:
            rr.subprocess.run = orig
        self.assertEqual(seen[0], ["/c/iyakki", "dev", "--home", "/h", "--device", "lenovo", "steps", "F.json", "-o", "O"])
        self.assertEqual(seen[1], ["/c/iyakki", "dev", "--device", "lenovo", "state", "--json"])

    def test_steps_are_run_with_the_scenario_file_and_an_output_folder(self):
        self.main(self.fake(state("Home", ["CHAT"])))
        c = [c for c in self.calls if c[0] == "steps"][0]
        self.assertTrue(c[1].endswith("m-chat-list-and-tools.json"))
        self.assertEqual(c[2], "-o")

    def test_state_is_checked_before_the_steps(self):
        self.main(self.fake(state("Home", ["CHAT"])))
        self.assertIn("state", self.calls[0])

    def test_a_fail_is_written_as_fail_and_exits_one(self):
        code, out = self.main(self.fake(state("Home", ["CHAT"]), REPORT_FAIL, 1))
        self.assertEqual(code, 1)
        self.assertEqual(json.load(open(os.path.join(self.out, "run-result.json")))["runs"][0]["status"], "FAIL")

    def test_open_power_menu_means_no_steps_are_run(self):
        code, out = self.main(self.fake(state("Home", ["Shut down", "Restart"])))
        self.assertEqual(code, 2)
        self.assertFalse([c for c in self.calls if "steps" in c])
        self.assertIn("power", out.lower())
        res = json.load(open(os.path.join(self.out, "run-result.json")))
        self.assertEqual(res["runs"][0]["status"], "REFUSED")

    def test_unknown_map_entry_is_refused(self):
        code, out = self.main(self.fake(state()), entries=("m-nope",))
        self.assertEqual(code, 2)
        self.assertIn("m-nope", out)

    def test_target_is_required_and_fake_is_not_a_choice(self):
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            rr.main(["lenovo", "m-chat-list-and-tools", "--image", "x", "--target", "fake"], call=self.fake(state()))

    def test_dry_run_contacts_nothing(self):
        code, out = self.main(self.fake(state()), "--dry-run")
        self.assertEqual(code, 0)
        self.assertEqual(self.calls, [])
        self.assertIn("m-chat-list-and-tools", out)

    def test_entry_can_be_named_by_path_or_short_name(self):
        data = rowmap.load_map()
        key = [k for k in data["entries"] if k.endswith("m-chat-list-and-tools.json")][0]
        self.assertEqual(rr.resolve_entry(data, "m-chat-list-and-tools"), key)
        self.assertEqual(rr.resolve_entry(data, key), key)
        self.assertEqual(rr.resolve_entry(data, "m-chat-list-and-tools.json"), key)
        self.assertIsNone(rr.resolve_entry(data, "zzz"))


if __name__ == "__main__":
    unittest.main()
