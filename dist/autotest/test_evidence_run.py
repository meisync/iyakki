"""Unit tests for the bulk evidence runner, with no device: the device calls go through `evidencerun.Device`, and these tests replay
recorded `dev state --json` texts (dist/autotest/fixtures) through a `FakeDevice`.

Run from the repository root:
    python3 -m unittest dist/autotest/test_evidence_run.py
"""
import importlib.util
import io
import json
import os
import struct
import sys
import tempfile
import unittest
import contextlib
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import evidencerun as E  # noqa: E402

FIXTURES = os.path.join(HERE, "fixtures")


def load_fixture(name):
    with open(os.path.join(FIXTURES, name + ".json")) as f:
        return json.load(f)


def png(w=40, h=40):
    """A drawn picture (not blank): the frame check must pass on it."""
    raw = b"".join(b"\x00" + b"".join(bytes([(x * 7) % 256, (y * 5) % 256, (x * y) % 256]) for x in range(w)) for y in range(h))

    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


class FakeDevice:
    """Replays recorded states. `scroll` maps a state name to the state the next swipe shows; `clicks` maps (state, label) to the state a click
    shows. A state with no entry stays on screen. Every call is kept in `calls` so a test can see that nothing was typed."""

    def __init__(self, start, scroll=None, clicks=None, extra=None):
        names = ["home", "settings", "widgets_bench_cut", "widgets_bench_scrolled", "power_menu", "approval_card"]
        self.screens = {n: load_fixture(n) for n in names}
        self.screens.update(extra or {})
        self.current = start
        self.scroll = scroll or {}
        self.clicks = clicks or {}
        self.calls = []

    def run(self, args):
        self.calls.append(list(args))
        if args[:2] == ["state", "--json"]:
            return 0, json.dumps(self.screens[self.current])
        if args[:2] == ["input", "swipe"]:
            self.current = self.scroll.get(self.current, self.current)
            return 0, "Sent to the shell on the device's screen."
        if args[:2] == ["input", "click"]:
            self.current = self.clicks.get((self.current, args[2]), self.current)
            return 0, "Clicked."
        if args[:2] in (["input", "key"], ["input", "text"], ["input", "tap"]):
            return 0, "Sent to the shell on the device's screen."
        if args[0] == "screenshot":
            with open(args[args.index("-o") + 1], "wb") as f:
                f.write(png())
            return 0, ""
        if args[0] == "doctor":
            return 0, ""
        return 1, "unknown call %r" % (args,)

    def sent(self, *kinds):
        """The input calls of the given kinds (`text`, `key`, `click`, `tap`, `swipe`)."""
        return [c for c in self.calls if c[:1] == ["input"] and len(c) > 1 and c[1] in kinds]


def focused(state, label, secret=False):
    """A copy of a recorded state with a focused field (the label next to it)."""
    st = json.loads(json.dumps(state))
    st["focused"] = label
    st["focused_secret"] = secret
    return st


class Quiet:
    """A runner with no waiting and a fixed clock."""

    def __init__(self, fake, results):
        self.runner = E.Runner(fake.run, "dev1", results, sleep=lambda s: None, now=lambda: "2026-12-03T00:00:00", settle=1)


