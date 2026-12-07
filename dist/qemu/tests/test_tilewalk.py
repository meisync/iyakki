"""The comparison of the tile walk (F-SDK-724) needs no guest: two records that differ in one tile fail, two that agree pass, a missing camera is said, not
passed silently, and the command line exits with the right code."""
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import tilewalk  # noqa: E402


def tile(group, name, opened=True, drew=True, left=True, app=None):
    return {"group": group, "tile": name, "opened": opened, "app": app if app is not None else name, "drew": drew, "left": left, "note": ""}


def rec(way, tiles, camera=False, cam_opened=False):
    return {"way": way, "tiles": tiles, "camera": {"device": camera, "opened": cam_opened}}


BASE = [tile("tools", "NOTES"), tile("tools", "FILES"), tile("media", "CAMERA", opened=False, drew=False)]


class Compare(unittest.TestCase):
    def test_two_ways_that_agree_pass_and_the_missing_camera_is_a_note_not_a_pass(self):
        d = tilewalk.compare(rec("program", BASE), rec("thread", BASE))
        self.assertEqual(tilewalk.blocking(d), [])
        self.assertTrue(any(x.startswith("camera not compared") for x in d), d)

    def test_a_tile_that_does_not_open_in_the_program_fails(self):
        prog = [tile("tools", "NOTES", opened=False, drew=False), BASE[1], BASE[2]]
        d = tilewalk.blocking(tilewalk.compare(rec("program", prog), rec("thread", BASE)))
        self.assertEqual(len(d), 2, d)
        self.assertTrue(all(x.startswith("tools / NOTES") for x in d), d)

    def test_a_tile_that_cannot_be_left_or_shows_another_app_fails(self):
        prog = [tile("tools", "NOTES", left=False), tile("tools", "FILES", app="Other"), BASE[2]]
        d = tilewalk.blocking(tilewalk.compare(rec("program", prog), rec("thread", BASE)))
        self.assertTrue(any("left is False in the program" in x for x in d), d)
        self.assertTrue(any("shows the app 'Other'" in x for x in d), d)

    def test_a_tile_walked_in_one_way_only_and_an_empty_walk_fail(self):
        d = tilewalk.blocking(tilewalk.compare(rec("program", BASE[:2]), rec("thread", BASE)))
        self.assertTrue(any("thread way only" in x for x in d), d)
        d = tilewalk.blocking(tilewalk.compare(rec("program", []), rec("thread", BASE)))
        self.assertTrue(any("nothing was walked" in x for x in d), d)

    def test_a_record_with_the_wrong_way_label_fails(self):
        d = tilewalk.blocking(tilewalk.compare(rec("thread", BASE), rec("thread", BASE)))
        self.assertTrue(any("its way is 'thread'" in x for x in d), d)

    def test_with_a_virtual_camera_in_both_ways_the_camera_tile_is_compared(self):
        ok = [BASE[0], BASE[1], tile("media", "CAMERA")]
        self.assertEqual(tilewalk.blocking(tilewalk.compare(rec("program", ok, True, True), rec("thread", ok, True, True))), [])
        d = tilewalk.blocking(tilewalk.compare(rec("program", BASE, True, False), rec("thread", ok, True, True)))
        self.assertTrue(any(x.startswith("CAMERA: opened is False in the program") for x in d), d)
        self.assertFalse(any(x.startswith("camera not compared") for x in tilewalk.compare(rec("program", ok, True, True), rec("thread", ok, True, True))))


class CommandLine(unittest.TestCase):
    def run_cli(self, a, b):
        with tempfile.TemporaryDirectory() as d:
            pa, pb = os.path.join(d, "a.json"), os.path.join(d, "b.json")
            json.dump(a, open(pa, "w"))
            json.dump(b, open(pb, "w"))
            return subprocess.run([sys.executable, "-I", os.path.join(HERE, "..", "tilewalk.py"), "compare", pa, pb], capture_output=True, text=True)

    def test_exit_codes(self):
        self.assertEqual(self.run_cli(rec("program", BASE), rec("thread", BASE)).returncode, 0)
        r = self.run_cli(rec("program", [tile("tools", "NOTES", opened=False)] + BASE[1:]), rec("thread", BASE))
        self.assertEqual(r.returncode, 1)
        self.assertIn("FAIL tools / NOTES", r.stdout)
        r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "..", "tilewalk.py"), "compare", "/nonexistent/a", "/nonexistent/b"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)


if __name__ == "__main__":
    unittest.main()
