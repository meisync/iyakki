"""F-DEV-26..33: the runner's test-tooling verbs, guards, exact-text checks and row evidence, with a fake device (no device, no client).

    python3 -m unittest discover dist/devtest/tests
"""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import devui  # noqa: E402
import builtin_scenarios  # noqa: E402


def state(app="Settings", page="Search", widgets=None, buttons=(), lines=(), focus=None, dump=None, screen=(1280, 720), focused=""):
    d = {"app": app, "page": page, "focused": focused, "focused_secret": False, "cut": False, "screen": list(screen),
         "lines": [{"text": t, "x": x, "y": y} for x, y, t in lines],
         "buttons": [{"label": l, "x": x, "y": y, "w": w, "h": h} for l, x, y, w, h in buttons]}
    if widgets is not None:
        d["widgets"] = [{"role": r, "name": n, "value": v, "text": n, "x": x, "y": y, "w": w, "h": h, "flags": []} for r, n, v, x, y, w, h in widgets]
        d["focus"] = focus
        d["dump"] = dump if dump is not None else [t for _, _, t in lines]
    return devui.State(d)


SWITCH_PAGE = dict(widgets=[("switch", "Suggestions", "off", 100, 100, 600, 48), ("button", "About", "", 100, 200, 600, 48)],
                   buttons=[("Suggestions", 100, 100, 600, 48), ("About", 100, 200, 600, 48)])


class FakeDevice(devui.Device):
    """A Device whose client is a recorder: every `iyakki dev ...` call is kept, the state is what the test says."""

    def __init__(self, st):
        super().__init__("fake", run_dir=tempfile.mkdtemp(prefix="iyakki-devtools-test-"), client="/nonexistent", pause=0)
        self.st, self.calls, self.fail_on = st, [], None
        self.size_word = "Normal"

    def run(self, args, retries=None, timeout=None):
        self.calls.append(list(args))
        if self.fail_on and args[:len(self.fail_on)] == self.fail_on:
            raise devui.DevError("refused")
        if args[:2] == ["config", "get"] and args[2] == "display.size":
            return self.size_word
        if args[0] == "screenshot":
            with open(args[args.index("-o") + 1], "wb") as f:
                f.write(b"\x89PNG\r\n\x1a\n" + b"0" * 200)
        return ""

    def state(self):
        return self.st

    def inputs(self):
        return [c for c in self.calls if c[0] in ("input", "surface")]


class StateTests(unittest.TestCase):
    def test_state_reads_widgets_focus_and_dump_and_an_older_image_has_none(self):
        st = state(widgets=[("switch", "Wi-Fi", "on", 0, 0, 10, 10), ("field", "Host name", "office", 0, 20, 10, 10)],
                   focus={"role": "field", "name": "Host name", "value": "office"}, dump=["Remote files", "Wi-Fi"])
        self.assertTrue(st.has_widgets)
        self.assertEqual((st.widgets[0].role, st.widgets[0].name, st.widgets[0].value), ("switch", "Wi-Fi", "on"))
        self.assertEqual(st.focus, {"role": "field", "name": "Host name", "value": "office"})
        self.assertEqual(st.dump, ["Remote files", "Wi-Fi"])
        self.assertEqual(st.widget_at(5, 25).name, "Host name")
        self.assertIsNone(st.widget_at(500, 500))
        self.assertEqual(st.widget("wi-fi").role, "switch")
        old = state(lines=[(1, 2, "Status"), (1, 30, "On")])
        self.assertFalse(old.has_widgets)
        self.assertEqual(old.widgets, [])
        self.assertIsNone(old.focus)
        self.assertEqual(old.dump, ["Status", "On"], "the dump of an older image is its lines")


