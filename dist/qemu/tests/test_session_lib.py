"""restart_guest must not toggle developer mode off (KI-1078): the `e` key on the Developer mode page SWITCHES, and since F-SDK-720 the page in the default build is
the real one, so `e` on a guest whose developer mode is already on (it is kept on the data volume) switched it off, which forgets the shell grant."""
import os
import sys
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import session_lib  # noqa: E402


class FakeGuest:
    def __init__(self, keys):
        self.keys = keys

    def _cmd(self, c, wait=0.0):
        self.keys.append(c)


def make(keys, whoami):
    """A Session with the boot and sign-in cut away; `whoami` is the list of answers `dev whoami` gives in turn (the last one repeats)."""
    s = object.__new__(session_lib.Session)
    s.guest = FakeGuest(keys)
    answers = list(whoami)
    s.dev = lambda *a, **k: answers.pop(0) if len(answers) > 1 else answers[0]
    return s


ON = (0, "developer mode On, by admin")
OFF = (1, "iyakki: developer mode is off")


class SwitchOnTests(unittest.TestCase):
    def run_it(self, whoami):
        keys = []
        with mock.patch.object(session_lib.time, "sleep", lambda *_: None):
            ok = make(keys, whoami).dev_mode_on_after_restart()
        return ok, keys

    def test_already_on_presses_nothing(self):
        ok, keys = self.run_it([ON])
        self.assertTrue(ok)
        self.assertNotIn("sendkey e", keys)

    def test_a_slow_first_answer_does_not_switch_it_off(self):
        ok, keys = self.run_it([OFF, OFF, ON])
        self.assertTrue(ok)
        self.assertNotIn("sendkey e", keys)

    def test_off_is_switched_on_once(self):
        ok, keys = self.run_it([OFF, OFF, OFF, OFF, ON])
        self.assertTrue(ok)
        self.assertEqual(keys.count("sendkey e"), 1)

    def test_never_on_gives_up_false(self):
        ok, keys = self.run_it([OFF])
        self.assertFalse(ok)


# ---- answering the developer-mode approval card (KI 6xxx: the card has buttons, `8` no longer answers it, `dev input` refuses while it is open) ----

BANNER = """app: Home
text:
   407,14   DEV · SHELL REQUEST from box-1
regions:
   355,57   568x25  developer mode approval: answer
"""
CARD = """app: Home
regions:
   355,57   568x25  developer mode approval
   400,300  120x30  Approve
   530,300  230x30  Approve 10 min + auto 4 h
   770,300  80x30   Deny
   860,200  20x20   developer mode approval: close
"""


class CardTests(unittest.TestCase):
    def test_regions_are_read_with_their_size(self):
        r = session_lib.state_regions(CARD)
        self.assertIn((530, 300, 230, 30, "Approve 10 min + auto 4 h"), r)
        self.assertIn((400, 300, 120, 30, "Approve"), r)

    def test_the_click_goes_to_the_middle_of_the_wanted_button(self):
        self.assertEqual(session_lib.card_click_point(CARD, "Approve 10 min + auto 4 h"), (645, 315))
        self.assertEqual(session_lib.card_click_point(CARD, "Approve"), (460, 315))

    def test_a_closed_card_is_opened_through_its_banner(self):
        self.assertEqual(session_lib.card_click_point(BANNER, "Approve"), (639, 69))

    def test_nothing_to_click_when_no_card_and_no_banner(self):
        self.assertIsNone(session_lib.card_click_point("app: Home\nregions:\n   10,10  50x20  Files\n", "Approve"))

    def test_shell_scope_and_computer_name_are_read_from_whoami(self):
        w = "iyakki (x): this computer is “box-1”, acting as admin\nScopes this computer holds: install, debug, shell, kube\n"
        self.assertTrue(session_lib.shell_scope_held(w))
        self.assertEqual(session_lib.whoami_computer(w), "box-1")
        self.assertFalse(session_lib.shell_scope_held(w.replace("shell, ", "")))
        # the list of scopes with an unticked line must not count as held
        self.assertFalse(session_lib.shell_scope_held("Scopes this computer holds: install, debug\n  [ ] shell   run any command\n"))

    def test_answering_clicks_the_card_with_the_mouse_and_never_presses_8(self):
        keys, clicks = [], []
        s = object.__new__(session_lib.Session)
        s.guest = FakeGuest(keys)
        seq = [BANNER, CARD, CARD]
        s.dev = lambda *a, **k: (0, seq.pop(0) if len(seq) > 1 else seq[0])
        s.click_xy = lambda x, y: clicks.append((x, y))

        class P:
            n = 0

            def poll(self):
                self.n += 1
                return 0 if self.n > 3 else None
        with mock.patch.object(session_lib.time, "sleep", lambda *_: None):
            s.answer_card(P(), "Approve 10 min + auto 4 h", timeout=30)
        self.assertEqual(clicks[0], (639, 69))
        self.assertIn((645, 315), clicks)
        self.assertNotIn("sendkey 8", keys)

    def test_the_guest_gets_a_usb_mouse_the_shell_reads(self):
        a = session_lib.pointer_args([])
        self.assertIn("usb-mouse,bus=ptrxhci.0", a)
        self.assertIn("qemu-xhci,id=ptrxhci", a)

    def test_a_run_with_its_own_xhci_controller_is_left_alone(self):
        self.assertEqual(session_lib.pointer_args(["-device", "qemu-xhci,id=evxhci"]), [])


if __name__ == "__main__":
    unittest.main()