class DeviceCalls(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dev = E.Device  # the class under test

    def tearDown(self):
        self.tmp.cleanup()

    def device(self, fake):
        return self.dev(fake.run, "dev1")

    def test_state_is_the_recorded_json(self):
        fake = FakeDevice("home")
        self.assertEqual(self.device(fake).state()["app"], "Home")
        self.assertEqual(fake.calls, [["state", "--json"]])

    def test_state_is_none_when_the_call_fails(self):
        fake = FakeDevice("home")
        fake.run = lambda args: (1, "no answer")
        self.assertIsNone(self.dev(fake.run, "dev1").state())

    def test_text_is_sent_when_app_and_focus_are_there(self):
        fake = FakeDevice("widgets_bench_cut")
        dev = self.device(fake)
        fake.screens["widgets_bench_cut"] = focused(fake.screens["widgets_bench_cut"], "Search")
        self.assertTrue(dev.text("abc", app="Widgets", focus="Search"))
        self.assertEqual(fake.sent("text"), [["input", "text", "abc"]])

    def test_text_is_refused_without_a_focused_field_and_nothing_is_sent(self):
        fake = FakeDevice("widgets_bench_cut")
        with self.assertRaises(E.Refused) as cm:
            self.device(fake).text("abc")
        self.assertIn("focus", str(cm.exception))
        self.assertEqual(fake.sent("text"), [])

    def test_text_is_refused_in_a_secret_field(self):
        fake = FakeDevice("widgets_bench_cut", extra={"secret": focused(load_fixture("widgets_bench_cut"), "Password", secret=True)})
        fake.current = "secret"
        with self.assertRaises(E.Refused):
            self.device(fake).text("abc", app="Widgets")
        self.assertEqual(fake.sent("text"), [])

    def test_text_is_refused_when_the_expected_focus_is_not_the_one_shown(self):
        fake = FakeDevice("widgets_bench_cut")
        fake.screens["widgets_bench_cut"] = focused(fake.screens["widgets_bench_cut"], "Search")
        with self.assertRaises(E.Refused):
            self.device(fake).text("abc", app="Widgets", focus="Name")
        self.assertEqual(fake.sent("text"), [])

    def test_text_and_keys_are_refused_on_the_power_menu_and_an_approval_card(self):
        for start in ("power_menu", "approval_card"):
            fake = FakeDevice(start)
            fake.screens[start] = focused(fake.screens[start], "Search")
            with self.assertRaises(E.Refused, msg=start):
                self.device(fake).text("abc")
            with self.assertRaises(E.Refused, msg=start):
                self.device(fake).key("Enter")
            self.assertEqual(fake.sent("text", "key"), [], start)

    def test_clicks_tap_and_swipe_are_refused_on_the_power_menu_and_an_approval_card(self):
        for start in ("power_menu", "approval_card"):
            fake = FakeDevice(start)
            with self.assertRaises(E.Refused, msg=start):
                self.device(fake).click("Deny" if start == "approval_card" else "Cancel")
            with self.assertRaises(E.Refused, msg=start):
                self.device(fake).tap(10, 10)
            with self.assertRaises(E.Refused, msg=start):
                self.device(fake).swipe(10, 900, 10, 300)
            self.assertEqual(fake.sent("click", "tap", "swipe"), [], start)

    def test_key_on_home_esc_and_q_are_refused(self):
        for k in ("Esc", "q", "Q"):
            fake = FakeDevice("home")
            with self.assertRaises(E.Refused, msg=k):
                self.device(fake).key(k, app="Home")
            self.assertEqual(fake.sent("key"), [], k)

    def test_key_is_sent_in_the_widgets_app(self):
        fake = FakeDevice("widgets_bench_cut")
        self.assertTrue(self.device(fake).key("Down", app="Widgets"))
        self.assertEqual(fake.sent("key"), [["input", "key", "Down"]])

    def test_key_is_refused_for_the_wrong_app(self):
        fake = FakeDevice("widgets_bench_cut")
        with self.assertRaises(E.Refused):
            self.device(fake).key("Down", app="Settings")
        self.assertEqual(fake.sent("key"), [])

    def test_click_of_a_button_on_screen_is_sent_and_a_missing_one_is_only_false(self):
        fake = FakeDevice("home")
        self.assertTrue(self.device(fake).click("Files"))
        self.assertEqual(fake.sent("click"), [["input", "click", "Files"]])
        fake2 = FakeDevice("home")
        self.assertFalse(self.device(fake2).click("Nowhere"))
        self.assertEqual(fake2.sent("click"), [])

    def test_a_secret_button_is_never_clicked(self):
        fake = FakeDevice("home", extra={"sec": {"app": "Sign in", "page": "", "screen": [1, 1], "focused": "", "focused_secret": False,
                                                  "text_hidden": False, "cut": False, "lines": [], "buttons": [{"label": "Pass", "secret": True, "x": 0, "y": 0, "w": 1, "h": 1}]}})
        fake.current = "sec"
        self.assertFalse(self.device(fake).click("Pass"))
        self.assertEqual(fake.sent("click"), [])

    def test_tap_and_swipe_are_sent_in_the_widgets_app(self):
        fake = FakeDevice("widgets_bench_cut")
        dev = self.device(fake)
        self.assertTrue(dev.tap(100, 200, app="Widgets"))
        self.assertTrue(dev.swipe(100, 900, 100, 300, app="Widgets"))
        self.assertEqual(fake.sent("tap"), [["input", "tap", "100", "200"]])
        self.assertEqual(fake.sent("swipe"), [["input", "swipe", "100", "900", "100", "300", "300"]])

    def test_screenshot_writes_the_picture(self):
        fake = FakeDevice("home")
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "shot.png")
            self.assertTrue(self.device(fake).screenshot(path))
            self.assertTrue(E.frame_is_blank(open(path, "rb").read())[0] is False)


