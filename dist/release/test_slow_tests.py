#!/usr/bin/env python3
"""Tests of the slow/hanging-test bucket (F-REL-slow-bucket): the list file parser, the skip-argument builder, the log parser of
find-slow-tests.py, the result classifier (a timeout is `hung`, not `failed`) and slow-layer.sh run over a fake cargo. Nothing real is built."""
import importlib.util, os, stat, subprocess, sys, tempfile, textwrap, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
def load(name, file):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, file)); m = importlib.util.module_from_spec(spec)
    sys.modules[name] = m; spec.loader.exec_module(m); return m
st = load("slow_tests", "slow_tests.py")
fs = load("find_slow_tests", "find-slow-tests.py")

LIST = """\
# comment line
iyakki-apps::shell::saver_tests::never_and_do_nothing | slow: 60+ s in the apps layer, run 2026-12-14 | 2026-12-14

iyakki-ide-model::browser_loads_a_page | hangs without network | 2026-12-13
"""

class Parser(unittest.TestCase):
    def test_entries_have_package_test_reason_and_date(self):
        e = st.parse_entries(LIST)
        self.assertEqual([(x.package, x.test, x.date) for x in e],
                         [("iyakki-apps", "shell::saver_tests::never_and_do_nothing", "2026-12-14"), ("iyakki-ide-model", "browser_loads_a_page", "2026-12-13")])
        self.assertIn("60+ s", e[0].reason)

    def test_a_line_without_package_reason_or_date_is_refused_with_its_line_number(self):
        for bad in ("just_a_name | why | 2026-12-14", "p::t | | 2026-12-14", "p::t | why", "p::t | why | 14.12.2026"):
            with self.assertRaises(ValueError) as c: st.parse_entries("# x\n" + bad + "\n")
            self.assertIn("line 2", str(c.exception))

    def test_a_duplicate_is_refused(self):
        with self.assertRaises(ValueError): st.parse_entries("p::t | a | 2026-12-14\np::t | b | 2026-12-14\n")

    def test_the_shipped_file_parses(self):
        path = os.path.join(HERE, "slow-tests.txt")
        self.assertTrue(os.path.exists(path)); st.parse_entries(open(path).read())

class SkipArgs(unittest.TestCase):
    def test_every_entry_becomes_an_exact_skip(self):
        e = st.parse_entries(LIST)
        self.assertEqual(st.skip_args(e), ["--exact", "--skip", "shell::saver_tests::never_and_do_nothing", "--skip", "browser_loads_a_page"])

    def test_only_the_packages_of_the_layer_are_skipped(self):
        e = st.parse_entries(LIST)
        self.assertEqual(st.skip_args(e, {"iyakki-apps"}), ["--exact", "--skip", "shell::saver_tests::never_and_do_nothing"])
        self.assertEqual(st.skip_args(e, set()), [])
        self.assertEqual(st.skip_args([]), [])

    def test_the_slow_layer_takes_the_same_entries_by_layer(self):
        e = st.parse_entries(LIST)
        self.assertEqual([x.package for x in st.for_packages(e, {"iyakki-ide-model"})], ["iyakki-ide-model"])

class Classify(unittest.TestCase):
    def test_a_timeout_is_hung_not_failed(self):
        self.assertEqual(st.classify(0, 1), "ok")
        self.assertEqual(st.classify(124, 0), "hung")
        self.assertEqual(st.classify(137, 0), "hung")
        self.assertEqual(st.classify(101, 0), "failed")
        self.assertEqual(st.classify(1, 0), "failed")

    def test_a_pass_that_ran_nothing_is_stale(self):
        self.assertEqual(st.classify(0, 0), "stale")

