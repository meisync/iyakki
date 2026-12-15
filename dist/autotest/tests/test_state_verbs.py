"""The state verbs added for the real-machine scenarios (dist/autotest/verbs.py): config-set with its restore, button and focus checks, the button-area picture check."""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
sys.path.insert(0, os.path.join(HERE, "..", "..", "devtest"))
import devui  # noqa: E402
import verbs  # noqa: E402


def state(app="Settings", focused="", buttons=(), lines=(), secret=False):
    return devui.State({"app": app, "page": "", "focused": focused, "focused_secret": secret, "screen": [1000, 800],
                        "lines": [{"x": 0, "y": 0, "text": l} for l in lines],
                        "buttons": [{"label": b[0], "x": b[1], "y": b[2], "w": 100, "h": 40} for b in buttons]})


class FakeDev:
    def __init__(self, st, cfg=None):
        self.st, self.cfg, self.sets = st, dict(cfg or {}), []

    def state(self):
        return self.st

    def config_get(self, k):
        return "%s = %s" % (k, self.cfg.get(k, ""))

    def config_set(self, k, v):
        self.sets.append((k, v))
        self.cfg[k] = v


class FakeT:
    def __init__(self, dev):
        self.dev, self.checks, self.notes, self.restores, self.shots = dev, [], [], [], []

    def check(self, name, ok, detail=""):
        self.checks.append((name, bool(ok)))

    def note(self, s):
        self.notes.append(s)

    def on_restore(self, fn, label=""):
        self.restores.append(fn)


class StateVerbs(unittest.TestCase):
    def test_config_set_puts_the_old_value_back(self):
        dev = FakeDev(state(), {"keyboard.fn_mode": "media"})
        t = FakeT(dev)
        verbs.v_config_set(t, "keyboard.fn_mode fkeys")
        self.assertEqual(dev.cfg["keyboard.fn_mode"], "fkeys")
        for fn in t.restores:
            fn()
        self.assertEqual(dev.cfg["keyboard.fn_mode"], "media")

    def test_config_get_printing_two_quotes_means_empty(self):
        dev = FakeDev(state(), {"keyboard.fn_mode": '""'})
        t = FakeT(dev)
        verbs.v_config_set(t, "keyboard.fn_mode fkeys")
        t.restores[0]()
        self.assertEqual(dev.sets[-1], ("keyboard.fn_mode", ""))

    def test_screen_width_skip(self):
        with self.assertRaises(devui.Skip):
            verbs.v_skip_unless_screen_width(FakeT(FakeDev(state())), "1200")
        verbs.v_skip_unless_screen_width(FakeT(FakeDev(state())), "1000")

    @unittest.skipUnless(devui.HAVE_PIL, "needs PIL")
    def test_topbar_changed_counts_accent_pixels(self):
        from PIL import Image, ImageDraw
        a = Image.new("RGB", (1000, 800), (20, 20, 20))
        b = a.copy()
        ImageDraw.Draw(b).rectangle((600, 5, 700, 30), fill=(0, 200, 200))
        self.assertGreater(verbs.changed_pixels(a, b, (400, 0, 1000, 36)), 300)

    def test_config_set_of_an_empty_old_value_restores_empty(self):
        dev = FakeDev(state())
        t = FakeT(dev)
        verbs.v_config_set(t, "keyboard.fn_mode fkeys")
        t.restores[0]()
        self.assertEqual(dev.sets[-1], ("keyboard.fn_mode", ""))

    def test_config_set_refuses_security_keys(self):
        for k in ("developer.pairing on", "firewall.default allow", "vault.key x", "update.channel x", "net.wifi.psk x"):
            dev = FakeDev(state())
            with self.assertRaises(devui.CheckFailed):
                verbs.v_config_set(FakeT(dev), k)
            self.assertEqual(dev.sets, [], k)

    def test_button_checks(self):
        t = FakeT(FakeDev(state(buttons=[("Show password", 10, 200)])))
        verbs.v_expect_button(t, "show pass")
        verbs.v_expect_no_button(t, "Hide password")
        verbs.v_expect_no_button(t, "show password")
        self.assertEqual([ok for _, ok in t.checks], [True, True, False])

    def test_focus_checks(self):
        t = FakeT(FakeDev(state(focused="Search")))
        verbs.v_expect_focus(t, "search")
        verbs.v_expect_no_focus(t, "")
        t2 = FakeT(FakeDev(state()))
        verbs.v_expect_no_focus(t2, "")
        verbs.v_expect_focus(t2, ".")
        self.assertEqual([ok for _, ok in t.checks], [True, False])
        self.assertEqual([ok for _, ok in t2.checks], [True, False])

    def test_no_text(self):
        t = FakeT(FakeDev(state(lines=["Password", "hunter2"])))
        verbs.v_expect_no_text(t, "hunter2")
        verbs.v_expect_no_text(t, "^•+$")
        self.assertEqual([ok for _, ok in t.checks], [False, True])

    def test_buttons_box_leaves_out_the_top_bar(self):
        st = state(buttons=[("Clock", 900, 5), ("Open", 100, 300), ("Read again", 300, 400)])
        self.assertEqual(verbs.buttons_box(st), (92, 292, 408, 448))
        self.assertIsNone(verbs.buttons_box(state(buttons=[("Clock", 900, 5)])))

    @unittest.skipUnless(devui.HAVE_PIL, "needs PIL")
    def test_changed_pixels_counts_a_ring_and_ignores_outside_the_box(self):
        from PIL import Image, ImageDraw
        a = Image.new("RGB", (1000, 800), (20, 20, 20))
        b = a.copy()
        d = ImageDraw.Draw(b)
        d.rectangle((100, 300, 200, 340), outline=(255, 255, 255), width=2)
        d.rectangle((900, 5, 950, 20), fill=(255, 0, 0))   # the clock, outside the box
        box = (92, 292, 408, 448)
        self.assertGreater(verbs.changed_pixels(a, b, box), 100)
        self.assertEqual(verbs.changed_pixels(a, a, box), 0)
        self.assertEqual(verbs.changed_pixels(a, b, (0, 100, 1000, 800)), verbs.changed_pixels(a, b, box))

