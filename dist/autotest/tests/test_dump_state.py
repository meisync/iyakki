"""Tests for the --dump-state mode (E.Runner.dump_panes, used by dist/autotest/evidence-run.py): it visits every group and pane of the Widgets bench and
writes the whole text list of each pane to <outdir>/<pane id>.txt. No device: a BenchFake stands in for the bench. Run from the repository root:
    python3 -m unittest dist/autotest/tests/test_dump_state.py
"""
import json, os, struct, sys, tempfile, unittest, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import evidencerun as E  # noqa: E402


def png():
    """A one-pixel PNG (the screenshot the fake returns; the dump does not read it)."""
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    raw = b"\x00\x00\x00\x00"
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


class BenchFake:
    """A stand-in for the Widgets bench. The list on the left holds every group and every pane, but shows only a window of WINDOW of them, and the
    window starts scrolled down (TOP), so the first group is above the screen until the list is swiped down. A swipe up moves the window down the
    list, a swipe down moves it back up. A click works only on a label in the window and shows that label's lines in the content pane. Each pane
    has twenty lines, so a dump that keeps only the first dozen fails. Nothing else is simulated."""

    WINDOW = 20
    TOP = 14

    def __init__(self):
        self.labels = list(E.WIDGET_GROUPS) + [t for _c, _g, t in E.WIDGET_COMPONENTS] + list(E.RESULTS_PAGES)
        self.lines = {label: ["%s line %d" % (label, i) for i in range(1, 21)] for label in self.labels}
        self.open_pane = E.WIDGET_GROUPS[0]
        self.top = self.TOP
        self.calls = []

    def visible(self):
        return self.labels[self.top:self.top + self.WINDOW]

    def state_doc(self):
        texts = ["Widgets", self.open_pane] + self.lines[self.open_pane]
        lines = [{"text": t, "x": 51 if i == 0 else 600, "y": 8 + 14 * i} for i, t in enumerate(texts)]
        lines += [{"text": b, "x": 76, "y": 100 + 24 * i} for i, b in enumerate(self.visible())]
        buttons = [{"label": "Back", "secret": False}] + [{"label": b, "secret": False} for b in self.visible()]
        return {"app": "Widgets", "page": "", "screen": [1920, 1080], "focused": "", "focused_secret": False, "text_hidden": False,
                "lines": lines, "buttons": buttons}

    def run(self, args):
        self.calls.append(list(args))
        if args[:2] == ["state", "--json"]:
            return 0, json.dumps(self.state_doc())
        if args[:2] == ["input", "swipe"]:
            x1, y1, x2, y2 = (int(v) for v in args[2:6])
            step = self.WINDOW // 2  # a swipe moves the list by about half a window, as on the device
            if y2 < y1:  # the finger moves up: the list moves up, later labels come into the window
                self.top = min(len(self.labels) - self.WINDOW, self.top + step)
            elif y2 > y1:  # the finger moves down: the list moves back up
                self.top = max(0, self.top - step)
            return 0, "Sent to the shell on the device's screen."
        if args[:2] == ["input", "click"]:
            if args[2] in self.visible():
                self.open_pane = args[2]
                return 0, "Sent to the shell on the device's screen."
            return 1, "no such button on the screen"
        if args[0] == "screenshot":
            with open(args[args.index("-o") + 1], "wb") as f:
                f.write(png())
            return 0, ""
        return 1, "unexpected call %r" % (args,)


class DumpState(unittest.TestCase):
    def setUp(self):
        self.fake = BenchFake()
        self.outdir = tempfile.mkdtemp()
        self.runner = E.Runner(self.fake.run, "dev1", tempfile.mkdtemp(), sleep=lambda s: None, now=lambda: "t", settle=1)

    def test_every_pane_gets_a_file_with_all_its_lines(self):
        out = self.runner.dump_panes(self.outdir)
        for cid, _g, title in E.WIDGET_COMPONENTS:
            path = os.path.join(self.outdir, cid + ".txt")
            self.assertTrue(os.path.exists(path), cid)
            with open(path) as f:
                text = f.read()
            self.assertIn("%s line 20" % title, text, "the last line of %s is missing" % cid)
            self.assertEqual(out[cid], "ok", cid)
        for page in E.RESULTS_PAGES:
            self.assertTrue(os.path.exists(os.path.join(self.outdir, "results-" + page.lower() + ".txt")), page)

    def test_the_list_is_swiped_to_the_top_so_the_first_group_is_reached(self):
        # the first group starts above the window: the dump must bring it into view (a swipe down), not give up on it
        out = self.runner.dump_panes(self.outdir)
        self.assertEqual(out["listview"], "ok")
        self.assertEqual(out["listview_multi"], "ok")
        self.assertEqual(out["treeview"], "ok")
        # input swipe x1 y1 x2 y2 ms: a swipe down has y2 greater than y1
        self.assertTrue(any(c[1] == "swipe" and int(c[5]) > int(c[3]) for c in self.fake.calls if c[:1] == ["input"]))

    def test_the_file_has_a_header_with_the_app_and_the_buttons(self):
        self.runner.dump_panes(self.outdir)
        with open(os.path.join(self.outdir, "listview.txt")) as f:
            text = f.read()
        self.assertTrue(text.startswith("app: Widgets\n"))
        self.assertIn("\nbuttons:\n", text)
        self.assertIn("\ntext:\n", text)

    def test_only_clicks_and_swipes_are_sent_and_no_result_is_written(self):
        self.runner.dump_panes(self.outdir)
        inputs = [c for c in self.fake.calls if c[:1] == ["input"]]
        self.assertTrue(inputs)
        self.assertTrue(all(c[1] in ("click", "swipe") for c in inputs), inputs)
        self.assertEqual(self.runner.all, [])

    def test_a_pane_button_missing_from_the_screen_is_reported_not_faked(self):
        self.fake.labels.remove("ListView (one choice)")
        out = self.runner.dump_panes(self.outdir)
        self.assertNotEqual(out["listview"], "ok")
        self.assertFalse(os.path.exists(os.path.join(self.outdir, "listview.txt")))


class RunPanesFromScrolledList(unittest.TestCase):
    """The normal run (run_panes, the pane checks and the probes) starts with the list where the last run left it. A group above the window
    must still be reached (a swipe back to the top), as the dump does; before the fix the first group was reported as not on the screen."""

    def test_the_first_group_is_reached_when_the_list_starts_scrolled_down(self):
        fake = BenchFake()
        runner = E.Runner(fake.run, "dev1", tempfile.mkdtemp(), sleep=lambda s: None, now=lambda: "t", settle=1)
        runner.run_panes()
        group = [r for r in runner.all if r["check"] == "pane:group-lists-and-trees"]
        self.assertTrue(group, "the group was not visited")
        self.assertNotIn("not on the screen", group[0]["reason"])


if __name__ == "__main__":
    unittest.main()