class Report(unittest.TestCase):
    ROWS = "ok\tp::a\t12\nhung\tp::b\t600\nfailed\tp::c\t3\nstale\tp::d\t1\n"
    def test_counts_and_lines(self):
        r = st.report(st.parse_results(self.ROWS), blocks=False)
        self.assertEqual(r.counts, {"ok": 1, "failed": 1, "hung": 1, "stale": 1})
        self.assertEqual(r.fails, [])
        self.assertTrue(any("hung" in n and "p::b" in n for n in r.notes))
        self.assertIn("does not block", r.notes[0])

    def test_with_slow_blocks_failed_hung_and_stale_become_failures(self):
        r = st.report(st.parse_results(self.ROWS), blocks=True)
        self.assertEqual(sorted(r.fails), ["slow: p::b (hung: hard timeout)", "slow: p::c", "slow: p::d (stale: ran no test)"])

    def test_an_all_ok_bucket_has_no_failures_either_way(self):
        rows = st.parse_results("ok\tp::a\t1\n")
        self.assertEqual(st.report(rows, blocks=True).fails, [])

class FindSlow(unittest.TestCase):
    LOG = textwrap.dedent("""\
        test-layer apps: testing
             Running unittests src/lib.rs (target/debug/deps/iyakki_app_calendar-0123456789abcdef)
        running 2 tests
        test a::fast ... ok
        test month_view_stops has been running for over 60 seconds
        test month_view_stops ... ok
             Running tests/wasm32_guest.rs (target/debug/deps/wasm32_guest-0123456789abcdef)
        test chat_tile has been running for over 120 seconds
        test chat_tile ... ok
        test fast_one ... ok <0.5s>
        test slow_reported ... ok <75.250s>
        """)
    def test_hits_come_from_running_lines_and_report_time(self):
        h = {x.name: x for x in fs.parse_log(self.LOG)}
        self.assertEqual(sorted(h), ["chat_tile", "month_view_stops", "slow_reported"])
        self.assertEqual(h["month_view_stops"].seconds, 60); self.assertEqual(h["chat_tile"].seconds, 120)
        self.assertAlmostEqual(h["slow_reported"].seconds, 75.25)
        self.assertEqual(h["month_view_stops"].binary, "iyakki-app-calendar")
        self.assertEqual(h["chat_tile"].binary, "tests/wasm32_guest.rs")

    def test_the_threshold_filters(self):
        self.assertEqual([x.name for x in fs.select(fs.parse_log(self.LOG), 100)], ["chat_tile"])

    def test_the_same_test_in_several_logs_is_counted_once_per_log(self):
        agg = fs.aggregate([fs.parse_log(self.LOG), fs.parse_log(self.LOG)])
        self.assertEqual(agg["chat_tile"]["logs"], 2); self.assertEqual(agg["chat_tile"]["max"], 120)

    def test_entries_are_proposed_in_the_file_format_and_package_is_resolved_from_the_source(self):
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "crates", "iyakki-app-x", "tests"))
            open(os.path.join(d, "crates", "iyakki-app-x", "Cargo.toml"), "w").write('[package]\nname = "iyakki-app-x"\n')
            open(os.path.join(d, "crates", "iyakki-app-x", "tests", "t.rs"), "w").write("#[test]\nfn chat_tile() {}\n")
            lines = fs.propose(fs.aggregate([fs.parse_log(self.LOG)]), d, "2026-12-14")
        self.assertTrue(any(l.startswith("iyakki-app-x::chat_tile | ") and l.endswith(" | 2026-12-14") for l in lines), lines)
        self.assertTrue(any(l.startswith("# unresolved package: month_view_stops") for l in lines), lines)

