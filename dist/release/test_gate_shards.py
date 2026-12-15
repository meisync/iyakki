#!/usr/bin/env python3
"""Tests of dist/release/gate-shards.py with fake hosts and a fake cargo (F-REL-14). Nothing real is built; no sleep longer than a tenth of a second."""
import importlib.util, os, shutil, stat, subprocess, sys, tempfile, textwrap, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("gate_shards", os.path.join(HERE, "gate-shards.py"))
gs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gs)

FAKE_CARGO = textwrap.dedent('''\
    #!/usr/bin/env python3
    # fake cargo of the gate tests: argv[1] = host name, then the cargo arguments. Behaviours come from $FAKE_DIR/*.txt (one name per line).
    import os, sys, time
    d = os.environ["FAKE_DIR"]; host = sys.argv[1]; args = sys.argv[2:]
    def names(f):
        p = os.path.join(d, f)
        return set(open(p).read().split()) if os.path.exists(p) else set()
    open(os.path.join(d, "calls.txt"), "a").write(host + " " + " ".join(args) + "\\n")
    if host in names("down.txt"):
        print("ssh: connect to host failed"); sys.exit(97)
    busy = os.path.join(d, "busy-" + host)
    try:
        os.mkdir(busy)
    except FileExistsError:
        open(os.path.join(d, "overlap.txt"), "a").write(host + "\\n")
    time.sleep(0.05)
    exact = "--exact" in args
    pk = [args[i + 1] for i, a in enumerate(args) if a == "-p"]
    wanted = args[args.index("--") + 1:] if "--" in args else []
    wanted = [w for w in wanted if not w.startswith("--")] if exact else []
    skip = [args[i + 1] for i, a in enumerate(args) if a == "--skip"]
    if exact:
        tests = wanted
    else:
        tests = [p + "::t1" for p in pk] + [p + "::t2" for p in pk] + ["mod_x::only_in_" + p for p in pk]
        tests = [t for t in tests if not any(s in t for s in skip)]
    failed = []
    out = ["     Running unittests src/lib.rs (target/debug/deps/%s-0123456789abcdef)" % (pk[0] if pk else "x"), "running %d tests" % len(tests)]
    for t in tests:
        bad = t in names("real.txt") or (t in names("flaky.txt") and not exact)
        out.append("test %s ... %s" % (t, "FAILED" if bad else "ok"))
        if bad:
            failed.append(t)
    if failed:
        out.append("failures:")
        for t in failed:
            out += ["", "---- %s stdout ----" % t, "thread panicked: boom"]
        out += ["", "failures:"] + ["    " + t for t in failed]
    out.append("test result: %s. %d passed; %d failed" % ("FAILED" if failed else "ok", len(tests) - len(failed), len(failed)))
    print("\\n".join(out))
    os.rmdir(busy)
    sys.exit(101 if failed else 0)
''')


class Fake:
    def __init__(self):
        self.d = tempfile.mkdtemp(prefix="gate-shards-test-")
        self.out = os.path.join(self.d, "out"); self.wt = os.path.join(self.d, "wt"); os.makedirs(self.wt)
        subprocess.run(["git", "init", "-q", self.wt], check=True)
        subprocess.run(["git", "-C", self.wt, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "x"], check=True)
        self.cargo = os.path.join(self.d, "fakecargo")
        open(self.cargo, "w").write(FAKE_CARGO); os.chmod(self.cargo, 0o755)
        env = dict(os.environ, FAKE_DIR=self.d)
        os.environ["FAKE_DIR"] = self.d
        self.env = env

    def write(self, name, text):
        p = os.path.join(self.d, name)
        open(p, "w").write(textwrap.dedent(text))
        return p

    def set(self, name, *items):
        open(os.path.join(self.d, name), "w").write("\n".join(items) + "\n")

    def calls(self):
        p = os.path.join(self.d, "calls.txt")
        return open(p).read().splitlines() if os.path.exists(p) else []

    def cleanup(self):
        shutil.rmtree(self.d, ignore_errors=True)


