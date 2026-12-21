"""Tests of dist/devtest/extsteps.py (scroll, tap-nth, expect-switch, and since lane steptype type, clear, expect-focus, focus-next, focus-prev) and their lint and runner wiring. No device: the dev client is faked."""
import json, os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.abspath(os.path.join(HERE, "..")))
import extsteps  # noqa: E402
import rowmap  # noqa: E402

SCREEN = {"app": "Widgets", "screen": [1280, 800],
          "buttons": [{"label": "Details", "x": 100, "y": 50, "w": 40, "h": 20, "secret": False},
                      {"label": "Details", "x": 100, "y": 300, "w": 40, "h": 20, "secret": False},
                      {"label": "Overview", "x": 10, "y": 100, "w": 100, "h": 20, "secret": False},
                      {"label": "Key", "x": 5, "y": 5, "w": 10, "h": 10, "secret": True}],
          "widgets": [{"name": "Tabular figures", "role": "switch", "value": "off", "x": 1, "y": 1, "w": 2, "h": 2},
                      {"name": "Quiet hours", "role": "switch", "value": "on", "x": 1, "y": 1, "w": 2, "h": 2}]}


class Fake:
    def __init__(self, state=SCREEN):
        self.state, self.calls = state, []

    def __call__(self, args, timeout=60):
        self.calls.append(list(args))
        if args[:2] == ["state", "--json"]:
            return 0, json.dumps(self.state), ""
        if args[0] == "steps":
            n = len(json.load(open(args[1]))["steps"])
            return 0, "".join("%d. PASS wait 1\n" % (i + 1) for i in range(n)) + "PASS: %d steps\n" % n, ""
        return 0, "ok", ""


class WordTests(unittest.TestCase):
    def test_tap_nth_taps_the_second_by_position(self):
        f = Fake()
        self.assertEqual(extsteps.do_step(f, "tap-nth", "Details#2"), (True, ""))
        self.assertEqual(f.calls[-1], ["input", "tap", "120", "310"])
        f = Fake()
        extsteps.do_step(f, "tap-nth", "Details#1")
        self.assertEqual(f.calls[-1], ["input", "tap", "120", "60"])

    def test_tap_nth_missing_and_secret_fail(self):
        ok, note = extsteps.do_step(Fake(), "tap-nth", "Details#3")
        self.assertFalse(ok)
        self.assertIn("2 control(s)", note)
        self.assertFalse(extsteps.do_step(Fake(), "tap-nth", "Key#1")[0])

    def test_scroll_over_a_control_and_default(self):
        f = Fake()
        self.assertTrue(extsteps.do_step(f, "scroll", "down 5 over Overview")[0])
        self.assertEqual(f.calls[-1], ["input", "wheel", "60", "110", "down", "5"])
        f = Fake()
        extsteps.do_step(f, "scroll", "up")
        self.assertEqual(f.calls[-1], ["input", "wheel", "640", "400", "up", "3"])
        self.assertFalse(extsteps.do_step(Fake(), "scroll", "down over Nowhere")[0])

    def test_scroll_at_a_place_and_the_largest_number_of_notches(self):
        f = Fake()
        self.assertTrue(extsteps.do_step(f, "scroll", "down 50 at 150,500")[0])
        self.assertEqual(f.calls[-1], ["input", "wheel", "150", "500", "down", "50"])
        self.assertTrue(extsteps.check_arg("scroll", "down 51"))
        self.assertTrue(extsteps.check_arg("scroll", "down at 150"))

    def test_expect_switch(self):
        self.assertTrue(extsteps.do_step(Fake(), "expect-switch", "Tabular figures=off")[0])
        self.assertTrue(extsteps.do_step(Fake(), "expect-switch", "Quiet hours=on")[0])
        ok, note = extsteps.do_step(Fake(), "expect-switch", "Quiet hours=off")
        self.assertFalse(ok)
        self.assertIn("'on'", note)
        ok, note = extsteps.do_step(Fake(), "expect-switch", "Nothing=on")
        self.assertFalse(ok)
        self.assertIn("Tabular figures", note)

    def test_bad_arguments(self):
        for v, a in (("scroll", "sideways"), ("scroll", "down 99"), ("tap-nth", "Details"), ("tap-nth", "Details#0"), ("expect-switch", "x=maybe"), ("scroll", "")):
            self.assertTrue(extsteps.check_arg(v, a), (v, a))


FIELD = dict(SCREEN, app="Notes", focused="a text field (Title)", focused_secret=False, focus={"role": "field", "name": "Title", "value": "abc"})


