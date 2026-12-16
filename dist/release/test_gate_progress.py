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



SECTION = """\
failures:

---- net::binds stdout ----

thread 'net::binds' panicked at src/net.rs:10:5:
called `Result::unwrap()` on an `Err` value: Os { code: 98, kind: AddrInUse, message: "Address already in use" }

---- store::writes stdout ----
called `Result::unwrap()` on an `Err` value: Os { code: 28, kind: StorageFull, message: "No space left on device" }

---- sock::opens stdout ----
thread 'sock::opens' panicked: path must be shorter than SUN_LEN

---- wait::page stdout ----
thread 'wait::page' panicked: the page did not answer: timed out after 30s

---- math::adds stdout ----
assertion `left == right` failed
  left: 3
 right: 4

failures:
    net::binds
    store::writes
"""


class FailureClass(unittest.TestCase):
    """docs/development/GATE-STABILITY.md: a failure of the machine (disk full, socket path too long, port taken, a timeout under load) is told from a failure of the code."""

    def test_the_text_of_a_failure_names_its_class(self):
        self.assertEqual(gp.classify('Os { code: 28, kind: StorageFull, message: "No space left on device" }'), "ENOSPC")
        self.assertEqual(gp.classify("Storage(\"No space left on device (os error 28)\")"), "ENOSPC")
        self.assertEqual(gp.classify("path must be shorter than SUN_LEN"), "SUN_LEN")
        self.assertEqual(gp.classify("Address already in use (os error 98)"), "ADDR_IN_USE")
        self.assertEqual(gp.classify("Too many open files (os error 24)"), "FD_LIMIT")
        self.assertEqual(gp.classify("the page did not answer: timed out after 30s"), "TIMEOUT")
        self.assertEqual(gp.classify("deadline has elapsed"), "TIMEOUT")
        self.assertIsNone(gp.classify("assertion `left == right` failed\n  left: 3\n right: 4"))
        self.assertIsNone(gp.classify(""))

    def test_disk_full_wins_over_what_it_caused(self):
        self.assertEqual(gp.classify("timed out waiting for the file\nNo space left on device (os error 28)"), "ENOSPC")

    def test_each_failed_test_of_a_log_gets_its_class_from_its_own_section(self):
        got = gp.classify_log(SECTION.splitlines(), ["net::binds", "store::writes", "sock::opens", "wait::page", "math::adds", "not::there"])
        self.assertEqual(got, {"net::binds": "ENVIRONMENT ADDR_IN_USE", "store::writes": "ENVIRONMENT ENOSPC", "sock::opens": "ENVIRONMENT SUN_LEN",
                               "wait::page": "ENVIRONMENT TIMEOUT", "math::adds": "CODE", "not::there": "CODE"})

    def test_a_test_that_also_failed_alone_is_not_excused_by_a_timeout(self):
        # alone there is no load: a timeout is then the code's (or the test's) own; the hard machine limits still count
        got = gp.classify_log(SECTION.splitlines(), ["wait::page", "sock::opens"], alone=True)
        self.assertEqual(got, {"wait::page": "CODE", "sock::opens": "ENVIRONMENT SUN_LEN"})
        self.assertIsNone(gp.classify("the_bridge_config_has_a_long_call_timeout: assertion failed"), "the word timeout in a name or a message is not a timeout")

    def test_the_classify_command_takes_alone(self):
        with tempfile.TemporaryDirectory() as d:
            log = os.path.join(d, "rerun.log")
            open(log, "w").write(SECTION)
            r = subprocess.run([sys.executable, TOOL, "--dir", d, "--alone", "--classify", log, "wait::page"], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.stdout, "wait::page\tCODE\n", r.stderr)

    def test_a_stopped_run_does_not_wait_for_a_writer_that_never_ends(self):
        with tempfile.TemporaryDirectory() as d:
            fifo = os.path.join(d, "in")
            os.mkfifo(fifo)
            # no --kill-group-file: the writer lives on and keeps the pipe open; the tool must still end, after --stop-grace seconds
            child = subprocess.Popen(["bash", "-c", f"exec >{fifo}; for i in 1 2 3; do echo 'No space left on device (os error 28)'; done; sleep 600"], start_new_session=True)
            self.addCleanup(lambda: child.poll() is None and os.killpg(child.pid, 9))
            r = subprocess.run([sys.executable, TOOL, "--layer", "core", "--dir", d, "--every", "0.05", "--input", fifo, "--stop-on-enospc", "--stop-grace", "0.3"], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 28, r.stderr)
            self.assertIn("STOPPED: ENVIRONMENT", open(os.path.join(d, "PROGRESS.txt")).read())

    def test_the_classify_command_prints_one_line_per_name(self):
        with tempfile.TemporaryDirectory() as d:
            log = os.path.join(d, "rerun.log")
            open(log, "w").write(SECTION)
            r = subprocess.run([sys.executable, TOOL, "--dir", d, "--classify", log, "sock::opens", "math::adds"], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout, "sock::opens\tENVIRONMENT SUN_LEN\nmath::adds\tCODE\n")