class SlowLayerScript(unittest.TestCase):
    def run_layer(self, cargo_body, entries, extra=()):
        with tempfile.TemporaryDirectory() as w:
            os.makedirs(w + "/bin"); os.makedirs(w + "/out")
            c = w + "/bin/cargo"; open(c, "w").write("#!/usr/bin/env bash\n" + cargo_body); os.chmod(c, 0o755)
            f = w + "/slow.txt"; open(f, "w").write(entries)
            env = dict(os.environ, PATH=w + "/bin:" + os.environ["PATH"])
            p = subprocess.run(["bash", os.path.join(HERE, "slow-layer.sh"), w + "/out", "--file", f, "--timeout", "2", *extra],
                               capture_output=True, text=True, env=env, timeout=60)
            res = open(w + "/out/slow-result.tsv").read() if os.path.exists(w + "/out/slow-result.tsv") else ""
            prog = open(w + "/out/.progress-slow.line").read() if os.path.exists(w + "/out/.progress-slow.line") else ""
            self.progress_txt = open(w + "/out/PROGRESS.txt").read() if os.path.exists(w + "/out/PROGRESS.txt") else ""
            return p, res, prog

    BODY = textwrap.dedent("""\
        case "$*" in *--no-run*) exit 0 ;; esac
        case "$*" in
          *hangs*) sleep 30 ;;
          *breaks*) echo "test breaks ... FAILED"; exit 101 ;;
          *gone*) echo "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out"; exit 0 ;;
          *) echo "test result: ok. 1 passed; 0 failed"; exit 0 ;;
        esac
        """)
    ENT = ("p::fine | r | 2026-12-14\np::hangs | r | 2026-12-14\np::breaks | r | 2026-12-14\np::gone | r | 2026-12-14\n")

    def test_each_entry_gets_its_own_status_and_a_timeout_is_hung(self):
        p, res, prog = self.run_layer(self.BODY, self.ENT)
        rows = {l.split("\t")[1]: l.split("\t")[0] for l in res.splitlines()}
        self.assertEqual(rows, {"p::fine": "ok", "p::hangs": "hung", "p::breaks": "failed", "p::gone": "stale"})
        self.assertIn("slow", prog); self.assertIn("1 hung", prog)

    def test_progress_txt_gets_the_slow_line_next_to_the_layer_lines(self):
        self.run_layer(self.BODY, self.ENT)
        self.assertIn("slow  4/4 listed tests", self.progress_txt); self.assertIn("1 hung", self.progress_txt)

    def test_the_script_itself_exits_zero_the_verdict_is_the_callers(self):
        p, _, _ = self.run_layer(self.BODY, self.ENT); self.assertEqual(p.returncode, 0, p.stderr)

    def test_an_empty_list_runs_nothing_and_says_so(self):
        p, res, _ = self.run_layer("exit 99\n", "# none\n"); self.assertEqual(p.returncode, 0); self.assertEqual(res, ""); self.assertIn("no slow tests listed", p.stdout)

    def test_the_command_is_exact_single_threaded_and_per_package(self):
        with tempfile.TemporaryDirectory() as w:
            log = w + "/calls"
            body = f'echo "$*" >> {log}\ncase "$*" in *--no-run*) exit 0 ;; esac\necho "test result: ok. 1 passed"\n'
            self.run_layer(body, "p::fine | r | 2026-12-14\n")
            calls = open(log).read()
        self.assertIn("-p p", calls); self.assertIn("--exact fine", calls); self.assertIn("--test-threads 1", calls)

class RerunWiring(unittest.TestCase):
    def run_rerun(self, **env):
        with tempfile.TemporaryDirectory() as w:
            os.makedirs(w + "/bin")
            open(w + "/bin/cargo", "w").write('#!/usr/bin/env bash\necho "$*" >> %s/calls\ncase "$*" in *--no-run*) exit 0 ;; esac\necho "test result: ok. 1 passed"\n' % w)
            os.chmod(w + "/bin/cargo", 0o755)
            e = dict(os.environ, PATH=w + "/bin:" + os.environ["PATH"], IYAKKI_GREEN_HOME=w + "/g", IYAKKI_TEST_PACKAGES="-p iyakki-apps", **env)
            subprocess.run(["bash", os.path.join(HERE, "test-with-rerun.sh"), w + "/out"], capture_output=True, text=True, env=e, timeout=60)
            return open(w + "/calls").read()

    def test_the_first_run_skips_the_listed_tests_of_the_layer_exactly(self):
        calls = self.run_rerun(IYAKKI_SLOW_LAYER="apps")
        run = [l for l in calls.splitlines() if "--no-run" not in l][0]
        self.assertIn("--skip apps::chat::chain_tests::the_voice_session_and_the_ide_share_one_task_manager_for_a_workspace", run)

    def test_without_the_layer_variable_or_with_skip_off_nothing_is_skipped(self):
        for env in ({}, {"IYAKKI_SLOW_LAYER": "apps", "IYAKKI_SLOW_SKIP": "0"}):
            run = [l for l in self.run_rerun(**env).splitlines() if "--no-run" not in l][0]
            self.assertNotIn("--skip", run)


if __name__ == "__main__":
    unittest.main()
