"""Tests of the row-proof factory: the list and proof files (dist/qemu/row_proofs_lib.py), the proposal of a raise (dist/features/propose-raise.py)
and the plan generator (dist/features/test-raise-plan.py). No guest is needed. Run: python3 -m unittest discover dist/features/tests"""
import importlib.util, json, os, re, sys, tempfile, unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "dist", "qemu"))
import row_proofs_lib as lib  # noqa: E402


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(ROOT, path))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


propose = load("dist/features/propose-raise.py", "propose_raise")
plan = load("dist/features/test-raise-plan.py", "test_raise_plan")

PROOF = """# a comment
timeout: 30
--- run
echo hello world
echo second
--- expect
must ^hello
must second$
not ERROR
"""


class ListAndProofFiles(unittest.TestCase):
    def test_the_committed_list_and_proof_files_agree_and_every_row_exists(self):
        entries = lib.read_list()
        self.assertTrue(entries, "the list is empty")
        self.assertEqual(lib.check_consistency(entries), [])
        known = set(re.findall(r"^\| (F-[A-Z0-9]+-\d+[a-z]?) \|", open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8").read(), re.M))
        for rows, name, _p, _w in entries:
            for r in rows:
                if name != "zz_discover":
                    self.assertIn(r, known, "%s names a row that is not in FEATURES.md" % name)

    def test_a_bad_list_line_is_refused_with_its_line_number(self):
        with tempfile.NamedTemporaryFile("w", suffix=".list", delete=False) as f:
            f.write("F-X-1 | ok_name | ram | fine\nnot a row | name | ram | x\n")
        try:
            with self.assertRaises(lib.ProofError) as c:
                lib.read_list(f.name)
            self.assertIn(":2:", str(c.exception))
        finally:
            os.unlink(f.name)
        for bad in ("F-X-1 | Bad-Name | ram | x", "F-X-1 | n | rom | x", "F-X-1 | n | ram |", "F-X-1 | n"):
            with tempfile.NamedTemporaryFile("w", suffix=".list", delete=False) as f:
                f.write(bad + "\n")
            try:
                with self.assertRaises(lib.ProofError, msg=bad):
                    lib.read_list(f.name)
            finally:
                os.unlink(f.name)

    def test_a_proof_file_parses_and_a_proof_without_must_or_script_is_refused(self):
        p = lib.parse_proof(PROOF)
        self.assertEqual((p["timeout"], len(p["run"]), p["must"], p["not"]), (30, 2, ["^hello", "second$"], ["ERROR"]))
        for bad in ("--- run\necho x\n--- expect\nnot y\n", "--- expect\nmust x\n", "--- run\necho x\n--- ui\nsnap\n--- expect\nmust x\n",
                    "--- run\necho x\n--- expect\nmust (\n", "--- ui\nclick Delete everything\nsnap\n--- expect\nmust x\n", "--- ui\nhome\n--- expect\nmust x\n"):
            with self.assertRaises(lib.ProofError, msg=bad):
                lib.parse_proof(bad)

    def test_ui_steps_never_sign_out_or_power_off_or_delete(self):
        self.assertIsNone(lib.ui_step_safe("key Down", True))
        self.assertIsNone(lib.ui_step_safe("click Save", False))
        self.assertIn("signs out", lib.ui_step_safe("key Esc", True))
        self.assertIsNone(lib.ui_step_safe("key Esc", False))
        for label in ("Power off", "Delete group", "Sign out", "Reset all", "Unlock vault", "Remove this computer"):
            self.assertIsNotNone(lib.ui_step_safe("click " + label, False), label)

    def test_the_script_runs_in_its_own_fresh_folder(self):
        s = lib.script_for("abc", lib.parse_proof(PROOF), "/base")
        self.assertIn('}/abc"', s)
        self.assertIn(':-/base}', s)
        self.assertIn('rm -rf "$W"', s)


class ScreenReads(unittest.TestCase):
    """The pixel, swatch and OCR steps and the `times` and `distinct` expectations (batch 2 of the raise plan)."""

    UI = "--- ui\nsettings Appearance\nclick Dusk\nhome\npixel dusk 5 50\nswatch s1 50 15 CHAT\nocr top 0 0 100 12\nkey ]\n--- expect\n%s\n"

    def test_the_screen_steps_parse_and_a_proof_with_only_pixels_has_something_to_show(self):
        p = lib.parse_proof(self.UI % "distinct ^PIXEL \\w+ (#[0-9a-f]{6})$ 2")
        self.assertEqual(p["distinct"], [("^PIXEL \\w+ (#[0-9a-f]{6})$", 2)])
        self.assertIn("pixel dusk 5 50", p["ui"])
        lib.parse_proof("--- ui\nswatch a 10 10 CHAT\n--- expect\nmust ^PIXEL\n")
        for bad in ("--- ui\npixel x 1\n--- expect\nmust x\n", "--- ui\nocr a 1 2 3\n--- expect\nmust x\n", "--- ui\nswatch a CHAT\nsnap\n--- expect\nmust x\n",
                    "--- ui\nsnap\n--- expect\ndistinct ^no group 2\n", "--- ui\nsnap\n--- expect\ntimes ( 1\n", "--- ui\nsnap\nkey Esc\n--- expect\nmust x\n"):
            with self.assertRaises(lib.ProofError, msg=bad):
                lib.parse_proof(bad)

    def test_times_wants_exactly_that_many_lines_and_distinct_wants_that_many_values(self):
        p = lib.parse_proof("--- ui\nsnap\n--- expect\ntimes ^Talk to the AI$ 1\ndistinct ^PIXEL \\w+ (#[0-9a-f]{6})$ 3\n")
        good = "Talk to the AI\nPIXEL a #000001\nPIXEL b #000002\nPIXEL c #000003\nPIXEL d #000001\n"
        ok, ev = lib.judge(p, 0, good)
        self.assertTrue(ok, ev)
        self.assertIn("3 different values", ev)
        ok, ev = lib.judge(p, 0, good + "Talk to the AI\n")
        self.assertFalse(ok)
        self.assertIn("exactly 1", ev)
        ok, ev = lib.judge(p, 0, "Talk to the AI\nPIXEL a #000001\nPIXEL b #000001\nPIXEL c #000002\n")
        self.assertFalse(ok)
        self.assertIn("found 2", ev)

    def test_pixel_and_swatch_read_the_right_point_even_when_the_picture_is_scaled(self):
        from PIL import Image
        with tempfile.TemporaryDirectory() as d:
            png = os.path.join(d, "s.png")
            im = Image.new("RGB", (200, 100), (0, 0, 0))
            for x in range(100, 200):
                for y in range(0, 100):
                    im.putpixel((x, y), (255, 0, 0))
            im.save(png)
            self.assertEqual(lib.pixel_at(png, 25, 50), "#000000")
            self.assertEqual(lib.pixel_at(png, 75, 50), "#ff0000")
            self.assertEqual(lib.pixel_at(png, 100, 100), "#ff0000")   # the far corner stays inside the picture
            # the shell's units are half the picture's: a button at x 60..80 (units) is at 120..160 in the picture
            self.assertEqual(lib.pixel_in_box(png, (60, 10, 20, 20), (100, 50), 50, 50), "#ff0000")
            self.assertEqual(lib.pixel_in_box(png, (10, 10, 20, 20), (100, 50), 50, 50), "#000000")


class Judging(unittest.TestCase):
    def setUp(self):
        self.p = lib.parse_proof(PROOF)

    def test_pass_gives_the_matching_lines_as_evidence(self):
        ok, ev = lib.judge(self.p, 0, "hello world\nsecond\n")
        self.assertTrue(ok)
        self.assertEqual(ev, "hello world ; second")

    def test_a_missing_line_a_forbidden_line_and_a_bad_exit_status_fail(self):
        self.assertFalse(lib.judge(self.p, 0, "hello world\n")[0])
        ok, ev = lib.judge(self.p, 0, "hello world\nsecond\nERROR: x\n")
        self.assertFalse(ok)
        self.assertIn("must not appear", ev)
        ok, ev = lib.judge(self.p, 3, "hello world\nsecond\n")
        self.assertFalse(ok)
        self.assertIn("exit status 3", ev)
        self.assertTrue(lib.judge(dict(self.p, rc_any=True), 3, "hello world\nsecond\n")[0])

    def test_a_row_passes_only_when_every_proof_naming_it_passed(self):
        entries = [(["F-A-1"], "one", "ram", "x"), (["F-A-1", "F-A-2"], "two", "ram", "y"), (["F-A-3"], "three", "ram", "z")]
        st = lib.row_status(entries, {"one": ("PASS", "e1"), "two": ("PASS", "e2"), "three": ("FAIL", "bad")})
        self.assertEqual((st["F-A-1"][0], st["F-A-2"][0], st["F-A-3"][0]), ("PASS", "PASS", "FAIL"))
        st = lib.row_status(entries, {"one": ("PASS", "e1"), "two": ("FAIL", "e2")})
        self.assertEqual((st["F-A-1"][0], st["F-A-2"][0], st["F-A-3"][0]), ("FAIL", "FAIL", "SKIP"))
        st = lib.row_status(entries, {"one": ("PASS", "e1")})
        self.assertEqual(st["F-A-1"][0], "SKIP", "a proof that did not run does not prove the row")


ROW = "| F-T-1 | A thing | P5 | partial | P2 | 100/50 | none | `crate::m::t` | Old note. |\n"


class Proposing(unittest.TestCase):
    row = {"status": "PASS", "proofs": ["pf"], "evidence": "line one | line two"}

    def test_a_raise_sets_test_70_extends_notes_and_tests_and_keeps_nine_columns(self):
        new, why = propose.raise_line(ROW, self.row, "2026-11-28", "one QEMU boot of the image built from commit abc, kernel 6.x")
        self.assertIsNone(why)
        cells = [c.strip() for c in new.strip().strip("|").split("|")]
        self.assertEqual(len(cells), 9)
        self.assertEqual(cells[5], "100/70")
        self.assertIn("`crate::m::t`<br>`script:dist/qemu/row-proofs.py`<br>`script:dist/qemu/proofs.d/pf.proof`", cells[7])
        self.assertTrue(cells[8].startswith("Old note. Test 50 to 70 2026-11-28"))
        self.assertIn("the rest of the row was not", cells[8])
        self.assertNotIn("|", cells[8])

    def test_rows_already_at_70_or_with_low_impl_are_left_alone(self):
        self.assertIsNotNone(propose.raise_line(ROW.replace("100/50", "100/70"), self.row, "d", "g")[1])
        self.assertIn("Impl 40", propose.raise_line(ROW.replace("100/50", "40/50"), self.row, "d", "g")[1])

    def test_a_result_file_from_a_host_run_or_without_a_guest_is_refused(self):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"kind": "row-proofs", "host": True, "guest": {"host": True}, "date": "2026-11-28 10:00:00", "rows": {}}, f)
        try:
            self.assertTrue(propose.load_results(f.name)[1])
        finally:
            os.unlink(f.name)
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"kind": "row-proofs", "host": False, "guest": {}, "date": "2026-11-28 10:00:00", "rows": {}}, f)
        try:
            self.assertTrue(any("guest identity" in w for w in propose.load_results(f.name)[1]))
        finally:
            os.unlink(f.name)
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"kind": "row-proofs", "host": False, "guest": {"ram": ["6.12", "release=x"]}, "date": "2026-11-28 10:00:00", "rows": {}}, f)
        try:
            self.assertEqual(propose.load_results(f.name)[1], [])
        finally:
            os.unlink(f.name)


