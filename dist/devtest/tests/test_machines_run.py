"""The pure parts of the Machines run kit (dist/devtest/machines-run.py): no device is touched."""
import importlib.util
import io
import os
import sys
import unittest
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import devui  # noqa: E402

spec = importlib.util.spec_from_file_location("machines_run", os.path.join(HERE, "..", "machines-run.py"))
mr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mr)


def st(app="SAMPLE", buttons=(), lines=()):
    return devui.State({"app": app, "page": "", "focused": "", "screen": [1920, 1080],
                        "lines": [{"text": t, "x": 0, "y": 0} for t in lines],
                        "buttons": [{"label": l, "x": 0, "y": 0, "w": 10, "h": 10} for l in buttons]})


class OwnerOnly(unittest.TestCase):
    def test_the_kit_never_presses_an_approval_a_switch_or_a_show_button(self):
        for label in ("Allow", "Deny", "allow", "Show lenovo", "Show alpha", "Share this screen", "Stop sharing this screen", "Approve", "Yes", "Sign in", "Remove lenovo"):
            self.assertIsNotNone(mr.click_refusal(label), label)

    def test_the_kit_presses_only_the_two_buttons_that_change_nothing(self):
        for label in mr.KIT_MAY_CLICK:
            self.assertIsNone(mr.click_refusal(label), label)
        # anything else is refused too, not only the known owner buttons
        for label in ("Back to this computer", "Delete", "Screen of lenovo", ""):
            self.assertIsNotNone(mr.click_refusal(label), label)

    def test_a_refused_click_reaches_no_device(self):
        calls = []

        class Dev:
            name = "x"

            def click(self, label):
                calls.append(label)

        run = mr.Run.__new__(mr.Run)
        with self.assertRaises(devui.Refused):
            mr.Run.kit_click(run, Dev(), "Allow")
        self.assertEqual(calls, [])
        mr.Run.kit_click(run, Dev(), "Machines")
        self.assertEqual(calls, ["Machines"])


class Reading(unittest.TestCase):
    def test_buttons_and_lines_are_found_by_pattern(self):
        s = st(buttons=("Show lenovo", "Try again"), lines=("lenovo is not answering (nothing for 7 seconds)",))
        self.assertEqual(mr.find_button(s, r"^Show ").label, "Show lenovo")
        self.assertIsNone(mr.find_button(s, r"^Screen of "))
        self.assertTrue(mr.saw(s, r"not answering"))
        self.assertFalse(mr.saw(None, r"anything"))
        self.assertFalse(mr.has_button(None, "Allow"))

    def test_the_canary_scan_names_the_log_that_holds_it_and_refuses_a_short_string(self):
        logs = [("master", "a line\nanother"), ("host", "typed zq7-machines-123 here")]
        self.assertEqual(mr.scan_for("zq7-machines-123", logs), ["host"])
        self.assertEqual(mr.scan_for("zq7-machines-999", logs), [])
        with self.assertRaises(ValueError):
            mr.scan_for("abc", logs)

    def test_the_image_line_is_read_from_dev_info(self):
        self.assertEqual(mr.image_number("name: mini\nversion: 0.1.0-alpha.14 (1206a)\ncpu: 6"), "version: 0.1.0-alpha.14 (1206a)")
        self.assertEqual(mr.image_number("nothing here"), "")


class Plan(unittest.TestCase):
    def test_the_checklist_has_the_eight_steps_of_the_plan_and_every_step_has_a_part_for_the_person(self):
        self.assertEqual([s[0] for s in mr.STEPS], list(range(1, 9)))
        for n, title, kit, person, expect in mr.STEPS:
            self.assertTrue(title and kit and person, n)
        text = mr.plan_text("macmini-disk", "lenovo-ssd")
        for want in ("Step 1.", "Step 8.", "Control + Alt + Home", "Control + Alt + S", "network cable", "AT THE HOST", "never presses"):
            self.assertIn(want, text)
        self.assertNotIn("<host>", text)

    def test_steps_are_parsed_and_a_step_that_does_not_exist_is_refused(self):
        self.assertEqual(mr.parse_steps("1-3,6"), [1, 2, 3, 6])
        self.assertEqual(mr.parse_steps("4"), [4])
        with self.assertRaises(ValueError):
            mr.parse_steps("0-2")
        with self.assertRaises(ValueError):
            mr.parse_steps("9")

    def test_without_go_nothing_is_sent_and_the_checklist_is_printed(self):
        made = []
        real = mr.Run
        mr.Run = lambda *a, **k: made.append(a)
        try:
            out = io.StringIO()
            with redirect_stdout(out):
                rc = mr.main(["--master", "a", "--host", "b"])
        finally:
            mr.Run = real
        self.assertEqual(rc, 0)
        self.assertEqual(made, [], "no device object is even made without --go")
        self.assertIn("Nothing was sent to any device", out.getvalue())
        with redirect_stdout(io.StringIO()):
            self.assertEqual(mr.main(["--master", "a", "--host", "a"]), 2)


if __name__ == "__main__":
    unittest.main()
