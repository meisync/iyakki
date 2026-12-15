"""The Fleet page reader of the pair driver (dist/qemu/pairdrive.py): the member's state chip is a line or two below its name."""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "qemu"))
import pairdrive as D  # noqa: E402


class _G:
    def _cmd(self, *a):
        pass


class _S:
    guest = _G()

    def dev(self, *a):
        return 0, ""


class MemberStates(unittest.TestCase):
    def test_states_are_read_below_the_name_even_with_the_menu_button_between(self):
        D.lines = lambda s: "text:\n   356,720  qemu-a\n  1208,722  x\n   363,747  this computer\n   356,825  qemu-b\n  1208,827  ⋮\n   363,852  lost\n   356,900  qemu-c\n   363,930  up\n"
        D.fleet_page = lambda s: True
        D.time.sleep = lambda x: None
        self.assertEqual(D.member_states(_S()), {"qemu-a": "this computer", "qemu-b": "lost", "qemu-c": "up"})


STATE = """text:
    37,719  qemu-a [57a3-d057-6108-7251] asks to see this screen and type on it. Allow?
buttons (use `iyakki dev input click "LABEL"`):
    37,740  599x21  Allow
   642,740  599x21  Deny
   725,214  516x21  Show qemu-a
   573,7    128x27  clock
"""


class Buttons(unittest.TestCase):
    def test_the_centre_of_a_button_is_read_from_the_state_text(self):
        self.assertEqual(D.button_center(STATE, "Allow"), (336, 750))
        self.assertEqual(D.button_center(STATE, "Deny"), (941, 750))
        self.assertIsNone(D.button_center(STATE, "Not now"))

    def test_the_card_of_the_host_is_found_by_its_words_and_answered_with_a_mouse_press(self):
        pressed = []

        class G(_G):
            def _cmd(self, c, *a):
                pressed.append(c)

        class S(_S):
            guest = G()

            def words(self):
                return STATE

            def click(self, x, y):
                pressed.append(("click", x, y))
        D.time.sleep = lambda x: None
        D.lines = lambda s: s.words()
        self.assertTrue(D.answer_host_card(S(), "asks to see this screen"))
        self.assertIn(("click", 336, 750), pressed)
        self.assertNotIn("sendkey ret", pressed)

    def test_a_toast_is_dismissed_only_when_it_is_there(self):
        clicks = []

        class S(_S):
            def words(self):
                return "text:\n buttons:\n   1116,764  100x24  Not now\n"

            def dev(self, *a):
                clicks.append(a)
                return 0, ""
        D.lines = lambda s: s.words()
        D.dismiss_toast(S())
        self.assertEqual(clicks, [("input", "click", "Not now")])
        clicks.clear()

        class T(S):
            def words(self):
                return "text:\n nothing"
        D.dismiss_toast(T())
        self.assertEqual(clicks, [])


class PressAllow(unittest.TestCase):
    def test_the_masters_own_card_is_answered_with_a_press_on_its_allow_button(self):
        pressed = []

        class S(_S):
            def words(self):
                return STATE

            def click(self, x, y):
                pressed.append((x, y))
        D.time.sleep = lambda x: None
        D.lines = lambda s: s.words()
        self.assertTrue(D.press_allow(S(), "asks to see this screen"))
        self.assertEqual(pressed, [(336, 750)])


class Polling(unittest.TestCase):
    def test_poll_returns_the_seconds_it_took_and_stops_at_the_limit(self):
        t = [0.0]
        clock = lambda: t[0]
        sleep = lambda x: t.__setitem__(0, t[0] + x)
        n = [0]

        def check():
            n[0] += 1
            return n[0] >= 4
        ok, took = D.poll(check, total=60, every=5, clock=clock, sleep=sleep)
        self.assertTrue(ok)
        self.assertEqual(took, 15)
        ok, took = D.poll(lambda: False, total=60, every=5, clock=clock, sleep=sleep)
        self.assertFalse(ok)
        self.assertGreaterEqual(took, 60)


class LinkUp(unittest.TestCase):
    def test_the_link_step_leaves_the_firewall_on(self):
        cmds = []

        class S(_S):
            def root(self, c):
                cmds.append(c)
                return 0, "ok"

        class Gu:
            def __init__(self, n, ip):
                self.name, self.link_ip = n, ip
        gs = [Gu("qemu-a", "192.168.77.11"), Gu("qemu-b", "192.168.77.12")]
        D.link_up(gs, {"qemu-a": S(), "qemu-b": S()})
        self.assertTrue(cmds)
        self.assertFalse(any("firewall off" in c for c in cmds), cmds)


if __name__ == "__main__":
    unittest.main()
