"""The bulk evidence runner's pure parts (dist/autotest/evidencerun.py): the DOCTOR report parser, the result writer and its honesty rule, the screen
checks and the input guard. No device is needed."""
import json, os, struct, sys, tempfile, unittest, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import evidencerun as E  # noqa: E402

REPORT = """[Warning] The clock is ahead of the network time and was left alone until you agree to put it back.
    5 seconds ahead
    fix: Open Time
[Note] No camera was found (fine if this computer has none).
    fix: Open Browser settings
"""

STATE = {"app": "Widgets", "page": "", "screen": [1920, 1080], "focused": "", "focused_secret": False, "text_hidden": False,
         "buttons": [{"label": "Forms", "secret": False}, {"label": "Pass", "secret": True}],
         "lines": [{"text": "Forms", "x": 57, "y": 221}, {"text": "Form rows (switch)", "x": 333, "y": 93}]}


def png(w, h, pixel):
    raw = b"".join(b"\x00" + b"".join(pixel(x, y) for x in range(w)) for y in range(h))

    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


class DoctorParser(unittest.TestCase):
    def test_findings_are_parsed_with_severity_detail_and_fix(self):
        f = E.parse_doctor_report(REPORT)
        self.assertEqual([x["severity"] for x in f], ["Warning", "Note"])
        self.assertEqual(f[0]["detail"], "5 seconds ahead")
        self.assertEqual(f[0]["fix"], "Open Time")
        self.assertEqual(f[1]["detail"], "")

    def test_findings_map_to_rule_ids(self):
        f = E.parse_doctor_report(REPORT)
        self.assertEqual([E.rule_id(x["text"]) for x in f], ["time-ahead", "camera-none"])

    def test_every_rule_has_a_pattern_that_matches_its_own_sentence(self):
        for rid, sentence in E.SAMPLE_SENTENCES.items():
            self.assertEqual(E.rule_id(sentence), rid, rid)
        self.assertEqual(sorted(E.SAMPLE_SENTENCES), sorted(E.DOCTOR_RULES))

    def test_a_clean_report_is_empty(self):
        self.assertEqual(E.parse_doctor_report(""), [])

    def test_unknown_sentence_has_no_rule(self):
        self.assertIsNone(E.rule_id("Something nobody wrote a rule for."))

    def test_rules_stay_in_step_with_the_source(self):
        src = os.path.join(HERE, "..", "..", "..", "crates", "iyakki-shared", "src", "doctor.rs")
        if not os.path.exists(src):
            self.skipTest("source not present")
        text = open(src).read()
        for rid in E.DOCTOR_RULES:
            self.assertIn('"%s"' % rid, text, rid)


class DoctorResults(unittest.TestCase):
    def test_a_report_that_did_not_run_gives_could_not_run_for_every_rule(self):
        rs = E.doctor_results(None, "dev", "macmini", "T")
        self.assertTrue(all(r["status"] == "could-not-run" for r in rs))
        self.assertEqual(len(rs), len(E.DOCTOR_RULES) + 1)

    def test_a_firing_rule_is_a_fail_with_ran_true_and_camera_is_hardware(self):
        rs = {r["check"]: r for r in E.doctor_results(REPORT, "dev", "macmini", "T")}
        self.assertEqual(rs["doctor:time-ahead"]["status"], "fail")
        self.assertTrue(rs["doctor:time-ahead"]["ran"])
        self.assertEqual(rs["doctor:camera-none"]["status"], "could-not-run")
        self.assertIn("hardware", rs["doctor:camera-none"]["reason"])

    def test_a_quiet_probe_rule_passes_as_absence_and_says_so(self):
        rs = {r["check"]: r for r in E.doctor_results("", "dev", "macmini", "T")}
        self.assertEqual(rs["doctor:disk-full"]["status"], "pass")
        self.assertEqual(rs["doctor:disk-full"]["strength"], "absence-of-finding")
        self.assertEqual(rs["doctor:doctor-report"]["status"], "pass")

    def test_a_rule_whose_condition_is_unknown_is_not_passed(self):
        rs = {r["check"]: r for r in E.doctor_results("", "dev", "macmini", "T")}
        self.assertEqual(rs["doctor:vpn-blocked"]["status"], "could-not-run")

    def test_an_unmatched_finding_is_kept_as_its_own_result(self):
        rs = E.doctor_results("[Problem] Brand new sentence.\n", "dev", "macmini", "T")
        self.assertTrue(any(r["check"].startswith("doctor:unmatched-") and r["status"] == "fail" for r in rs))


