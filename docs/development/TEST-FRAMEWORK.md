# The test framework (owner order 2026-12-15)

**For:** anyone who writes, fixes or runs a test of IYAKKI.
**You will get:** the five rules, the part of `crates/iyakki-testkit` that keeps each, the ratchets, how the gate uses them, and the plan for the tests that are not on the kit yet. It extends [FLAKY-TESTS.md](FLAKY-TESTS.md) (the earlier helpers stay) and follows [TDD-RULE.md](TDD-RULE.md).

The kit is a dev-dependency (`iyakki-testkit = { path = "../iyakki-testkit" }`), written in-house on std and libc, never shipped, and it depends on no product crate. It works on Linux and macOS; where an operating system has no answer (a boot id, `/proc`) the kit says so and goes on.

## The shape of a test

```rust
#[test]
fn a_person_gets_the_open_apps_back_after_a_live_restart() {
    iyakki_testkit::run("live-apps", |cx| {                       // budget 120 s, report on failure, IYAKKI_STRESS aware
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);       // the REAL core on cx.root(), reading cx.clock()
        fx.core.sign_in("kit-ann", "kit-ann-pass-1").unwrap();
        cx.clock().advance(Duration::from_secs(7));                // time moves when the test says so
        let worker = cx.spawn("the-screen", move || { /* ... */ }); // named, listed, must end
        worker.join();
        cx.audit().wait_for("session.start", "kit-ann", BUDGET);  // what the core DID, woken by the event itself
    });
}
```

## The rules

| # | Rule | Never | The kit |
|---|---|---|---|
| 1 | No hang, no deadlock. Every wait has a name and a budget. | a wait without a bound; `join()` on a thread that may never end; two locks taken in two orders | `run` (budget per test, default 120 s) and `watchdog::guarded`: on a timeout the report lists what every thread of the test waited for, the kit locks held, the threads still running and the last events (`note("...")`), the kit waits of the test are ended so its threads unwind, and the test FAILS. `sync::OrderedMutex` (a rank per lock: the wrong order panics the first time it is written; a wait for it is bounded and names the holder). |
| 2 | No loop with a sleep. Waiting is event-driven; time is virtual. | `sleep(50ms)` and hope; `for _ in 0..600 { ...; sleep }`; reading the system clock twice and comparing | `sync::Watch<T>` (`set`/`update` wake the waiters; `wait(what, budget, cond)`), `sync::Signal` (`notify()` by the producer, `wait_until(cond, what, budget)` by the consumer), `sync::Counter` (`bump`, `wait_at_least`). `TestClock`: `now_ms`, `now_unix`, `advance`, `sleep(by, what, budget)` parks until the TEST moves the clock, `wait_for_sleepers(n, ...)` tells the test the sleeper is parked. A crate with a clock trait of its own implements it for `TestClock` in its tests. |
| 3 | No shared disk resource. | a fixed name under `/tmp`; a folder under the checkout; `bind(":0")`, drop, bind the number again; `set_var` without a guard; building into a folder another test removes | `TestRoot` / `cx.root()`: unique, short (at most 64 bytes), canonical, outside every Cargo project and git work tree, on the base the gate names (`IYAKKI_SHORT_TMP`, then `TMPDIR`, then `/tmp`), removed by its guard also on a panic, stale ones swept. `root.sock(name)`, `cx.listener()` (port 0, hand the LISTENER over), `root.git(dir)` (cannot see above the root), `EnvGuard` (serialized by the lock `names::ENV`), `build_once` / `build_shared` / `wasm_guest`. |
| 4 | Less mocking. Real code between the test and the true edge. | a hand-written mock of a core service; asserting on what a mock was told | `fixture::boot::<B>(cx)`: a layer implements `Boot` next to its own code and is booted on the private root with the test's clock, boot id and audit tape (`iyakki_agent::testfix::Real`: the agent's services and the core handle, a real account signing in). `AuditTape`: record (`sink()`, `ingest_log`), wait (`wait_for`), keep and compare (`save`, `load`, `same_as`). |
| 5 | More: seeds, stress, reports, leaks, scenarios, speed, two operating systems. | unseeded chance; "run it again and see"; a thread, child, port or file left behind | `cx.rng()` / `IYAKKI_TEST_SEED`; `IYAKKI_STRESS=N` (see below); the failure report; the account of leaks; `scenario::Scenario` over a `Pace`; `Template` (made once, reflink or copy per test, hard links for read-only data). |

