#!/usr/bin/env python3
"""Tests of gate-progress.py (F-REL-gate-progress): the bar, the totals, the stall alarm, and the command line over a fake cargo output."""
import importlib.util, json, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "gate-progress.py")
spec = importlib.util.spec_from_file_location("gate_progress", TOOL)
gp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gp)

FAKE = """\
   Compiling iyakki-agent v0.1.0
     Running unittests src/lib.rs (target/debug/deps/iyakki_agent-0123456789abcdef)
running 2 tests
test a::one ... ok
test a::two ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/render_measure.rs (target/debug/deps/render_measure-fedcba9876543210)
running 1 test
test a_change_of_level has been running for over 60 seconds
test a_change_of_level ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 70.00s
"""


class Bar(unittest.TestCase):
    def test_program_names(self):
        self.assertEqual(gp.program_name("crates/iyakki-remote/tests/render_measure.rs", "target/debug/deps/render_measure-0123456789abcdef"), "iyakki-remote render_measure")
        self.assertEqual(gp.program_name("crates/iyakki-agent/src/lib.rs", None), "iyakki-agent")
        self.assertEqual(gp.program_name("src/lib.rs", "target/debug/deps/iyakki_agent-0123456789abcdef"), "iyakki-agent")

    def test_bar_shows_percent_count_elapsed_eta_and_the_program_now(self):
        p = gp.Progress("core", total=660, start=0)
        p.done = 412
        p.prog, p.prog_start = "iyakki-remote render_measure", 7800 - 14 * 60
        line = p.bar(7800)
        self.assertEqual(line, "core [██████░░░░] 62%  412/660 test programs  elapsed 2h10  about 1h18 left  now: iyakki-remote render_measure (14 min)")

    def test_without_a_total_there_is_no_percent(self):
        p = gp.Progress("apps", total=0, start=0)
        self.assertIn("?%", p.bar(60))

    def test_feed_counts_finished_programs_and_tracks_the_running_one(self):
        p = gp.Progress("core", total=2, start=0)
        t = 0
        for line in FAKE.splitlines():
            t += 1
            p.feed(line, t)
            if "Running tests/render_measure" in line:
                self.assertEqual(p.done, 1)
                self.assertEqual(p.prog, "render_measure")
        self.assertEqual(p.done, 2)
        self.assertIn("100%", p.bar(t, final=True))

    def test_stall_after_20_minutes_without_a_result_names_the_slow_tests_and_kills_nothing(self):
        p = gp.Progress("core", total=9, stall_secs=1200, start=0)
        p.feed("     Running tests/x.rs (target/debug/deps/x-0123456789abcdef)", 0)
        p.feed("test slow::one has been running for over 60 seconds", 61)
        self.assertIsNone(p.stall(1199))
        s = p.stall(1200)
        self.assertTrue(s.startswith("STALL: x (no test result for 20 min)"), s)
        self.assertIn("slow::one", s)
        p.feed("test slow::one ... ok", 1300)
        self.assertIsNone(p.stall(1301), "a new result ends the stall")

    def test_count_json_counts_test_executables_once(self):
        art = lambda exe, test: json.dumps({"reason": "compiler-artifact", "executable": exe, "profile": {"test": test}})
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            f.write("\n".join([art("/t/a", True), art("/t/a", True), art("/t/b", True), art(None, True), art("/t/lib", False), "not json", json.dumps({"reason": "build-finished"})]) + "\n")
        try:
            self.assertEqual(gp.count_json(open(f.name)), 2)
        finally:
            os.unlink(f.name)


class CommandLine(unittest.TestCase):
    def run_tool(self, d, layer, text, *extra):
        return subprocess.run([sys.executable, TOOL, "--layer", layer, "--dir", d, "--total", "2", "--log", os.path.join(d, f"{layer}.progress.log"),
                               "--log", os.path.join(d, f"{layer}.test.log"), "--every", "0.05", *extra], input=text, capture_output=True, text=True, timeout=60)

    def test_fake_cargo_output_gives_logs_and_a_progress_file_with_one_line_per_layer(self):
        with tempfile.TemporaryDirectory() as d:
            r = self.run_tool(d, "core", FAKE)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(open(os.path.join(d, "core.progress.log")).read(), FAKE, "every line reaches the log")
            self.assertEqual(open(os.path.join(d, "core.test.log")).read(), FAKE)
            self.run_tool(d, "apps", FAKE)
            lines = open(os.path.join(d, "PROGRESS.txt")).read().splitlines()
            self.assertEqual([l.split()[0] for l in lines], ["apps", "core"])
            self.assertIn("[██████████] 100%  2/2 test programs", lines[0])
            self.assertIn("finished", lines[0])
            self.assertIn("2/2 test programs", r.stderr, "a plain line is printed when stderr is not a terminal")
            self.assertNotIn("\r", r.stderr)

    def test_stall_is_written_to_progress_and_log_once_and_the_tool_stays_alive_until_input_ends(self):
        with tempfile.TemporaryDirectory() as d:
            text = "     Running tests/x.rs (target/debug/deps/x-0123456789abcdef)\ntest slow::one has been running for over 60 seconds\n"
            r = self.run_tool(d, "core", text, "--stall-minutes", "0")
            self.assertEqual(r.returncode, 0)
            log = open(os.path.join(d, "core.progress.log")).read()
            self.assertEqual(log.count("STALL: x"), 1, log)
            self.assertIn("slow::one", log)

    def test_stall_line_is_in_progress_txt_while_the_program_runs(self):
        with tempfile.TemporaryDirectory() as d:
            p = gp.Progress("core", 3, 0, start=0)
            p.feed("     Running tests/x.rs (target/debug/deps/x-0123456789abcdef)", 0)
            p.feed("test slow::one has been running for over 60 seconds", 1)
            gp.write_status(d, p, 5)
            body = open(os.path.join(d, "PROGRESS.txt")).read()
            self.assertIn("\nSTALL: x", body)
            self.assertIn("slow::one", body)