class ResultWriter(unittest.TestCase):
    def test_pass_needs_an_observation(self):
        with self.assertRaises(ValueError):
            E.make_result("x:1", "dev", "pass", "", "ran it", "T", observed=[])

    def test_could_not_run_needs_a_reason_and_status_is_checked(self):
        with self.assertRaises(ValueError):
            E.make_result("x:1", "dev", "could-not-run", "", "ran it", "T")
        with self.assertRaises(ValueError):
            E.make_result("x:1", "dev", "maybe", "r", "ran it", "T")

    def test_one_file_per_check_with_safe_name(self):
        with tempfile.TemporaryDirectory() as d:
            r = E.make_result("pane:a/b c", "dev", "pass", "", "clicked", "2026-12-01T10:00:00", observed=["app Widgets"])
            p = E.write_result(d, r)
            self.assertEqual(os.path.dirname(p), d)
            self.assertNotIn("/", os.path.basename(p))
            back = json.load(open(p))
            self.assertEqual(back["check"], "pane:a/b c")
            self.assertEqual(back["device"], "dev")
            self.assertEqual(back["status"], "pass")
            self.assertEqual(sorted(os.listdir(d)), [os.path.basename(p)])

    def test_writing_twice_replaces(self):
        with tempfile.TemporaryDirectory() as d:
            a = E.make_result("c", "dev", "could-not-run", "no", "w", "T")
            b = E.make_result("c", "dev", "pass", "", "w", "T2", observed=["o"])
            E.write_result(d, a)
            E.write_result(d, b)
            self.assertEqual(len(os.listdir(d)), 1)
            self.assertEqual(json.load(open(os.path.join(d, os.listdir(d)[0])))["status"], "pass")


class ScreenChecks(unittest.TestCase):
    def test_expected_text_must_be_in_the_content_pane(self):
        self.assertEqual(E.check_pane(STATE, "Widgets", ["Form rows (switch)"], 300), [])
        self.assertTrue(E.check_pane(STATE, "Widgets", ["Forms"], 300))

    def test_wrong_app_is_a_problem(self):
        self.assertTrue(E.check_pane(STATE, "Home", [], 300))

    def test_hidden_text_is_a_problem(self):
        self.assertTrue(E.check_pane(dict(STATE, text_hidden=True), "Widgets", ["Form rows (switch)"], 300))

    def test_blank_and_drawn_frames(self):
        blank = png(40, 40, lambda x, y: b"\x10\x10\x10")
        drawn = png(40, 40, lambda x, y: bytes([(x * 7) % 256, (y * 5) % 256, (x * y) % 256]))
        self.assertTrue(E.frame_is_blank(blank)[0])
        self.assertFalse(E.frame_is_blank(drawn)[0])
        self.assertTrue(E.frame_is_blank(b"not a png")[0])


class InputGuard(unittest.TestCase):
    def test_typing_needs_app_and_focused_field(self):
        st = {"app": "Widgets", "focused": "", "buttons": []}
        self.assertIsNotNone(E.refuse_input(st, "text", "abc"))
        self.assertIsNone(E.refuse_input(dict(st, focused="Search"), "text", "abc"))

    def test_never_esc_or_q_on_home(self):
        home = {"app": "Home", "focused": "", "buttons": []}
        for k in ("Esc", "q", "escape", "Q"):
            self.assertIsNotNone(E.refuse_input(home, "key", k), k)

    def test_a_click_needs_the_button_on_screen_and_not_secret(self):
        self.assertIsNone(E.refuse_input(STATE, "click", "Forms"))
        self.assertIsNotNone(E.refuse_input(STATE, "click", "Nowhere"))
        self.assertIsNotNone(E.refuse_input(STATE, "click", "Pass"))

    def test_a_secret_focus_refuses_typing(self):
        self.assertIsNotNone(E.refuse_input({"app": "Widgets", "focused": "Password", "focused_secret": True, "buttons": []}, "text", "x"))


class Catalogue(unittest.TestCase):
    def test_panes_follow_the_widget_app_model_when_the_source_is_present(self):
        src = os.path.join(HERE, "..", "..", "..", "crates", "iyakki-app-widgets", "src", "model.rs")
        if not os.path.exists(src):
            self.skipTest("source not present")
        text = open(src).read()
        for g in E.WIDGET_GROUPS:
            self.assertIn('"%s"' % g, text)
        for _, _, title in E.WIDGET_COMPONENTS:
            self.assertIn('"%s"' % title, text)
        import re
        self.assertEqual(len(re.findall(r"^    c!\(", text, re.M)), len(E.WIDGET_COMPONENTS))


class Runner(unittest.TestCase):
    def test_runner_with_a_fake_device_writes_results_and_never_types(self):
        calls = []
        state = {"app": "Widgets", "page": "", "screen": [1920, 1080], "focused": "", "focused_secret": False, "text_hidden": False, "buttons": [], "lines": []}

        def fake(args):
            calls.append(args)
            if args[0] == "state":
                return 0, json.dumps(state)
            if args[0] == "screenshot":
                open(args[args.index("-o") + 1], "wb").write(png(40, 40, lambda x, y: bytes([x * 6, y * 6, 9])))
                return 0, ""
            return 0, ""
        with tempfile.TemporaryDirectory() as d:
            r = E.Runner(fake, "dev", d, sleep=lambda s: None, now=lambda: "2026-12-01T00:00:00", settle=1)
            r.run_doctor()
            r.run_panes()
            names = os.listdir(d)
            self.assertIn("doctor_doctor-report.json", names)
            self.assertFalse(any(c[0] == "input" and c[1] in ("text", "key") for c in calls))
            panes = [n for n in names if n.startswith("pane_")]
            self.assertTrue(panes)
            # the screen never changed and shows no buttons, so no pane may pass
            for n in panes:
                with open(os.path.join(d, n)) as f:
                    self.assertNotEqual(json.load(f)["status"], "pass", n)