### Where a fake is still allowed (rule 4)

Only at the true edge, and only as small as the edge: **hardware** (a sound card, a camera, a radio, `/sys` and `/proc` of a machine the test does not have), **the network to the outside** (a vendor's servers, a model host, another computer), **a speech or model engine**, and **time itself** (`TestClock`). Everything on this side of the edge is the real code: the vault, the profile store, the settings, the firewall engine, the task manager, the UI RPC. A type named `Fake*`, `Mock*` or `Stub*` in test code is counted (ratchet `fake`); a new one needs the edge named in its doc comment.

### Where a pause is real (rule 2)

Three places, each bounded and named: waiting for another PROCESS's file lock (`build_shared`, `lock`), looking again at a device the test does not own (`Scenario::wait_state` through `RealPace`), and the older polling helpers (`wait_until(budget, cond)`, `wait_for_state`) for state that has no signal yet. A test that polls product state should ask for a signal in the product code instead (a condition variable that is already there, a callback).

## Stress mode and seeds

* `IYAKKI_TEST_SEED=<n>` fixes the seed of `cx.rng()`. Without it a fresh seed is used; every failure message says `seed N ... run it again with IYAKKI_TEST_SEED=N`.
* `IYAKKI_STRESS=N` runs the body of every test that uses `run` N times, `IYAKKI_STRESS_THREADS` at a time (default: twice the cores, at most 32), each run with a root, a clock, a tape and a seed of its own. The first failure stops the stress and is reported with its seed and the full report. Through the build wrappers: `mcargo WORKTREE --config 'env.IYAKKI_STRESS="200"' test -p CRATE --lib -- --test-threads 2 NAME`.
* A test that is not on `run` yet is stressed from outside: `dist/release/test-stress.sh "CARGO_ARGS" TEST [RUNS] [PARALLEL]` starts the test program RUNS times, PARALLEL at a time, with `IYAKKI_STRESS` unset and a seed per run, and prints the first failing run's output.

## The failure report (by default)

Every failure of a test on `run` prints: the seed and the run number; the virtual clock and the wall clock; the boot id (Linux; "none" on macOS); the files of the private root with sizes (at most 200); the last 50 audit events; every parked kit wait with its name and age; the kit locks held; the kit threads still running; the last 20 events of `iyakki_testkit::note`.

## What a test may not leave behind

After the body returned the kit checks, and each finding FAILS the test: a thread started with `cx.spawn` that still runs (it is waited for `leak_grace`, 5 s, woken by its own end); a child started with `cx.spawn_child` that still runs (it is killed); a listener from `cx.listener()` that is still open; a new entry in a folder given to `cx.watch_dir` (a stand-in home, a shared cache). `Config::exact_process_accounting()` also compares the thread count and the child processes of the whole process before and after (only meaningful with `--test-threads 1`). Tolerated leaks are named in `crates/iyakki-testkit/leak-allow.txt` (`<test> <kind>:<name>`), which starts empty and is counted by the ratchet.

## Ratchets

A ratchet is a checked-in count that may only shrink. `dist/scripts/test-ratchets.py` counts per crate, in test code only: `sleep` (a `sleep(` call), `setvar` (`set_var`/`remove_var` not through `EnvGuard`), `fake` (a `Fake*`/`Mock*`/`Stub*` type defined in tests), `tmpdir` (`temp_dir()`: a folder of the test's own making) and `leakallow` (lines of the leak list). The table is `docs/development/test-ratchet.txt`; the test `iyakki-core::test_ratchets` runs `--check` in the gate: a count above its line fails, a count below it asks for `--write` (the tool never raises a number). The starting counts (2026-12-15, generated): sleep 1206, setvar 166, fake 537, tmpdir 1327, leakallow 0. The older `flaky-ratchet.txt` (risky patterns as judged by `flaky-patterns.py`) stays.

## How the gate uses it

* `release-green.sh` already names a short folder on disk in `IYAKKI_SHORT_TMP`; `TestRoot` uses it first. A `TMPDIR` inside the checkout is never used for a root.
* The normal layers run the kit's own tests and the two ratchet tests of `iyakki-core`.
* `dist/release/test-with-rerun.sh`: with `IYAKKI_RERUN_STRESS=N` (default off until the lead turns it on after one clean gate), each test that failed in the parallel run and passed alone is run N more times by `test-stress.sh`; the outcome (`N of N passed`, or the first failing run with its seed and report) is written to `OUT/test-flaky-stress.txt`. A blind second run says "passed alone"; this says how often it fails and with what.
* A test on `run` cannot block a layer longer than its budget; the slow layer's hard timeout stays as the backstop for tests not on the kit.

## Migration plan

Small and per commit; no mass rewrite of the 400 and more test programs.

1. Done in this lane: the kit; the 26 `tests/wasm32_guest.rs` copies of the build helper; the corehandle live-apps test (real core fixture, test clock, own boot id; runs on macOS now); the story silence test (one turn for the process-wide highlight offset, shared by both story test modules); the work-hub inbox failure (a product race: the ledger's git work at a pause now holds the manager's git lock; a test asks from inside the ledger); proofs for the `testdir::find` and the `TMPDIR`-in-the-checkout failures. Each ran 200 of 200 under `IYAKKI_STRESS=200` on macOS (2026-12-15); none was run on Linux. Not done: the IDE tasks test (KI-21313, cause not found) and four guest tests of another shape (sdk-tile, tile-edit, tile-example, tile-settings).
2. Next, by ratchet number, largest first, a crate at a time: `tmpdir` to `TestRoot` (helpers like `tmp(tag)` and `world(tag)` become one line), then `sleep` in tests that wait on a `Mutex`+`Condvar` the product already has, then `setvar`.
3. Fixtures: `testfix::Real` grows the firewall engine and the UI RPC with the real screen client (rows F-TESTKIT-12, -13); each fake that a fixture replaces lowers `fake`.
4. Product seams that tests need (each a small product change with its own row): a clock handle for the core's tickers, signals where tests poll today, the highlight offset per reader instead of process-wide (KI-21312).

## API list

`run`, `run_with`, `try_run`, `Config` (`budget`, `leak_grace`, `seed`, `stress`, `allow_leak`, `exact_process_accounting`), `TestCx` (`root`, `clock`, `audit`, `rng`, `seed`, `iteration`, `spawn`, `spawn_child`, `end_child`, `listener`, `watch_dir`, `diagnostics`), `watchdog::guarded`, `note`, `sync::{Watch, Signal, Counter, OrderedMutex}`, `TestClock`, `Pace`, `RealPace`, `TestRoot` (`path`, `join`, `dir`, `sock`, `listener`, `git`, `listing`), `root::choose_base`, `build_once`, `build_shared`, `wasm_guest`, `Template` (`build`, `copy_into`, `link_into`), `fixture::{Boot, Fixture, FixtureEnv, env, boot, boot_from}`, `AuditTape`, `TestRng`, `scenario::{Scenario, Device}`, `os::{alive, boot_id, thread_count, child_pids, reflink}`, and the earlier `lock`, `process_lock`, `EnvGuard`, `port`, `closed_port`, `wait_until`, `wait_for_state`, `wait_for_file`, `wait_for_line`, `GatedChild`, `ChildGuard`, `ManualClock`, `thread_cpu_time`, `require_or_skip`.