LAYERS = "core a\ncore b\ncore c\ncore big\ncore linuxy\ncore mixed\napps x\napps y\n"
PLAN = """\
shard big-1 pool=linux layer=core pkgs=big filter=alpha::,beta::
shard big-2 pool=linux layer=core pkgs=big rest=1
shard rest-1 pool=any layer=core pkgs=@rest:core/1of2
shard rest-2 pool=any layer=core pkgs=@rest:core/2of2
shard apps pool=any layer=apps pkgs=@rest:apps
shard lin pool=linux layer=core pkgs=@linux-only:core,@linux-only-tests:core
"""
LINUX_ONLY = "crate linuxy\ntest mixed procfs\n"


def make(fake, hosts, plan=PLAN, lo=LINUX_ONLY, flaky="", extra=()):
    fake.write("layers.txt", LAYERS)
    fake.write("plan.txt", plan)
    fake.write("lo.txt", lo)
    fake.write("known.txt", flaky or "# none\n")
    lines = "".join(f'{n} {c} {sys.executable} {fake.cargo} {n} "$@"\n' for n, c in hosts)
    fake.write("hosts.txt", lines)
    return ["--wt", fake.wt, "--out", fake.out, "--plan", os.path.join(fake.d, "plan.txt"), "--hosts", os.path.join(fake.d, "hosts.txt"),
            "--linux-only", os.path.join(fake.d, "lo.txt"), "--known-flaky", os.path.join(fake.d, "known.txt"), "--layers-file", os.path.join(fake.d, "layers.txt"),
            "--every", "0.05", "--status-cmd", "echo fake-status"] + list(extra)