class ScrollStep(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.tmp.cleanup()

    def runner(self, fake):
        return Quiet(fake, self.tmp.name).runner

    def test_a_button_below_the_first_screenful_is_found_after_one_swipe(self):
        fake = FakeDevice("widgets_bench_cut", scroll={"widgets_bench_cut": "widgets_bench_scrolled"})
        st = self.runner(fake).find_button("Results")
        self.assertIsNotNone(st)
        self.assertEqual(len(fake.sent("swipe")), 1)

    def test_the_scroll_stops_when_the_state_stops_changing(self):
        fake = FakeDevice("widgets_bench_cut", scroll={"widgets_bench_cut": "widgets_bench_scrolled"})
        self.assertIsNone(self.runner(fake).find_button("Nowhere to be found"))
        # one swipe moved the list, the next one showed the same text, so the search stopped
        self.assertEqual(len(fake.sent("swipe")), 2)

    def test_at_most_eight_swipes_when_the_screen_keeps_changing(self):
        fake = FakeDevice("widgets_bench_cut")
        counter = {"n": 0}

        def moving(args):
            if args[:2] == ["input", "swipe"]:
                counter["n"] += 1
                fake.calls.append(list(args))
                st = load_fixture("widgets_bench_cut")
                st["lines"].append({"x": 900, "y": counter["n"], "text": "row %d" % counter["n"]})
                fake.screens["moving"] = st
                fake.current = "moving"
                return 0, ""
            return fake.run(args)
        r = E.Runner(moving, "dev1", self.tmp.name, sleep=lambda s: None, now=lambda: "t", settle=1)
        self.assertIsNone(r.find_button("Nowhere to be found"))
        self.assertEqual(counter["n"], E.MAX_SWIPES)
        self.assertEqual(E.MAX_SWIPES, 8)

    def test_a_group_below_the_fold_is_opened_after_the_scroll(self):
        fake = FakeDevice("widgets_bench_cut", scroll={"widgets_bench_cut": "widgets_bench_scrolled"},
                          clicks={("widgets_bench_scrolled", "Results"): "widgets_bench_scrolled"})
        r = self.runner(fake)
        res = r.visit_group(11, "Results")
        self.assertEqual(res["status"], "pass", res.get("reason"))
        self.assertEqual(res["check"], "pane:group-results")
        self.assertEqual(len(fake.sent("swipe")), 1)

    def test_a_swipe_is_refused_on_the_power_menu(self):
        fake = FakeDevice("power_menu", scroll={"power_menu": "widgets_bench_scrolled"})
        with self.assertRaises(E.Refused):
            self.runner(fake).find_button("Results")
        self.assertEqual(fake.sent("swipe"), [])


class FormRowsStep(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.tmp.cleanup()

    def test_the_form_rows_pane_expects_words_the_bench_really_draws(self):
        expect = E.expected_for("formrows", "Form rows (switch, check, radio, slider, stepper)")
        self.assertNotIn("Form rows (switch, check, radio, slider, stepper)", expect)
        self.assertEqual(E.check_pane(load_fixture("widgets_bench_cut"), "Widgets", expect), [])

    def test_other_panes_still_expect_their_own_title(self):
        self.assertEqual(E.expected_for("listview", "ListView (one choice)"), ["ListView (one choice)"])

    def test_the_form_rows_pane_passes_on_the_bench_screen(self):
        fake = FakeDevice("widgets_bench_cut")
        r = Quiet(fake, self.tmp.name).runner
        title = "Form rows (switch, check, radio, slider, stepper)"
        res = r.visit("pane:formrows", title, E.expected_for("formrows", title))
        self.assertEqual(res["status"], "pass", res.get("reason"))
        self.assertEqual(fake.sent("text", "key"), [])


class DryRun(unittest.TestCase):
    def load_cli(self):
        spec = importlib.util.spec_from_file_location("evidence_run_cli", os.path.join(HERE, "evidence-run.py"))
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod

    def test_the_plan_names_every_step_and_makes_no_device_call(self):
        steps = E.plan_steps("dev1")
        text = "\n".join(steps)
        self.assertIn("doctor", text)
        self.assertIn("Form rows", text)
        self.assertIn("Results", text)
        self.assertIn("8 swipes", text)

    def test_dry_run_prints_the_plan_and_never_starts_a_device_call(self):
        cli = self.load_cli()
        real = E.dev_runner
        E.dev_runner = lambda *a, **k: (_ for _ in ()).throw(AssertionError("device called"))
        try:
            with tempfile.TemporaryDirectory() as d:
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    code = cli.main(["--dry-run", "--device", "dev1", d])
                self.assertEqual(code, 0)
                self.assertIn("Form rows", out.getvalue())
                self.assertEqual(os.listdir(d), [])
        finally:
            E.dev_runner = real

    def test_a_refusal_ends_the_run_with_a_non_zero_exit_and_a_clear_message(self):
        cli = self.load_cli()
        # the bench is open, and the first click (folding a group) brings up the Power menu: the next input must be refused
        fake = FakeDevice("widgets_bench_cut", clicks={("widgets_bench_cut", "Lists and trees"): "power_menu"})
        real = E.dev_runner
        E.dev_runner = lambda client, device, extra_home=None: fake.run
        try:
            with tempfile.TemporaryDirectory() as d:
                err = io.StringIO()
                with contextlib.redirect_stderr(err):
                    code = cli.main(["--client", "/bin/true", "--device", "dev1", "--no-doctor", d])
                self.assertNotEqual(code, 0)
                self.assertIn("refused", err.getvalue().lower())
                self.assertIn("Power menu", err.getvalue())
                self.assertEqual(len(fake.sent("click")), 1, "only the first click went out")
        finally:
            E.dev_runner = real


if __name__ == "__main__":
    unittest.main()