class FailedNamesAtOnce(unittest.TestCase):
    """The names of failed tests were only in RESULT.txt, hours later: the progress line and a file name them when libtest prints FAILED."""

    def test_the_bar_names_the_failed_tests(self):
        p = gp.Progress("core", total=10, start=0)
        p.feed("     Running unittests src/lib.rs (target/debug/deps/iyakki_agent-0123456789abcdef)", 0)
        p.feed("test a::one ... FAILED", 1)
        p.feed("test b::two ... FAILED", 2)
        self.assertIn("FAILED SO FAR: 2 (a::one, b::two)", p.bar(3))

    def test_a_long_list_shows_the_newest_three_and_says_where_the_rest_is(self):
        p = gp.Progress("core", total=10, start=0)
        for i in range(7):
            p.feed(f"test m::t{i} ... FAILED", i)
        self.assertIn("FAILED SO FAR: 7 (newest: m::t4, m::t5, m::t6; all in core.failed-so-far.txt)", p.bar(9))

    def test_the_file_of_failed_names_is_written_when_the_line_arrives_with_the_program(self):
        with tempfile.TemporaryDirectory() as d:
            text = "     Running tests/x.rs (target/debug/deps/x-0123456789abcdef)\ntest a::one ... FAILED\ntest a::two ... ok\n"
            r = subprocess.run([sys.executable, TOOL, "--layer", "core", "--dir", d, "--every", "600"], input=text, capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(open(os.path.join(d, "core.failed-so-far.txt")).read(), "a::one\t(x)\n")

    def test_a_run_with_no_failure_leaves_an_empty_file_not_an_old_one(self):
        with tempfile.TemporaryDirectory() as d:
            open(os.path.join(d, "core.failed-so-far.txt"), "w").write("old::name\t(x)\n")
            subprocess.run([sys.executable, TOOL, "--layer", "core", "--dir", d, "--every", "600"], input="test a ... ok\n", capture_output=True, text=True, timeout=60)
            self.assertEqual(open(os.path.join(d, "core.failed-so-far.txt")).read(), "")


class DiskFullStopsEarly(unittest.TestCase):
    """2026-12-15: the build volume filled mid-gate and the layer ran on for half an hour, failing test after test. Now the run stops with an environment verdict."""

    def test_a_watched_folder_under_the_floor_is_disk_full(self):
        w = gp.EnvWatch(["/build", "/tmp"], min_free_gb=2, free=lambda p: {"/build": 1.5, "/tmp": 40}[p])
        self.assertEqual(w.check(), "ENOSPC: /build has 1.5 GB free (under 2 GB)")

    def test_room_everywhere_and_no_message_is_fine(self):
        w = gp.EnvWatch(["/build"], min_free_gb=2, free=lambda p: 80)
        self.assertIsNone(w.check())

    def test_a_disk_full_message_counts_when_a_watched_folder_is_nearly_full_or_none_is_watched(self):
        w = gp.EnvWatch(["/build"], min_free_gb=2, free=lambda p: 6)
        w.feed("called `Result::unwrap()` on an `Err` value: \"No space left on device (os error 28)\"")
        self.assertIn("ENOSPC: the tests print `No space left on device`", w.check())
        roomy = gp.EnvWatch(["/build"], min_free_gb=2, free=lambda p: 300)
        roomy.feed("No space left on device (os error 28)")
        self.assertIsNone(roomy.check(), "a test ABOUT a full disk prints the words on a roomy machine: no stop")
        blind = gp.EnvWatch([], min_free_gb=2, free=lambda p: 300)
        for _ in range(3):
            blind.feed("No space left on device (os error 28)")
        self.assertIn("ENOSPC", blind.check())

    def test_the_command_line_stops_the_process_group_writes_the_verdict_and_exits_28(self):
        with tempfile.TemporaryDirectory() as d:
            fifo = os.path.join(d, "in")
            os.mkfifo(fifo)
            # the "cargo": its own process group, prints a disk-full failure, then would run for ten minutes
            child = subprocess.Popen(["bash", "-c", f"exec >{fifo}; echo 'test a::one ... FAILED'; echo 'No space left on device (os error 28)'; echo 'No space left on device (os error 28)'; echo 'No space left on device (os error 28)'; sleep 600"], start_new_session=True)
            self.addCleanup(lambda: child.poll() is None and os.killpg(child.pid, 9))
            pidfile = os.path.join(d, "pgid")
            open(pidfile, "w").write(str(child.pid))
            r = subprocess.run([sys.executable, TOOL, "--layer", "core", "--dir", d, "--every", "0.05", "--input", fifo, "--stop-on-enospc", "--kill-group-file", pidfile],
                               capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 28, r.stderr)
            self.assertEqual(child.wait(timeout=20), -15, "the group got SIGTERM")
            env = open(os.path.join(d, "ENVIRONMENT.txt")).read()
            self.assertIn("ENOSPC", env)
            self.assertIn("a::one", env, "the tests that had failed by then are named")
            self.assertIn("STOPPED: ENVIRONMENT (ENOSPC", open(os.path.join(d, "PROGRESS.txt")).read())

    def test_without_the_option_nothing_is_stopped(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run([sys.executable, TOOL, "--layer", "core", "--dir", d, "--every", "0.05"], input="No space left on device (os error 28)\n" * 5, capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0)
            self.assertFalse(os.path.exists(os.path.join(d, "ENVIRONMENT.txt")))


if __name__ == "__main__":
    unittest.main()
