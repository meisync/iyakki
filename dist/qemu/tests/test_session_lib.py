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


if __name__ == "__main__":
    unittest.main()