class TypeWordTests(unittest.TestCase):
    def test_type_goes_to_input_text_for_a_plain_focused_field(self):
        f = Fake(FIELD)
        self.assertEqual(extsteps.do_step(f, "type", "hello"), (True, ""))
        self.assertEqual(f.calls[-1], ["input", "text", "hello"])

    def test_type_is_refused_on_home_with_a_card_without_focus_and_in_a_secret_field(self):
        cases = [dict(FIELD, app="Home"),
                 dict(FIELD, buttons=[{"label": "Approve", "x": 1, "y": 1, "w": 5, "h": 5, "secret": False}]),
                 dict(FIELD, focus=None),
                 dict(FIELD, focused_secret=True, focus={"role": "password field", "name": "", "value": "[hidden]"}),
                 dict(FIELD, focus={"role": "field", "name": "Vault passphrase", "value": ""}),
                 dict(FIELD, focus={"role": "field", "name": "API key", "value": ""}),
                 dict(FIELD, focus={"role": "field", "name": "Access token", "value": ""}),
                 dict(FIELD, focus={"role": "button", "name": "Save", "value": ""})]
        for st in cases:
            f = Fake(st)
            ok, note = extsteps.do_step(f, "type", "hunter2")
            self.assertFalse(ok, st)
            self.assertNotIn("hunter2", note)
            self.assertFalse([c for c in f.calls if c[:2] == ["input", "text"]], st)

    def test_the_report_never_prints_text_refused_for_a_secret_field(self):
        st = dict(FIELD, focused_secret=True, focus={"role": "password field", "name": "", "value": "[hidden]"})
        with tempfile.TemporaryDirectory() as d:
            code, out, _ = extsteps.run_file(Fake(st), [{"type": "hunter2"}], d)
        self.assertEqual(code, 1)
        self.assertNotIn("hunter2", out)
        self.assertIn("type [hidden]", out)

    def test_clear_backspaces_by_length_and_checks(self):
        class Typing(Fake):
            def __call__(self, args, timeout=60):
                if args[:2] == ["input", "key"] and args[2] == "Backspace":
                    v = self.state["focus"]["value"]
                    self.state = dict(self.state, focus=dict(self.state["focus"], value=v[:-1]))
                return Fake.__call__(self, args, timeout)
        f = Typing(FIELD)
        self.assertEqual(extsteps.do_step(f, "clear", "field"), (True, ""))
        self.assertEqual([c[2] for c in f.calls if c[:2] == ["input", "key"]], ["End", "Backspace", "Backspace", "Backspace"])
        f = Fake(FIELD)  # a device that ignores the keys
        ok, note = extsteps.do_step(f, "clear", "field")
        self.assertFalse(ok)
        self.assertIn("still holds", note)
        self.assertFalse(extsteps.do_step(Fake(dict(FIELD, focus={"role": "field", "name": "Token", "value": "abc"})), "clear", "field")[0])

    def test_focus_walk_and_expect_focus(self):
        f = Fake(FIELD)
        self.assertTrue(extsteps.do_step(f, "focus-next", "")[0])
        self.assertTrue(extsteps.do_step(f, "focus-prev", "2")[0])
        self.assertEqual([c[2] for c in f.calls if c[:2] == ["input", "key"]], ["Tab", "BackTab", "BackTab"])
        self.assertTrue(extsteps.do_step(Fake(FIELD), "expect-focus", "Title")[0])
        ok, note = extsteps.do_step(Fake(FIELD), "expect-focus", "Other")
        self.assertFalse(ok)
        self.assertIn("`Title`", note)
        self.assertFalse(extsteps.do_step(Fake(dict(FIELD, focus=None)), "expect-focus", "Title")[0])

    def test_expect_switch_prefers_the_checked_flag_and_a_contradiction_fails(self):
        sw = dict(FIELD, widgets=[{"name": "A", "role": "switch", "value": "on", "flags": ["checked"], "x": 1, "y": 1, "w": 2, "h": 2},
                                  {"name": "B", "role": "switch", "value": "off", "flags": ["checked"], "x": 1, "y": 1, "w": 2, "h": 2},
                                  {"name": "C", "role": "checkbox", "value": "", "flags": [], "x": 1, "y": 1, "w": 2, "h": 2}])
        self.assertTrue(extsteps.do_step(Fake(sw), "expect-switch", "A=on")[0])
        self.assertTrue(extsteps.do_step(Fake(sw), "expect-switch", "C=off")[0])
        ok, note = extsteps.do_step(Fake(sw), "expect-switch", "B=on")
        self.assertFalse(ok)
        self.assertIn("disagree", note)

    def test_a_client_that_lists_the_words_gets_the_whole_file(self):
        class Native(Fake):
            def __call__(self, args, timeout=60):
                self.calls.append(list(args))
                if args == ["steps", "--words"]:
                    return 0, "\n".join(extsteps.NATIVE_WORDS) + "\n", ""
                return 1, "", "no"
        self.assertTrue(extsteps.client_has_words(Native()))
        self.assertFalse(extsteps.client_has_words(Fake()))  # an older client: `steps --words` is not a file, it fails or answers nothing useful