class GuardTests(unittest.TestCase):
    def test_a_press_that_travels_is_refused_on_a_switch_and_free_beside_it(self):
        st = state(**SWITCH_PAGE)
        self.assertIn("Suggestions", devui.drag_refusal(300, 120, st))
        self.assertIsNone(devui.drag_refusal(300, 220, st), "a plain button row is free")
        self.assertIsNone(devui.drag_refusal(900, 600, st), "empty space is free")
        self.assertIsNone(devui.drag_refusal(300, 120, st, finger=True), "a finger drag makes no press")
        self.assertIsNone(devui.drag_refusal(300, 120, st, force=True))

    def test_without_roles_a_press_that_travels_may_not_start_on_any_button(self):
        old = state(buttons=[("Suggestions", 100, 100, 600, 48)])
        self.assertIn("does not say which buttons are switches", devui.drag_refusal(300, 120, old))
        self.assertIsNone(devui.drag_refusal(900, 600, old))
        self.assertIsNone(devui.drag_refusal(300, 120, old, finger=True))

    def test_no_drag_blind_or_on_a_sign_in_screen(self):
        self.assertIsNotNone(devui.drag_refusal(1, 1, None))
        self.assertIsNotNone(devui.drag_refusal(1, 1, state(app="Sign in"), finger=True))

    def test_chords_follow_the_key_rules(self):
        st = state()
        for ok in ("ctrl+shift+l", "alt+2", "ctrl+2", "ctrl+tab", "ctrl+alt+left", "fn+volumeup", "Ctrl+Shift+L", "ctrl++"):
            self.assertIsNone(devui.chord_refusal(ok, st), ok)
        for bad in ("l", "enter", "fn+power", "fn+sleep", "ctrl+win+q", "ctrl+alt+delete", "hello+world"):
            self.assertIsNotNone(devui.chord_refusal(bad, st), bad)
        self.assertIsNotNone(devui.chord_refusal("ctrl+2", state(app="Home")), "on Home a chord is a shortcut like any key")
        self.assertIsNotNone(devui.chord_refusal("ctrl+2", None))


class DeviceVerbTests(unittest.TestCase):
    def test_each_gesture_becomes_one_client_call(self):
        d = FakeDevice(state(**SWITCH_PAGE))
        d.wheel(300, 400, "down", 5)
        d.pinch(640, 360, 100, 150, 300)
        d.drag(300, 220, 300, 20, hold=600, ms=500)
        d.drag(300, 120, 300, 20, finger=True)
        d.hold(300, 220, 800)
        d.pointer("press", 300, 220)
        d.pointer("move", 310, 230)
        d.pointer("release", 320, 240)
        d.chord("ctrl+shift+l")
        d.set_size(640, 480, seconds=120)
        d.reset_size()
        self.assertEqual(d.inputs(), [
            ["input", "wheel", "300", "400", "down", "5"],
            ["input", "pinch", "640", "360", "100", "150", "300"],
            ["input", "drag", "300", "220", "300", "20", "--hold", "600", "--ms", "500"],
            ["input", "drag", "300", "120", "300", "20", "--hold", "0", "--ms", "400", "--finger"],
            ["input", "hold", "300", "220", "800"],
            ["input", "press", "300", "220"],
            ["input", "move", "310", "230"],
            ["input", "release", "320", "240"],
            ["input", "chord", "ctrl+shift+l"],
            ["surface", "640x480", "--seconds", "120"],
            ["surface", "reset"],
        ])

    def test_a_drag_hold_or_press_on_a_switch_sends_nothing(self):
        d = FakeDevice(state(**SWITCH_PAGE))
        for send in (lambda: d.drag(300, 120, 300, 20), lambda: d.hold(300, 120), lambda: d.pointer("press", 300, 120)):
            with self.assertRaises(devui.Refused):
                send()
        self.assertEqual(d.inputs(), [])
        d.drag(300, 120, 300, 20, force=True)
        self.assertEqual(d.inputs()[-1][-1], "--force")

    def test_bad_arguments_are_refused_before_anything_is_sent(self):
        d = FakeDevice(state())
        for send in (lambda: d.wheel(1, 1, "sideways"), lambda: d.wheel(1, 1, "down", 99), lambda: d.pointer("click", 1, 1),
                     lambda: d.set_size(100, 100), lambda: d.set_size(640, 480, seconds=5)):
            with self.assertRaises(devui.CheckFailed):
                send()
        self.assertEqual(d.inputs(), [])

    def test_a_big_screen_is_asked_for_a_smaller_picture_and_an_older_image_gets_the_whole_one(self):
        self.assertEqual(devui.shot_scale(None, 1920), 1)
        self.assertEqual(devui.shot_scale(None, 3840), 2)
        self.assertEqual(devui.shot_scale("4", 1920), 4)
        self.assertEqual(devui.shot_scale("1", 3840), 1)
        self.assertEqual(devui.shot_scale("99", 3840), 2)
        self.assertEqual(devui.shot_scale("x", 1280), 1)
        big = state(screen=(3840, 2160))
        d = FakeDevice(big)
        os.environ.pop("IYAKKI_DEVTEST_SHOT_SCALE", None)
        os.environ.pop("IYAKKI_DEVTEST_NO_PICTURE", None)
        d.screenshot("one", big)
        self.assertEqual(d.calls[-1][:3], ["screenshot", "--scale", "2"])
        # an older image refuses the flag: the whole picture, and the flag is not tried again
        d2 = FakeDevice(big)
        d2.fail_on = ["screenshot", "--scale"]
        d2.screenshot("one", big)
        d2.screenshot("two", big)
        shots = [c for c in d2.calls if c[0] == "screenshot"]
        self.assertEqual([c[1] for c in shots], ["--scale", "-o", "-o"])
        small = state(screen=(1280, 720))
        d3 = FakeDevice(small)
        d3.screenshot("one", small)
        self.assertEqual(d3.calls[-1][1], "-o")


