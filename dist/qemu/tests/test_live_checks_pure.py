"""The pure helpers of the live push checks (live_checks_pure.py): the phase watcher script, its trace, the stranger and the running build."""
import os
import subprocess
import sys
import tempfile
import threading
import time
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import live_checks_pure as L  # noqa: E402

NOTE_STOCK = b"iyakki-build-note=default-0000000000"


class Notes(unittest.TestCase):
    def test_with_note_keeps_length(self):
        data = b"\x7fELF.." + NOTE_STOCK + b"..tail"
        out = L.with_note(data, "stranger-1-0000000")
        self.assertEqual(len(out), len(data))
        self.assertIn(b"iyakki-build-note=stranger-1-0000000", out)
        self.assertNotIn(NOTE_STOCK, out)

    def test_with_note_replaces_a_pushed_note(self):
        data = b"xx iyakki-build-note=pushed-B-000000000 yy"
        self.assertIn(b"pushed-E-000000000", L.with_note(data, "pushed-E-000000000"))

    def test_wrong_length_refused(self):
        with self.assertRaises(ValueError):
            L.with_note(b"iyakki-build-note=default-0000000000", "short")

    def test_no_note_refused(self):
        with self.assertRaises(ValueError):
            L.with_note(b"no note here", "pushed-E-000000000")


class Running(unittest.TestCase):
    def test_finds_the_build_that_runs(self):
        self.assertEqual(L.running_build({"core-A": "aaa", "core-B": "bbb"}, "bbb"), "core-B")

    def test_none_when_nothing_matches(self):
        self.assertIsNone(L.running_build({"core-A": "aaa"}, "zzz"))


class Trace(unittest.TestCase):
    def test_phases_in_order_and_link(self):
        t = "5.0 healthy\n9.1 exec\n9.4 starting\nlinked\n31.0 rolled-back\n"
        r = L.parse_trace(t)
        self.assertEqual(r["phases"], ["healthy", "exec", "starting", "rolled-back"])
        self.assertTrue(r["linked"])

    def test_no_link(self):
        self.assertFalse(L.parse_trace("5.0 healthy\n")["linked"])

    def test_rollback_proven_needs_order(self):
        self.assertTrue(L.rollback_seen(L.parse_trace("1 exec\n2 starting\nlinked\n30 rolled-back\n")))
        self.assertFalse(L.rollback_seen(L.parse_trace("1 healthy\n")))
        self.assertFalse(L.rollback_seen(L.parse_trace("1 starting\nlinked\n")))
        self.assertFalse(L.rollback_seen(L.parse_trace("1 rolled-back\n")))


class WatcherScript(unittest.TestCase):
    def test_script_sees_the_phases_and_links(self):
        d = tempfile.mkdtemp()
        st = os.path.join(d, "state.json")
        open(st, "w").write('{"format":1,"phase":"healthy"}')
        p = subprocess.Popen(["sh", "-c", L.watcher_script(d, 300, 0.02)], stdout=subprocess.PIPE, text=True)

        def drive():
            for ph in ("exec", "starting", "rolled-back"):
                time.sleep(0.4)
                open(st + ".t", "w").write('{"format":1,"phase":"%s"}' % ph)
                os.replace(st + ".t", st)
        th = threading.Thread(target=drive)
        th.start()
        out = p.communicate(timeout=30)[0]
        th.join()
        r = L.parse_trace(out)
        self.assertEqual(r["phases"], ["healthy", "exec", "starting", "rolled-back"])
        self.assertTrue(r["linked"])
        self.assertTrue(os.path.islink(os.path.join(d, "healthy")))
        self.assertTrue(L.rollback_seen(r))

    def test_script_gives_up(self):
        d = tempfile.mkdtemp()
        out = subprocess.run(["sh", "-c", L.watcher_script(d, 5, 0.01)], capture_output=True, text=True, timeout=20).stdout
        self.assertEqual(L.parse_trace(out)["phases"], [])


if __name__ == "__main__":
    unittest.main()