if __name__ == "__main__":
    unittest.main()


ALL_REPORT = """[ok] cluster_stopped
[Warning] time_not_synchronised: The clock is ahead of the network time and was left alone until you agree to put it back.
[Note] no_camera: No camera was found (fine if this computer has none).
[ok] failed_services
"""


class DoctorAllReport(unittest.TestCase):
    def results(self, text="" if False else ALL_REPORT):
        return {r["check"]: r for r in E.doctor_all_results(text, "dev", "dev1", "t")}

    def test_every_named_rule_line_becomes_one_result_with_its_exact_name(self):
        r = self.results()
        self.assertEqual(sorted(r), ["doctor-rule:cluster_stopped", "doctor-rule:failed_services", "doctor-rule:no_camera", "doctor-rule:time_not_synchronised"])

    def test_an_ok_line_is_a_pass_with_what_was_seen_and_a_finding_is_a_fail(self):
        r = self.results()
        self.assertEqual(r["doctor-rule:cluster_stopped"]["status"], "pass")
        self.assertIn("[ok] cluster_stopped", r["doctor-rule:cluster_stopped"]["observed"][0])
        self.assertEqual(r["doctor-rule:time_not_synchronised"]["status"], "fail")
        self.assertEqual(r["doctor-rule:time_not_synchronised"]["severity"], "Warning")

    def test_a_finding_about_absent_hardware_is_could_not_run_and_not_a_fail(self):
        r = self.results()
        self.assertEqual(r["doctor-rule:no_camera"]["status"], "could-not-run")
        self.assertIn("absent", r["doctor-rule:no_camera"]["reason"])

    def test_a_report_that_could_not_be_run_makes_no_result_up(self):
        self.assertEqual(E.doctor_all_results(None, "dev", "dev1", "t"), [])
        self.assertEqual(E.doctor_all_results("", "dev", "dev1", "t"), [])

    def test_text_that_is_not_a_rule_line_is_ignored(self):
        r = {x["check"] for x in E.doctor_all_results("(This device answered without its running system's state)\nnoise\n[ok] connection\n", "dev", "d", "t")}
        self.assertEqual(r, {"doctor-rule:connection"})


class CheckupsFile(unittest.TestCase):
    """F-SDK-7504: the runner's results become the Check-ups file the core reads (iyakki_shared::checkups), pushed to the device's home."""

    @staticmethod
    def res(check, status, reason=""):
        return E.make_result(check, "kitchen", status, reason, "what", "2026-12-02T10:00:00", observed=["seen"] if status == "pass" else None)

    def test_a_run_with_a_fail_is_a_fail_with_the_first_reason_and_a_count(self):
        doc = E.checkups_document([self.res("doctor:a", "pass"), self.res("doctor:b", "fail", "disk"), self.res("doctor:c", "fail", "sound"),
                                   self.res("pane:x", "pass"), self.res("pane:y", "could-not-run", "not open")], "kitchen", 1000)
        self.assertEqual(doc["doctor"]["kitchen"], {"unix": 1000, "state": "fail", "detail": "doctor:b: disk (and 1 more)"})
        self.assertEqual(doc["evidence"], {"unix": 1000, "checked": 1, "state": "pass", "detail": ""})

    def test_all_could_not_run_is_could_not_run_and_a_part_not_run_is_left_out(self):
        doc = E.checkups_document([self.res("doctor:a", "could-not-run", "no report")], "kitchen", 5)
        self.assertEqual(doc["doctor"]["kitchen"]["state"], "could-not-run")
        self.assertIsNone(doc["evidence"], "no pane result, so no evidence run is claimed")
        self.assertEqual(E.checkups_document([], "kitchen", 5), {"doctor": {}, "evidence": None})

    def test_the_document_is_written_and_pushed_replacing_the_last_one_and_a_refusal_is_told(self):
        calls = []
        with tempfile.TemporaryDirectory() as d:
            doc = E.checkups_document([self.res("doctor:a", "pass")], "kitchen", 7)
            self.assertIsNone(E.push_checkups(lambda a: (calls.append(a), (0, ""))[1], d, doc))
            self.assertEqual(json.load(open(os.path.join(d, "checkups-import.json"))), doc)
            self.assertEqual(calls[0][:2], ["files", "push"])
            self.assertEqual(calls[0][3:], ["~/.iyakki/checkups-import.json", "--force"])
            self.assertIn("not pushed", E.push_checkups(lambda a: (1, "device refused"), d, doc))