def run_steps(steps, st, head=""):
    """Run a text scenario made of `steps` against a fake device; returns (device, Test)."""
    folder = tempfile.mkdtemp(prefix="iyakki-devtools-scn-")
    path = os.path.join(folder, "t.scn")
    with open(path, "w") as f:
        f.write("name: devtools-test-scn\n" + head + "\n".join(steps) + "\n")
    builtin_scenarios._register_text(path)
    sc = devui.SCENARIOS.pop("devtools-test-scn")
    d = FakeDevice(st)
    t = devui.Test(d, "devtools-test-scn", folder)
    try:
        sc["fn"](t)
    finally:
        t.restore_errors = t.run_restores()
    return d, t, sc


class DevVerbsLaneTests(unittest.TestCase):
    """Lane devverbs: right click, a drag with its own steps, the text size at once, media key names."""

    def test_each_new_verb_becomes_one_client_call(self):
        d = FakeDevice(state(**SWITCH_PAGE))
        d.rightclick(300, 220)
        d.drag(300, 220, 700, 260, ms=600, steps=12)
        d.set_text_size("Large")
        d.key("MediaPlayPause")
        self.assertEqual(d.inputs(), [
            ["input", "rightclick", "300", "220"],
            ["input", "drag", "300", "220", "700", "260", "--hold", "0", "--ms", "600", "--steps", "12"],
            ["input", "textsize", "Large"],
            ["input", "key", "MediaPlayPause"],
        ])

    def test_a_right_click_is_free_on_a_switch_but_a_stepped_drag_is_not(self):
        d = FakeDevice(state(**SWITCH_PAGE))
        d.rightclick(300, 120)
        self.assertEqual(d.inputs(), [["input", "rightclick", "300", "120"]])
        with self.assertRaises(devui.Refused):
            d.drag(300, 120, 300, 20, steps=6)

    def test_the_steps_rightclick_media_and_set_scale_drive_the_device_and_the_size_is_put_back(self):
        d, t, _ = run_steps(["rightclick 300 220", "drag 300 220 700 260 ms=600 steps=12", "media next", "set-scale 1.5"], state(**SWITCH_PAGE))
        self.assertEqual(d.inputs(), [
            ["input", "rightclick", "300", "220"],
            ["input", "drag", "300", "220", "700", "260", "--hold", "0", "--ms", "600", "--steps", "12"],
            ["input", "key", "MediaNext"],
            ["input", "textsize", "1.5"],
            ["input", "textsize", "Normal"],
        ])
        self.assertEqual(t.restore_errors, [])
        with self.assertRaises(devui.CheckFailed):
            run_steps(["set-scale 3"], state())
        with self.assertRaises(devui.CheckFailed):
            run_steps(["media eject"], state())