class Shot:
    def __init__(self, label, st):
        self.label, self.state = label, st


class LineAndDropdownVerbs(unittest.TestCase):
    APPEARANCE = ["Look", "Look", "Default, Compact, Classic and your own files", "Text font", "Dejavu", "⌄", "My look"]

    def look_state(self, value="My look"):
        return devui.State({"app": "Settings", "screen": [1920, 1200], "buttons": [], "lines": [
            {"x": 365, "y": 393, "text": "Look"}, {"x": 374, "y": 427, "text": "Look"}, {"x": 1811, "y": 439, "text": value}, {"x": 1874, "y": 439, "text": "⌄"},
            {"x": 374, "y": 448, "text": "Default, Compact and Classic."}, {"x": 374, "y": 531, "text": "Text font"}, {"x": 1816, "y": 542, "text": "Dejavu"}]})

    def test_the_dropdown_value_is_found_on_the_second_look_label(self):
        v = verbs.row_value(self.look_state(), r"^Look$")
        self.assertEqual(v[2], "My look")
        self.assertEqual(verbs.row_value(self.look_state(), r"^Text font$")[2], "Dejavu")
        self.assertIsNone(verbs.row_value(self.look_state(), r"^Nothing$"))

    def test_remember_and_restore_pick_choose_the_old_value_again(self):
        class D(FakeDev):
            def __init__(self, st):
                super().__init__(st)
                self.log = []

            def tap(self, x, y, label=""):
                self.log.append(("tap", x, y))

            def click(self, label):
                self.log.append(("click", label))
        dev = D(self.look_state("My look"))
        t = FakeT(dev)
        verbs.v_remember_value(t, "look ^Look$")
        self.assertEqual(verbs.REMEMBERED["look"], "My look")
        verbs.v_restore_pick(t, "^Look$ look")
        dev.st = self.look_state("Material light")
        t.restores[0]()
        self.assertEqual(dev.log, [("tap", 1821, 447), ("click", "My look")])
        dev.log.clear()
        dev.st = self.look_state("My look")
        t.restores[0]()
        self.assertEqual(dev.log, [], "already the remembered value: nothing is pressed")

    def shots(self, ya, yb):
        def st(y):
            return devui.State({"app": "Settings", "screen": [100, 100], "buttons": [], "lines": [{"x": 0, "y": y, "text": "Scroll test row 5"}, {"x": 0, "y": 50, "text": "Scroll test"}]})
        return FakeT(FakeDev(None)), Shot("a", st(ya)), Shot("b", st(yb))

    def test_line_moved_and_fixed(self):
        t, a, b = self.shots(300, 200)
        t.shots = [a, b]
        verbs.v_expect_line_moved(t, "a b ^Scroll test row 5$")
        verbs.v_expect_line_fixed(t, "a b ^Scroll test$")
        verbs.v_expect_line_fixed(t, "a b ^Scroll test row 5$")
        self.assertEqual([ok for _, ok in t.checks], [True, True, False])

    def test_scroll_on_starts_on_the_line(self):
        calls = []

        class D(FakeDev):
            def scroll(self, x, y, down=True, distance=300):
                calls.append((x, y, down, distance))
        st = devui.State({"app": "Settings", "screen": [100, 100], "buttons": [], "lines": [{"x": 900, "y": 1300, "text": "Scroll test row 3"}]})
        verbs.v_scroll_on(FakeT(D(st)), "^Scroll test row 3$ down 100")
        self.assertEqual(calls, [(920, 1308, True, 100)])


if __name__ == "__main__":
    unittest.main()