class TwoRuns(unittest.TestCase):
    def _write(self, rows, d):
        f = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
        json.dump({"kind": "row-proofs", "host": False, "guest": {"ram": ["6.12.1", "release=x"]}, "date": d, "image_commit": "abcdef123456", "rows": rows}, f)
        f.close()
        return f.name

    def test_a_row_is_raised_only_when_it_passed_in_every_result_file(self):
        ok = {"status": "PASS", "proofs": ["pf"], "evidence": "e"}
        a = self._write({"F-NOPE-1": ok, "F-NOPE-2": ok}, "2026-11-27 10:00:00")
        b = self._write({"F-NOPE-1": ok, "F-NOPE-2": dict(ok, status="FAIL")}, "2026-11-27 11:00:00")
        try:
            import io, contextlib
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = propose.main([a, b])
            out = buf.getvalue()
            self.assertEqual(rc, 0)
            self.assertNotIn("RAISE F-NOPE-2", out)
            self.assertIn("FAIL  F-NOPE-2", out)       # it passed in one boot and failed in the other: not raised, a draft KI instead
            self.assertIn("left  F-NOPE-1: not in FEATURES.md", out)
            self.assertIn("F-NOPE-2", out)
        finally:
            os.unlink(a); os.unlink(b)

    def test_a_dry_run_never_writes_features_md(self):
        before = open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8").read()
        a = self._write({"F-SDK-01": {"status": "PASS", "proofs": ["sdk_init_tile"], "evidence": "e"}}, "2026-11-27 10:00:00")
        try:
            import io, contextlib
            with contextlib.redirect_stdout(io.StringIO()):
                propose.main([a])
        finally:
            os.unlink(a)
        self.assertEqual(before, open(os.path.join(ROOT, "FEATURES.md"), encoding="utf-8").read())


class PlanGenerator(unittest.TestCase):
    def test_every_candidate_gets_one_harness_and_hardware_and_vendor_rows_are_out(self):
        live, cand = plan.build()
        self.assertTrue(cand)
        for r in cand:
            self.assertIn(r["h"], "abcdef")
            self.assertIn(r["t"], (30, 50))
            self.assertGreaterEqual(r["i"], 70)
        fake = dict(id="F-X-1", feat="Camera capture through a webcam", notes="", st="partial", i=100, t=50)
        self.assertEqual(plan.classify(fake), "d")
        fake["feat"] = "Reads the answer from the OpenAI API"
        self.assertEqual(plan.classify(fake), "e")
        fake["feat"] = "Settings page lists the things"
        self.assertEqual(plan.classify(fake), "b")
        fake["notes"] = "harness:a"
        self.assertEqual(plan.classify(fake), "a")

    def test_the_plan_says_plainly_when_75_is_out_of_reach(self):
        live, cand = plan.build()
        text, lo, hi, avg = plan.render(live, cand)
        self.assertIn("Test raise plan", text)
        self.assertIn("NOT reachable" if avg + hi * 20 / len(live) < 75 else "looks reachable", text)


if __name__ == "__main__":
    unittest.main()