class ScnVerbTests(unittest.TestCase):
    def test_the_new_steps_drive_the_device(self):
        d, t, _ = run_steps(["wheel down 300 400 5", "wheel up", "pinch 640 360 100 150", "drag 300 220 300 20 hold=600 ms=500",
                             "drag 300 120 300 20 finger", "hold 300 220 800", "chord ctrl+shift+l", "press 300 220", "move 310 230", "release 320 240"],
                            state(**SWITCH_PAGE))
        self.assertEqual(d.inputs(), [
            ["input", "wheel", "300", "400", "down", "5"],
            ["input", "wheel", "640", "360", "up", "3"],
            ["input", "pinch", "640", "360", "100", "150", "400"],
            ["input", "drag", "300", "220", "300", "20", "--hold", "600", "--ms", "500"],
            ["input", "drag", "300", "120", "300", "20", "--hold", "0", "--ms", "400", "--finger"],
            ["input", "hold", "300", "220", "800"],
            ["input", "chord", "ctrl+shift+l"],
            ["input", "press", "300", "220"],
            ["input", "move", "310", "230"],
            ["input", "release", "320", "240"],
        ])

    def test_a_drag_step_that_starts_on_a_switch_stops_the_scenario(self):
        with self.assertRaises(devui.Refused):
            run_steps(["drag 300 120 300 20"], state(**SWITCH_PAGE))
        with self.assertRaises(devui.Refused):
            run_steps(["drag-from Suggestions 0 -100"], state(**SWITCH_PAGE))
        d, _, _ = run_steps(["drag-from About 0 -100 finger"], state(**SWITCH_PAGE))
        self.assertEqual(d.inputs(), [["input", "drag", "400", "224", "400", "124", "--hold", "0", "--ms", "400", "--finger"]])

    def test_set_size_is_put_back_at_the_end_even_when_a_step_fails(self):
        d, t, _ = run_steps(["set-size 640x480", "set-size 360x740 seconds=60"], state())
        self.assertEqual(d.inputs(), [["surface", "640x480", "--seconds", "600"], ["surface", "360x740", "--seconds", "60"], ["surface", "reset"]])
        self.assertEqual(t.restore_errors, [])
        folder = tempfile.mkdtemp(prefix="iyakki-devtools-scn-")
        path = os.path.join(folder, "t.scn")
        with open(path, "w") as f:
            f.write("name: devtools-test-scn\nset-size 800x480\nno-such-step\n")
        builtin_scenarios._register_text(path)
        sc = devui.SCENARIOS.pop("devtools-test-scn")
        d = FakeDevice(state(app="Home"))
        res = devui.run_scenario(d, sc, folder)
        self.assertEqual(res["status"], "error")
        self.assertEqual([c for c in d.calls if c[0] == "surface"], [["surface", "800x480", "--seconds", "600"], ["surface", "reset"]])
        with self.assertRaises(devui.CheckFailed):
            run_steps(["set-size big"], state())

    def test_expect_text_exact_wants_the_whole_text(self):
        st = state(widgets=[("button", "Add a connection", "", 0, 0, 1, 1)], lines=[(1, 1, "Remote files")], dump=["Remote files", "Add a connection"])
        _, t, _ = run_steps(["expect-text-exact Remote files", "expect-text-exact Remote", "expect-text-exact Add a connection"], st)
        self.assertEqual([c["ok"] for c in t.checks], [True, False, True])
        self.assertIn("nearest", t.checks[1]["detail"])

    def test_expect_focus_value_reads_the_focused_control(self):
        st = state(widgets=[("field", "Host name", "office", 0, 0, 1, 1)], focus={"role": "field", "name": "Host name", "value": "office"})
        _, t, _ = run_steps(["expect-focus-value office", "expect-focus-value offic", "expect-focus-value role=field name=\"Host name\" office", "expect-focus-value role=switch office"], st)
        self.assertEqual([c["ok"] for c in t.checks], [True, False, True, False])
        _, t, _ = run_steps(["expect-focus-value x"], state(widgets=[], focus=None))
        self.assertFalse(t.checks[0]["ok"])
        _, t, _ = run_steps(["expect-focus-value x"], state())
        self.assertIn("this image has no focus", t.checks[0]["detail"])

    def test_expect_widget_checks_role_and_value(self):
        st = state(**SWITCH_PAGE)
        _, t, _ = run_steps(["expect-widget switch Suggestions = off", "expect-widget switch Suggestions = on", "expect-widget button About", "expect-widget switch About"], st)
        self.assertEqual([c["ok"] for c in t.checks], [True, False, True, False])