class RunFileTests(unittest.TestCase):
    def test_pieces_and_report(self):
        steps = [{"wait": 1}, {"scroll": "down 2"}, {"wait": 1}, {"expect-switch": "Quiet hours=on"}]
        with tempfile.TemporaryDirectory() as d:
            code, out, err = extsteps.run_file(Fake(), steps, d)
        self.assertEqual(code, 0)
        self.assertIn("2. PASS scroll down 2", out)
        self.assertTrue(out.rstrip().endswith("PASS: 4 steps"))

    def test_a_failed_extra_step_fails_the_report(self):
        with tempfile.TemporaryDirectory() as d:
            code, out, _ = extsteps.run_file(Fake(), [{"wait": 1}, {"expect-switch": "Quiet hours=off"}], d)
        self.assertEqual(code, 1)
        self.assertIn("FAIL expect-switch", out)
        self.assertNotIn("PASS: ", out)


class LintTests(unittest.TestCase):
    base = [{"expect-text": "a"}, {"expect-text": "b"}]

    def test_words_accepted_and_counted(self):
        steps = [{"tap": "group Build"}, {"scroll": "down 3"}, {"tap-nth": "Details#2"}, {"expect-switch": "X=on"}] + self.base
        self.assertEqual(rowmap.lint_steps({"steps": steps}), [])

    def test_malformed_and_dangerous_refused(self):
        self.assertTrue(rowmap.lint_steps({"steps": [{"scroll": "diagonal"}] + self.base + [{"expect-text": "c"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap-nth": "Delete#1"}] + self.base + [{"expect-text": "c"}]}))

    def test_type_and_clear_need_a_named_non_secret_field_after_leaving_home(self):
        ok = [{"tap": "group Build"}, {"tap": "Notes"}, {"tap": "Title"}, {"expect-focus": "Title"}, {"type": "hello"}, {"clear": "field"}] + self.base
        self.assertEqual(rowmap.lint_steps({"steps": ok}), [])
        # on Home, with no expect-focus, after a tap that moved the focus, and for a secret field
        self.assertTrue(rowmap.lint_steps({"steps": [{"type": "x"}, {"tap": "group Build"}] + self.base + [{"expect-text": "c"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "Notes"}, {"type": "x"}] + self.base + [{"expect-text": "c"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "Notes"}, {"expect-focus": "Title"}, {"tap": "Save"}, {"type": "x"}] + self.base + [{"expect-text": "c"}]}))
        for name in ("Password", "Vault passphrase", "API key", "Access token", "Client secret"):
            bad = {"steps": [{"tap": "Notes"}, {"tap": name}, {"expect-focus": name}, {"type": "x"}] + self.base + [{"expect-text": "c"}]}
            self.assertTrue(any("never typed into" in p for p in rowmap.lint_steps(bad)), name)
        self.assertTrue(any("new line" in p for p in rowmap.lint_steps({"steps": [{"tap": "Notes"}, {"expect-focus": "Title"}, {"type": "a\nb"}] + self.base + [{"expect-text": "c"}]})))

    def test_focus_walk_expect_focus_and_the_second_walk_chords_are_accepted(self):
        steps = [{"tap": "Widgets"}, {"focus-next": ""}, {"focus-prev": "2"}, {"expect-focus": "Overview"}, {"key": "Ctrl+Tab"}, {"key": "ctrl+shift+tab"}, {"key": "F6"}] + self.base
        self.assertEqual(rowmap.lint_steps({"steps": steps}), [])
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "Widgets"}, {"focus-next": "99"}] + self.base + [{"expect-text": "c"}]}))
        self.assertTrue(rowmap.lint_steps({"steps": [{"tap": "Widgets"}, {"key": "Ctrl+W"}] + self.base + [{"expect-text": "c"}]}))

    def test_last_tap_nth_needs_a_check_after(self):
        self.assertTrue(rowmap.lint_steps({"steps": self.base + [{"expect-text": "c"}, {"tap-nth": "Details#2"}]}))


if __name__ == "__main__":
    unittest.main()
