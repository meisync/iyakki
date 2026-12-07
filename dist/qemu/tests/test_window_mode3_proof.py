"""window_mode3_proof.py (F-SDK-9969, the host half of the mode-3 QEMU check) must judge a run of the `iyakki-connect window` page: the key was sent,
the guest says it received it, the UI program was killed, and the window said in words that the session ended. Fake driver and fake guest commands only."""
import json
import os
import stat
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import window_mode3_proof as W  # noqa: E402

GOOD = {"ok": True, "canvas": {"w": 1280, "h": 744, "colours": 1142}, "key_sent": True, "ended": True, "ended_text": "The session ended | Press Try again to sign in"}


class Judge(unittest.TestCase):
    def test_a_good_run_passes_every_clause(self):
        r = W.judge(GOOD, guest_saw_key=True, killed=True)
        self.assertEqual([c["status"] for c in r["clauses"]], ["PASS"] * 4, r)
        self.assertTrue(r["pass"])

    def test_a_blank_canvas_fails_the_picture_clause(self):
        r = W.judge(dict(GOOD, canvas={"w": 1280, "h": 744, "colours": 2}), True, True)
        self.assertFalse(r["pass"])
        self.assertEqual(r["clauses"][0]["status"], "FAIL")

    def test_a_key_the_guest_did_not_see_fails_even_when_the_page_sent_it(self):
        r = W.judge(GOOD, guest_saw_key=False, killed=True)
        self.assertFalse(r["pass"])
        self.assertEqual({c["name"]: c["status"] for c in r["clauses"]}["key reached the guest"], "FAIL")

    def test_no_key_sent_means_the_guest_answer_is_not_even_looked_at(self):
        r = W.judge(dict(GOOD, key_sent=False), guest_saw_key=True, killed=True)
        self.assertFalse(r["pass"])

    def test_a_window_that_never_ended_or_ended_without_words_fails(self):
        self.assertFalse(W.judge(dict(GOOD, ended=False), True, True)["pass"])
        self.assertFalse(W.judge(dict(GOOD, ended_text=" | "), True, True)["pass"])
        self.assertFalse(W.judge(dict(GOOD, ended_text="error 0x2"), True, True)["pass"])

    def test_a_program_that_was_not_killed_cannot_pass_the_ended_clause(self):
        r = W.judge(GOOD, True, killed=False)
        self.assertFalse(r["pass"])
        self.assertIn("not killed", json.dumps(r))

    def test_a_key_that_signs_the_person_out_is_refused(self):
        for bad in ("q", "Q", "e", "1x", "", "-", "é"):
            self.assertIsNotNone(W.key_problem(bad), bad)
        self.assertIsNone(W.key_problem("x"))
        self.assertIsNone(W.key_problem("7"))


def script(d, name, body):
    p = os.path.join(d, name)
    open(p, "w").write("#!/bin/sh\n" + body)
    os.chmod(p, os.stat(p).st_mode | stat.S_IXUSR)
    return p


class Run(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="m3test")
        self.out = os.path.join(self.d, "out")

    def facts_driver(self, facts, code=0):
        return script(self.d, "driver", f"mkdir -p \"$2\"\necho '{json.dumps(facts)}' > \"$2/window-facts.json\"\necho '{json.dumps(facts)}'\nexit {code}\n")

    def args(self, driver, kill, check, extra=()):
        return ["--cdp-port", "9222", "--out", self.out, "--user", "scratch", "--password-file", self._pw(), "--name", "m3", "--driver", driver,
                "--kill-cmd", kill, "--guest-check-cmd", check, "--kill-after", "0", "--end-ms", "1000", *extra]

    def _pw(self):
        p = os.path.join(self.d, "pw")
        open(p, "w").write("scratch-pw\n")
        os.chmod(p, 0o600)
        return p

    def test_the_whole_run_passes_with_a_good_driver_and_a_guest_that_saw_the_key(self):
        code = W.main(self.args(self.facts_driver(GOOD), "true", "true"))
        self.assertEqual(code, 0)
        res = json.load(open(os.path.join(self.out, "mode3-result.json")))
        self.assertTrue(res["pass"])

    def test_a_guest_check_that_fails_fails_the_run(self):
        self.assertEqual(W.main(self.args(self.facts_driver(GOOD), "true", "false")), 1)

    def test_a_kill_command_that_fails_fails_the_run(self):
        self.assertEqual(W.main(self.args(self.facts_driver(GOOD), "false", "true")), 1)
        res = json.load(open(os.path.join(self.out, "mode3-result.json")))
        self.assertIn("not killed", json.dumps(res))

    def test_a_driver_that_prints_no_facts_is_a_failure_in_words(self):
        d = script(self.d, "driver2", "echo nothing useful\nexit 1\n")
        self.assertEqual(W.main(self.args(d, "true", "true")), 1)
        res = json.load(open(os.path.join(self.out, "mode3-result.json")))
        self.assertFalse(res["pass"])
        self.assertIn("no facts", json.dumps(res))

    def test_the_password_never_reaches_the_result_or_the_command_line_shown(self):
        W.main(self.args(self.facts_driver(GOOD), "true", "true"))
        text = open(os.path.join(self.out, "mode3-result.json")).read()
        self.assertNotIn("scratch-pw", text)

    def test_a_password_file_that_others_can_read_is_refused_before_anything_runs(self):
        marker = os.path.join(self.d, "ran")
        argv = self.args(self.facts_driver(GOOD), f"touch {marker}", "true")
        os.chmod(argv[argv.index("--password-file") + 1], 0o644)
        code = W.main(argv)
        self.assertEqual(code, 2)
        self.assertFalse(os.path.exists(marker))

    def test_a_bad_key_is_a_usage_error(self):
        self.assertEqual(W.main(self.args(self.facts_driver(GOOD), "true", "true", ["--key", "q"])), 2)


if __name__ == "__main__":
    unittest.main()