class EvidenceTests(unittest.TestCase):
    def test_proves_is_read_and_a_bad_row_id_is_an_error(self):
        self.assertEqual(devui.parse_rows("F-SDK-8623, F-DEV-28 F-SDK-8623"), ["F-SDK-8623", "F-DEV-28"])
        self.assertEqual(devui.parse_rows(""), [])
        self.assertEqual(devui.parse_rows("F-MOB-07a"), ["F-MOB-07a"])
        for bad in ("KI-9564", "F-SDK", "sdk-1", "F-SDK-12x3"):
            with self.assertRaises(ValueError):
                devui.parse_rows(bad)
        head, steps = builtin_scenarios.parse_scn("name: x\nproves: F-A-1, F-B-2\nkey s\n")
        self.assertEqual(head["proves"], "F-A-1, F-B-2")
        self.assertEqual(steps, ["key s"])

    def test_one_scenario_gives_each_row_its_own_checks_and_verdict(self):
        st = state(lines=[(1, 1, "Remote files")], dump=["Remote files"], widgets=[])
        _, t, sc = run_steps(["expect-text-exact Remote files", "for-row F-A-1", "expect-text-exact Remote files", "for-row F-B-2", "expect-text-exact Missing",
                              "for-row all", "expect-text-exact Remote files"], st, head="proves: F-A-1, F-B-2, F-C-3\n")
        self.assertEqual(sc["proves"], ["F-A-1", "F-B-2", "F-C-3"])
        result = {"device": "mac-mini", "kind": "real", "started": "2026-12-14 10:00:00", "client_version": "iyakki test",
                  "scenarios": [{"name": "s1", "status": "fail", "reason": "x", "started": "2026-12-14 10:00:01", "restore": "none", "checks": t.checks, "shots": [], "proves": sc["proves"]}]}
        ev = devui.row_evidence(result)
        self.assertEqual(sorted(ev), ["F-A-1", "F-B-2", "F-C-3"])
        self.assertEqual(ev["F-A-1"]["verdict"], "pass")
        self.assertEqual((ev["F-A-1"]["runs"][0]["passed"], ev["F-A-1"]["runs"][0]["failed"]), (3, 0))
        self.assertEqual(ev["F-B-2"]["verdict"], "fail")
        self.assertEqual((ev["F-B-2"]["runs"][0]["passed"], ev["F-B-2"]["runs"][0]["failed"]), (2, 1))
        self.assertEqual(ev["F-C-3"]["verdict"], "pass", "another row's failed check is not this row's")
        self.assertEqual((ev["F-A-1"]["machine"], ev["F-A-1"]["date"]), ("mac-mini", "2026-12-14"))
        self.assertEqual([c["result"] for c in ev["F-B-2"]["runs"][0]["checks"]], ["pass", "fail", "pass"])

    def test_skipped_errored_and_checkless_runs_are_never_a_pass(self):
        def one(status, checks):
            return devui.row_evidence({"device": "d", "kind": "real", "started": "2026-12-14 10:00:00", "scenarios": [{"name": "s", "status": status, "reason": "", "checks": checks, "shots": [], "proves": ["F-A-1"]}]})["F-A-1"]
        self.assertEqual(one("skipped", [])["verdict"], "skipped")
        self.assertEqual(one("error", [{"name": "a", "ok": True, "detail": ""}])["verdict"], "error")
        self.assertEqual(one("pass", [])["verdict"], "no-check")
        self.assertEqual(one("pass", [{"name": "a", "ok": True, "skipped": True, "detail": "skipped: no PIL"}])["verdict"], "no-check", "a skipped check proves nothing")
        self.assertEqual(one("pass", [{"name": "a", "ok": True, "detail": ""}])["verdict"], "pass")
        self.assertEqual(one("error", [{"name": "a", "ok": False, "detail": ""}])["verdict"], "fail")

    def test_the_files_are_written_one_per_row_with_an_index_and_nothing_when_no_row_is_declared(self):
        out = tempfile.mkdtemp(prefix="iyakki-devtools-ev-")
        result = {"device": "mac-mini", "kind": "real", "started": "2026-12-14 10:00:00", "client_version": "v",
                  "scenarios": [{"name": "s1", "status": "pass", "reason": "", "checks": [{"name": "a", "ok": True, "detail": "d"}], "shots": [{"file": "s1/01-a.png"}], "proves": ["F-A-1", "F-B-2"]},
                                {"name": "s2", "status": "pass", "reason": "", "checks": [{"name": "b", "ok": False, "detail": "d"}], "shots": [], "proves": ["F-A-1"]},
                                {"name": "s3", "status": "pass", "reason": "", "checks": [], "shots": []}]}
        folder = devui.write_evidence(result, out)
        self.assertEqual(sorted(os.listdir(folder)), ["F-A-1.json", "F-B-2.json", "index.md"])
        with open(os.path.join(folder, "F-A-1.json")) as f:
            a = json.load(f)
        self.assertEqual((a["row"], a["machine"], a["date"], a["verdict"], len(a["runs"])), ("F-A-1", "mac-mini", "2026-12-14", "fail", 2))
        self.assertEqual(a["runs"][0]["shots"], ["s1/01-a.png"])
        self.assertIn("does not change FEATURES.md", a["note"])
        with open(os.path.join(folder, "index.md")) as f:
            index = f.read()
        self.assertIn("| F-A-1 | fail | s2 | 0 | 1 | F-A-1.json |", index)
        self.assertIn("| F-B-2 | pass | s1 | 1 | 0 | F-B-2.json |", index)
        self.assertIsNone(devui.write_evidence({"device": "d", "scenarios": [{"name": "s3", "status": "pass", "checks": []}]}, out))

    def test_a_python_scenario_declares_its_rows_too(self):
        @devui.scenario("devtools-test-py", proves=("F-A-1", "F-B-2"))
        def _s(t):
            pass
        self.assertEqual(devui.SCENARIOS.pop("devtools-test-py")["proves"], ["F-A-1", "F-B-2"])
        with self.assertRaises(ValueError):
            devui.scenario("devtools-test-bad", proves=("nope",))(lambda t: None)


if __name__ == "__main__":
    unittest.main()
