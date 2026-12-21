"""The comparison of the tile walk (F-SDK-724) needs no guest: two records that differ in one tile fail, two that agree pass, a missing camera is said, not
passed silently, and the command line exits with the right code."""
import json
import os
import subprocess
import sys
import tempfile
import types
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


class Walk(unittest.TestCase):
    """`walk` over a fake guest: a Home with two groups of tiles, no guest and no session_ui of the real kind."""

    class Btn:
        def __init__(self, label):
            self.label = label

    class Screen:
        def __init__(self, app, labels, words=""):
            self.app, self.buttons, self._words = app, [Walk.Btn(l) for l in labels], words

        def text(self):
            return self._words

    def fake_ui(self, broken=(), stuck=(), blank=()):
        """Home lists group tools and group media; a tile opens an app of its own name; `broken` raises on a click, `stuck` stays after Home, `blank` draws nothing."""
        ui = types.ModuleType("session_ui")
        ui.where = ["Home", None]
        groups = {"group tools": ["NOTES", "FILES"], "group media": ["CAMERA"]}
        ui.opened = []

        def home(s):
            tile = ui.where[1]
            if tile in stuck and ui.where[0] != "Home":
                ui.where[0] = tile  # does not leave
            else:
                ui.where = ["Home", None]
            return state(s)

        def state(s):
            if ui.where[0] == "Home":
                return Walk.Screen("Home", list(groups) + ["home"])
            if ui.where[0] in groups:
                return Walk.Screen("Home", groups[ui.where[0]] + ["home", "back"])
            return Walk.Screen(ui.where[0], [] if ui.where[0] in blank else ["close"], "" if ui.where[0] in blank else "words")

        def click(s, label, wait=0.8):
            if label in groups:
                ui.where = [label, None]
            else:
                if label in broken:
                    raise RuntimeError("click failed")
                ui.opened.append(label)
                ui.where = [label, label]

        ui.home, ui.click, ui.state = home, click, state
        return ui

    def run_walk(self, ui, has_camera=False):
        sys.modules["session_ui"] = ui
        self.addCleanup(sys.modules.pop, "session_ui", None)
        return tilewalk.walk(object(), "program", has_camera)

    def test_every_tile_of_every_group_is_opened_looked_at_and_left_and_the_record_compares_with_itself(self):
        ui = self.fake_ui()
        r = self.run_walk(ui)
        self.assertEqual([(t["group"], t["tile"]) for t in r["tiles"]], [("tools", "NOTES"), ("tools", "FILES"), ("media", "CAMERA")])
        self.assertEqual(ui.opened, ["NOTES", "FILES", "CAMERA"])
        for t in r["tiles"]:
            self.assertEqual((t["opened"], t["drew"], t["left"], t["app"]), (True, True, True, t["tile"]), t)
        self.assertEqual(tilewalk.blocking(tilewalk.compare(r, dict(r, way="thread"))), [])

    def test_a_tile_that_raises_stays_stuck_or_draws_nothing_is_recorded_as_such_and_the_walk_goes_on(self):
        r = self.run_walk(self.fake_ui(broken=("NOTES",), stuck=("FILES",), blank=("CAMERA",)))
        by = {t["tile"]: t for t in r["tiles"]}
        self.assertEqual(len(by), 3, "one bad tile does not stop the walk")
        self.assertFalse(by["NOTES"]["opened"])
        self.assertIn("RuntimeError: click failed", by["NOTES"]["note"])
        self.assertTrue(by["FILES"]["opened"] and not by["FILES"]["left"])
        self.assertTrue(by["CAMERA"]["opened"] and not by["CAMERA"]["drew"])
        good = self.run_walk(self.fake_ui())
        d = tilewalk.blocking(tilewalk.compare(r, dict(good, way="thread")))
        self.assertTrue(any(x.startswith("tools / NOTES: opened") for x in d) and any(x.startswith("tools / FILES: left") for x in d), d)

    def test_without_a_camera_the_camera_tile_says_so_and_with_one_the_record_carries_whether_it_opened(self):
        r = self.run_walk(self.fake_ui(), has_camera=False)
        cam = [t for t in r["tiles"] if t["tile"] == "CAMERA"][0]
        self.assertIn(tilewalk.ACCEPT_NOTE, cam["note"])
        self.assertEqual(r["camera"], {"device": False, "opened": True})
        r = self.run_walk(self.fake_ui(), has_camera=True)
        self.assertEqual(r["camera"], {"device": True, "opened": True})
        self.assertNotIn(tilewalk.ACCEPT_NOTE, [t for t in r["tiles"] if t["tile"] == "CAMERA"][0]["note"])
        r = self.run_walk(self.fake_ui(broken=("CAMERA",)), has_camera=True)
        self.assertEqual(r["camera"], {"device": True, "opened": False})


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


class IsTile(unittest.TestCase):
    def test_the_top_bar_and_the_page_dots_are_not_tiles_and_a_sized_tile_is(self):
        class B:
            def __init__(self, w, h):
                self.w, self.h = w, h
        self.assertTrue(tilewalk._is_tile(B(176, 232)))
        self.assertFalse(tilewalk._is_tile(B(120, 50)))  # IYAKKI menu
        self.assertFalse(tilewalk._is_tile(B(23, 23)))   # go to Build
        self.assertTrue(tilewalk._is_tile(object()))     # a fake with no size


if __name__ == "__main__":
    unittest.main()