class PlanTests(unittest.TestCase):
    def setUp(self):
        self.layers = {"core": ["a", "b", "big", "linuxy", "mixed"], "apps": ["x", "y"]}

    def shards(self, text):
        d = tempfile.mkdtemp()
        p = os.path.join(d, "p"); open(p, "w").write(text)
        try:
            return gs.parse_plan(p)
        finally:
            shutil.rmtree(d)

    def test_every_crate_is_in_exactly_one_shard_and_linux_only_ones_only_on_linux_shards(self):
        sh = self.shards(PLAN.replace("core/1of2", "core/1of2"))
        problems = gs.expand(sh, {"core": ["a", "b", "c", "big", "linuxy", "mixed"], "apps": ["x", "y"]}, {"linuxy"}, {"mixed": ["procfs"]})
        self.assertEqual(problems, [])
        by = {s.name: s for s in sh}
        rest = [p for s in (by["rest-1"], by["rest-2"]) for inv in s.invocations for p in inv[1]]
        self.assertNotIn("linuxy", rest)
        self.assertIn("mixed", rest)
        self.assertEqual(sorted(set(rest)), ["a", "b", "c", "mixed"])
        mixed_mac = [inv for s in (by["rest-1"], by["rest-2"]) for inv in s.invocations if inv[1] == ["mixed"]][0]
        self.assertEqual(mixed_mac[2], ["--", "--skip", "procfs"])
        lin = by["lin"].invocations
        self.assertIn(("core", ["linuxy"], []), lin)
        self.assertIn(("core", ["mixed"], ["--", "procfs"]), lin)

    def test_a_crate_added_to_the_workspace_lands_in_a_rest_share_by_itself(self):
        sh = self.shards(PLAN)
        layers = {"core": ["a", "b", "c", "big", "linuxy", "mixed", "brand-new"], "apps": ["x", "y"]}
        self.assertEqual(gs.expand(sh, layers, {"linuxy"}, {"mixed": ["procfs"]}), [])
        every = [p for s in sh for inv in s.invocations for p in inv[1]]
        self.assertIn("brand-new", every)

    def test_a_crate_in_no_layer_a_double_name_and_a_mac_shard_with_a_linux_only_crate_are_problems(self):
        sh = self.shards("shard s1 pool=mac layer=core pkgs=linuxy,ghost\nshard s2 pool=any layer=core pkgs=@rest:core\nshard s3 pool=any layer=apps pkgs=@rest:apps\n")
        problems = gs.expand(sh, {"core": ["a", "linuxy"], "apps": ["x"]}, {"linuxy"}, {})
        text = " | ".join(problems)
        self.assertIn("ghost, which is in no test layer", text)
        self.assertIn("Linux-only but the shard may run on a Mac", text)

    def test_the_linux_only_list_must_have_a_shard_that_runs_it(self):
        sh = self.shards("shard m pool=any layer=core pkgs=@rest:core\nshard a pool=any layer=apps pkgs=@rest:apps\n")
        problems = gs.expand(sh, {"core": ["a", "linuxy", "mixed"], "apps": ["x"]}, {"linuxy"}, {"mixed": ["procfs"]})
        text = " | ".join(problems)
        self.assertIn("linuxy is Linux-only but no shard runs it", text)
        self.assertIn("mixed has Linux-only test entries but no shard runs them", text)

    def test_the_checked_in_plan_covers_the_checked_in_workspace(self):
        r = subprocess.run([sys.executable, os.path.join(HERE, "gate-shards.py"), "plan"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout[-600:] + r.stderr[-300:])
        self.assertIn("the plan covers every crate of both layers", r.stdout)


class SplitTests(unittest.TestCase):
    FULL = textwrap.dedent('''\
        Running unittests src/lib.rs (target/debug/deps/big-0123)
        alpha::one: test
        alpha::two: test
        beta::sub::x: test
        gamma::y: test
        zeta::alpha::nested: test
        delta::z: benchmark
        ''')

    def shards(self, extra=""):
        d = tempfile.mkdtemp()
        p = os.path.join(d, "p")
        open(p, "w").write("shard s1 pool=linux layer=core pkgs=big filter=alpha::,beta::\nshard s2 pool=linux layer=core pkgs=big rest=1\n" + extra)
        try:
            sh = gs.parse_plan(p)
        finally:
            shutil.rmtree(d)
        gs.expand(sh, {"core": ["big"], "apps": []}, set(), {})
        return sh

    def test_filters_and_skips_follow_libtest_substring_matching(self):
        self.assertTrue(gs.selects("a::b::c", ["b::"], []))
        self.assertFalse(gs.selects("a::b::c", ["b::"], ["a::"]))
        self.assertTrue(gs.selects("anything", [], []))

    def test_the_proof_finds_a_test_that_two_shards_would_run_and_one_that_none_would(self):
        rep, ok = gs.verify_split(self.FULL, self.shards(), "big")
        # zeta::alpha::nested contains `alpha::` (shard s1) and is skipped by s2: it runs once, in s1; every test runs exactly once
        self.assertTrue(ok, rep)
        self.assertIn("6 tests", rep[0])
        sh = self.shards()
        sh[1].invocations = [("core", ["big"], ["--", "--skip", "alpha::"])]   # s2 forgets to skip beta
        rep, ok = gs.verify_split(self.FULL, sh, "big")
        self.assertFalse(ok)
        self.assertTrue(any("RUN TWICE" in l and "beta::sub::x" in l for l in rep), rep)
        sh[1].invocations = [("core", ["big"], ["--", "--skip", "alpha::", "--skip", "beta::", "--skip", "gamma::"])]   # gamma is skipped by s2 and named by nobody
        rep, ok = gs.verify_split(self.FULL, sh, "big")
        self.assertFalse(ok)
        self.assertTrue(any("NOT RUN" in l and "gamma::y" in l for l in rep), rep)

    def test_a_test_added_later_lands_in_the_rest_shard(self):
        full = self.FULL + "brand_new_module::fresh: test\n"
        rep, ok = gs.verify_split(full, self.shards(), "big")
        self.assertTrue(ok, rep)
        self.assertIn("s2 3", rep[0])   # gamma, delta and the new one

    def test_real_shard_lists_are_compared_with_the_full_list(self):
        sh = self.shards()
        lists = {"s1": "Running unittests src/lib.rs (x/big-0123)\nalpha::one: test\nalpha::two: test\nbeta::sub::x: test\nzeta::alpha::nested: test\n",
                 "s2": "Running unittests src/lib.rs (x/big-0123)\ngamma::y: test\ndelta::z: benchmark\n"}
        rep, ok = gs.verify_split(self.FULL, sh, "big", lists)
        self.assertTrue(ok, rep)
        lists["s2"] += "alpha::one: test\n"
        rep, ok = gs.verify_split(self.FULL, sh, "big", lists)
        self.assertFalse(ok)

    def test_suggest_keeps_modules_whose_prefix_matches_inside_each_other_in_one_shard(self):
        names = ["webservice::flows::t%d: test" % i for i in range(30)] + ["flows::f%d: test" % i for i in range(30)] + ["store::s%d: test" % i for i in range(40)] + ["tiny::t: test"]
        lines = gs.suggest("Running unittests src/lib.rs (x/big-1)\n" + "\n".join(names) + "\n", "big", 2, min_tests=5)
        both = [l for l in lines if "webservice::" in l and "flows::" in l]
        self.assertEqual(len(lines), 2)
        self.assertEqual(len(both) + sum(1 for l in lines if "rest=1" in l and "webservice" not in l), 2 - 0 if both else 2)
        self.assertTrue(any("rest=1" in l for l in lines))


class RunTests(unittest.TestCase):
    def setUp(self):
        self.f = Fake()
        self.addCleanup(self.f.cleanup)

    def run_gate(self, hosts, **kw):
        args = make(self.f, hosts, **kw)
        rc = gs.main(["run"] + args)
        res = open(os.path.join(self.f.out, "RESULT.txt")).read()
        return rc, res

    def test_a_green_run_writes_one_result_in_the_gate_format_and_a_log_and_a_bar_for_every_shard(self):
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux"), ("m1", "mac")])
        self.assertEqual(rc, 0, res)
        self.assertTrue(res.startswith("RESULT: PASS\n"), res)
        for k in ("commit: ", "durations: ", "failing tests (also failed alone):\n  none", "load flakes (failed in parallel, passed alone):\n  none", "stamps (./run.sh release-check --status):\n  fake-status"):
            self.assertIn(k, res)
        prog = open(os.path.join(self.f.out, "PROGRESS.txt")).read()
        for s in ("big-1", "big-2", "rest-1", "rest-2", "apps", "lin"):
            self.assertTrue(os.path.exists(os.path.join(self.f.out, "shards", s + ".log")), s)
            self.assertIn(s + "@", prog)
        self.assertFalse(os.path.exists(os.path.join(self.f.d, "overlap.txt")), "two builds ran on one host at once")
        self.assertIn("linuxy", " ".join(c for c in self.f.calls() if "-p linuxy" in c))

    def test_linux_only_shards_never_run_on_a_mac_and_a_mac_prefers_mac_work(self):
        rc, res = self.run_gate([("m1", "mac"), ("m2", "mac")])
        self.assertEqual(rc, 1, res)   # the linux shards have no host
        self.assertIn("shard lin never ran: no host of its pool (linux)", res)
        self.assertFalse(any(c.startswith(("m1", "m2")) and ("-p linuxy" in c or "procfs" in c.replace("--skip procfs", "")) for c in self.f.calls()))

    def test_a_failure_in_parallel_is_run_again_alone_on_the_same_host_and_listed_as_a_flake(self):
        self.f.set("flaky.txt", "a::t1")
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux")], flaky="a::t1\n")
        self.assertEqual(rc, 0, res)
        self.assertTrue(res.startswith("RESULT: PASS-WITH-FLAKES"), res)
        self.assertIn("  core: a::t1", res)
        rerun = [c for c in self.f.calls() if "--exact" in c]
        self.assertEqual(len(rerun), 1)
        first = [c for c in self.f.calls() if "-p a " in c + " " and "--exact" not in c][0]
        self.assertEqual(rerun[0].split()[0], first.split()[0], "the rerun must be on the same host as the failing run")
        self.assertTrue(os.path.getsize(os.path.join(self.f.out, "core-flaky-first-run.txt")) > 0)

    def test_a_flake_not_in_the_known_list_is_a_note_that_the_gate_is_not_green(self):
        self.f.set("flaky.txt", "a::t1")
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux")])
        self.assertIn("flaky and NOT in dist/release/known-flaky.txt: a::t1", res)
        self.assertNotIn("RESULT: PASS\n", res)

    def test_a_test_that_fails_alone_too_is_a_real_failure(self):
        self.f.set("real.txt", "b::t2")
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux")])
        self.assertEqual(rc, 1)
        self.assertTrue(res.startswith("RESULT: FAIL\n"), res)
        self.assertIn("failing tests (also failed alone):\n  core: b::t2", res)

    def test_a_host_that_runs_nothing_is_replaced_by_another_and_the_note_says_so(self):
        self.f.set("down.txt", "h1")
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux")])
        self.assertEqual(rc, 0, res)
        self.assertIn("did not run on h1 (no test result): tried on another host", res)

    def test_when_no_host_is_left_the_shard_is_a_failure_never_silent(self):
        self.f.set("down.txt", "h1")
        rc, res = self.run_gate([("h1", "linux")])
        self.assertEqual(rc, 1)
        self.assertIn("did not run on any host of its pool", res)

    def test_the_shards_of_a_split_crate_run_every_test_once_and_the_rest_shard_skips_the_prefixes(self):
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux"), ("m1", "mac")])
        calls = self.f.calls()
        s1 = [c for c in calls if "-p big" in c and "alpha::" in c and "--skip" not in c]
        s2 = [c for c in calls if "-p big" in c and "--skip alpha::" in c and "--skip beta::" in c]
        self.assertEqual((len(s1), len(s2)), (1, 1), calls)

    def test_a_test_whose_name_matches_the_prefixes_of_two_shards_is_reported_as_run_twice(self):
        plan = PLAN.replace("filter=alpha::,beta::", "filter=t1").replace("pkgs=big rest=1", "pkgs=big filter=big::")
        rc, res = self.run_gate([("h1", "linux"), ("h2", "linux"), ("m1", "mac")], plan=plan)
        self.assertIn("the test big::t1 ran in more than one shard (big-1, big-2)", res)

    def test_only_runs_part_of_the_plan_and_the_result_says_it_is_not_a_gate_result(self):
        rc, res = self.run_gate([("h1", "linux")], extra=["--only", "apps"])
        self.assertIn("only part of the plan ran (--only)", res)

    def test_nothing_is_killed_the_runner_has_no_kill_call(self):
        src = open(os.path.join(HERE, "gate-shards.py")).read()
        code = "\n".join(l for l in src.splitlines() if not l.lstrip().startswith("#"))
        for word in ("os.kill", ".kill(", ".terminate(", "pkill", "SIGKILL", "SIGTERM"):
            self.assertNotIn(word, code)

    def test_a_long_list_of_failed_names_is_rerun_in_pieces_that_fit_a_command_line(self):
        names = ["mod::test_%d" % i for i in range(1000)]
        parts = gs.chunks(names)
        self.assertEqual([n for p in parts for n in p], names)
        self.assertTrue(all(len(p) <= 300 and sum(len(n) + 1 for n in p) <= 40000 for p in parts))
        self.assertEqual(gs.chunks([]), [])

    def test_more_failures_counted_than_named_is_a_failure_not_a_silent_loss(self):
        text = "test a::x ... FAILED\ntest result: FAILED. 5 passed; 3 failed; 0 ignored\n"
        self.assertEqual(gs.failed_count(text), 3)
        self.assertEqual(len(gs.failed_names(text)), 1)

    def test_failed_names_reads_the_three_sources_of_test_with_rerun(self):
        text = "test a::x ... FAILED\n---- b::y stdout ----\nboom\nfailures:\n    c::z\n    d::w\n\ntest result: FAILED.\n"
        self.assertEqual(gs.failed_names(text), ["a::x", "b::y", "c::z", "d::w"])


if __name__ == "__main__":
    unittest.main()