class InsideAProgram(unittest.TestCase):
    """The owner's complaint 2026-12-13: one huge program sat at 60% for 20 minutes. Tests finished inside the running program move the numbers."""

    def feed_tests(self, p, n, t0=0):
        p.feed("     Running unittests src/lib.rs (target/debug/deps/iyakki_shell-0123456789abcdef)", t0)
        for i in range(n):
            p.feed(f"test m::t{i} ... {'ok' if i % 3 else 'ignored'}", t0 + 1 + i)
        p.feed("test m::bad ... FAILED", t0 + 1 + n)

    def test_the_running_program_shows_its_finished_tests(self):
        p = gp.Progress("apps", total=100, start=0)
        p.done = 60
        self.feed_tests(p, 3119)
        self.assertEqual(p.tests_in_program, 3120)
        self.assertIn("now: iyakki-shell (14 min, 3120 tests done)", p.bar(14 * 60))

    def test_the_counter_starts_again_in_the_next_program(self):
        p = gp.Progress("apps", total=100, start=0)
        self.feed_tests(p, 5)
        p.feed("test result: ok. 6 passed", 100)
        self.assertEqual(p.counts, {"iyakki-shell": 6})
        p.feed("     Running tests/x.rs (target/debug/deps/x-0123456789abcdef)", 101)
        self.assertEqual(p.tests_in_program, 0)

    def test_without_a_known_total_no_fraction_is_invented(self):
        p = gp.Progress("apps", total=100, start=0)
        p.done = 60
        self.feed_tests(p, 100)
        self.assertIn("] 60%  60/100 test programs", p.bar(200))
        self.assertNotIn("60.", p.bar(200))

    def test_with_the_last_runs_total_the_percent_has_a_decimal_and_moves(self):
        p = gp.Progress("apps", total=100, start=0, expected={"iyakki-shell": 5000})
        p.done = 60
        self.feed_tests(p, 3999)          # 4000 results counting the failed line
        self.assertIn("60.8%", p.bar(5000))
        p2 = gp.Progress("apps", total=100, start=0, expected={"iyakki-shell": 5000})
        p2.done = 60
        self.feed_tests(p2, 999)
        self.assertIn("60.2%", p2.bar(5000))

    def test_the_fraction_never_passes_the_next_program(self):
        p = gp.Progress("apps", total=100, start=0, expected={"iyakki-shell": 100})
        p.done = 60
        self.feed_tests(p, 500)
        self.assertIn("61.0%", p.bar(900))

    def test_a_program_not_in_the_file_gets_no_fraction(self):
        p = gp.Progress("apps", total=100, start=0, expected={"other": 100})
        p.done = 60
        self.feed_tests(p, 50)
        self.assertNotIn("60.", p.bar(100))

    def test_final_bar_is_still_100(self):
        p = gp.Progress("apps", total=2, start=0, expected={"iyakki-shell": 10})
        p.done = 2
        self.assertIn("100%", p.bar(5, final=True))

    def test_counts_file_is_read_and_written_by_the_command_line(self):
        with tempfile.TemporaryDirectory() as d:
            tf = os.path.join(d, "apps.tests.json")
            json.dump({"old": 7}, open(tf, "w"))
            CommandLine.run_tool(self, d, "apps", FAKE, "--tests-file", tf)
            got = json.load(open(tf))
            self.assertEqual(got, {"old": 7, "iyakki-agent": 2, "render_measure": 1})

    def test_a_broken_counts_file_is_ignored(self):
        self.assertEqual(gp.load_counts("/nonexistent/x.json"), {})
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            f.write("{not json")
        try:
            self.assertEqual(gp.load_counts(f.name), {})
        finally:
            os.unlink(f.name)


if __name__ == "__main__":
    unittest.main()
