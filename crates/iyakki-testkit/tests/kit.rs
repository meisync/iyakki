//! The four promises of the test kit, written before the code (docs/development/TEST-FRAMEWORK.md): a hang is caught by the watchdog with a
//! report, a wait wakes on the producer's signal and never polls, two tests never share a root, and a leaked thread fails the test.
use iyakki_testkit::{root::TestRoot, run, sync::Watch, watchdog, TestClock};
use std::sync::Arc;
use std::time::Duration;

/// A folder the gate could name: short (the base of test roots must be at most 44 characters), whatever the home folder or the TMPDIR of
/// this machine is. A `TestRoot` under a long home folder is too long to be a base, so these tests make theirs under /tmp.
struct ShortGate(std::path::PathBuf);
impl ShortGate {
    fn new(tag: &str) -> ShortGate {
        let p = std::path::PathBuf::from(format!("/tmp/ikg-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        ShortGate(p)
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for ShortGate {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_hang_is_caught_by_the_watchdog_with_a_report_and_the_test_fails_instead_of_hanging() {
    let report = watchdog::guarded("hang-selftest", Duration::from_millis(300), || {
        let never = Watch::new(false);
        // far longer than the budget of the test: only the watchdog ends this
        never.wait("the answer that never comes", Duration::from_secs(600), |v| *v);
    })
    .unwrap_err();
    assert!(report.contains("hang-selftest"), "the report names the test: {report}");
    assert!(report.contains("the answer that never comes"), "the report says what the stuck thread waited for: {report}");
    assert!(report.contains("budget"), "the report names the budget: {report}");
    // a body that ends in time is not disturbed, and a panic in it comes back as its own words
    assert_eq!(watchdog::guarded("quick-selftest", Duration::from_secs(60), || 7).unwrap(), 7);
    let e = watchdog::guarded("panic-selftest", Duration::from_secs(60), || -> u8 { panic!("the body's own words") }).unwrap_err();
    assert!(e.contains("the body's own words") && !e.contains("budget"), "{e}");
}

#[test]
fn a_wait_wakes_on_the_producers_signal_without_polling_and_virtual_time_moves_only_when_the_test_moves_it() {
    let value = Arc::new(Watch::new(0u32));
    let v2 = value.clone();
    let producer = std::thread::spawn(move || {
        // the producer starts only when the consumer is parked: the order is fixed, nothing is timed
        v2.wait_for_waiters(1, "the consumer to wait", iyakki_testkit::BUDGET);
        v2.set(7);
    });
    assert_eq!(value.wait("the value 7", iyakki_testkit::BUDGET, |v| *v == 7), 7);
    producer.join().unwrap();
    assert_eq!(value.checks(), 2, "the condition was looked at once before the wait and once after the one change: no polling");
    // virtual time: a thread that sleeps five virtual seconds ends when the test moves the clock, and not before
    let clock = TestClock::new(1_000);
    let done = Arc::new(Watch::new(false));
    let (c2, d2) = (clock.clone(), done.clone());
    let sleeper = std::thread::spawn(move || {
        c2.sleep(Duration::from_secs(5), "five virtual seconds", iyakki_testkit::BUDGET);
        d2.set(true);
    });
    clock.wait_for_sleepers(1, "the sleeper to park", iyakki_testkit::BUDGET);
    assert!(!done.get(), "nothing happens until the test moves the clock");
    clock.advance(Duration::from_secs(4));
    assert!(!done.get() && clock.sleepers() == 1, "four of five seconds: still asleep");
    clock.advance(Duration::from_secs(1));
    done.wait("the sleeper to end", iyakki_testkit::BUDGET, |d| *d);
    sleeper.join().unwrap();
    assert_eq!(clock.now_ms(), 6_000);
}

#[test]
fn two_tests_never_share_a_root_and_a_root_is_short_canonical_outside_every_project_and_gone_after_a_panic() {
    let roots: Vec<TestRoot> = std::thread::scope(|s| (0..16).map(|_| s.spawn(|| TestRoot::new("share"))).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
    let mut paths: Vec<_> = roots.iter().map(|r| r.path().to_path_buf()).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), 16, "sixteen roots, sixteen folders");
    for r in &roots {
        let p = r.path();
        assert!(p.is_dir() && std::fs::canonicalize(p).unwrap() == p, "{} exists and is its own real path", p.display());
        assert!(p.as_os_str().len() <= 64, "{} is short", p.display());
        assert!(!p.ancestors().any(|a| a.join("Cargo.toml").exists() || a.join(".git").exists()), "{} is in no checkout", p.display());
        assert!(r.sock("agent").as_os_str().len() <= 100, "a socket path below the root fits the kernel's limit");
        assert!(r.sock("agent").starts_with(p));
    }
    // a panic in the test still removes the root (the guard, not a last line of the test, cleans up)
    let seen = Arc::new(Watch::new(None));
    let s2 = seen.clone();
    let _ = std::thread::spawn(move || {
        let r = TestRoot::new("panic");
        std::fs::write(r.path().join("left-behind"), b"x").unwrap();
        s2.set(Some(r.path().to_path_buf()));
        panic!("the test fails here");
    })
    .join();
    let gone = seen.get().expect("the root was made");
    assert!(!gone.exists(), "{} is removed although the test panicked", gone.display());
    let kept = roots[0].path().to_path_buf();
    drop(roots);
    assert!(!kept.exists());
    // the base: the folder the gate names comes first, a folder inside a checkout is never used
    let here = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let gate = ShortGate::new("g");
    assert_eq!(iyakki_testkit::root::choose_base(Some(gate.path().to_path_buf()), Some(here.join("target/tmp"))), gate.path());
    let b = iyakki_testkit::root::choose_base(None, Some(here.clone()));
    assert!(!b.starts_with(&here) && !b.ancestors().any(|a| a.join("Cargo.toml").exists()), "a TMPDIR inside the checkout is refused: {}", b.display());
}

#[test]
fn a_leaked_thread_fails_the_test_and_names_the_thread() {
    let e = run::try_run(run::Config::new("leak-selftest").budget(Duration::from_secs(30)).leak_grace(Duration::from_millis(50)), |cx| {
        let gate = Arc::new(Watch::new(false));
        // started through the kit and never joined, never told to end
        cx.spawn("the-forgotten-worker", move || {
            gate.wait("a word that never comes", Duration::from_secs(600), |g| *g);
        });
    })
    .unwrap_err();
    assert!(e.contains("leaked thread") && e.contains("the-forgotten-worker"), "{e}");
    // the same body with the thread joined passes
    run::try_run(run::Config::new("no-leak-selftest"), |cx| {
        let h = cx.spawn("the-joined-worker", || {});
        h.join();
    })
    .unwrap();
}

// ---- The gate failures of 2026-12-15, in small, on the kit (each runs under `run`, so `IYAKKI_STRESS=200` repeats it 200 times at once) ----

/// Failure 1: 26 tests of one program each built the WASM module into one folder and removed it; parallel tests lost each other's folder
/// ("the wasm file: No such file"). With `build_once` the module is built once per program, every test reads the same file, nobody removes it.
#[test]
fn twenty_six_tests_of_one_program_build_a_module_once_and_all_of_them_read_it() {
    static BUILDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    iyakki_testkit::run("proof-build-once", |_cx| {
        let read = || {
            let file = iyakki_testkit::build_once("proof-module", |dir| {
                BUILDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::fs::write(dir.join("module.wasm"), b"\0asm-proof").unwrap();
                dir.join("module.wasm")
            });
            std::fs::read(&file).unwrap_or_else(|e| panic!("the wasm file {}: {e}", file.display()))
        };
        let all: Vec<Vec<u8>> = std::thread::scope(|s| (0..26).map(|_| s.spawn(read)).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        assert!(all.iter().all(|b| b == b"\0asm-proof"));
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 1, "one build for the whole program, however many tests and runs");
    });
}

/// Failure 2: a test looked for "the newest folder with this name" in a list of temp folders and missed the one the gate had named
/// (`IYAKKI_SHORT_TMP`). On the kit the folder is handed to the test: the service writes below it and the test reads where it was told.
/// And the base IS the gate's folder when one is named.
#[test]
fn the_folder_of_a_test_is_handed_to_it_and_never_searched_for_by_name() {
    iyakki_testkit::run("proof-handed-root", |cx| {
        let data = cx.root().dir("svc");
        let service = cx.spawn("a-service", {
            let data = data.clone();
            move || std::fs::write(data.join("audit.log"), "2026-01-01 app.install notes\n").unwrap()
        });
        service.join();
        assert_eq!(cx.audit().ingest_log(&data.join("audit.log")), 1, "read at the path the test holds: no search, no name to guess");
        assert_eq!(cx.audit().kinds(), vec!["app.install"]);
        // whatever the temp folder is, a short folder named by the gate is the base, and the root of this very run is on the base the environment names
        let gate = ShortGate::new("gate");
        let long_tmp = cx.root().dir("a/long/build/tree/that/a/release/script/points/TMPDIR/at/target/tmp");
        assert_eq!(iyakki_testkit::root::choose_base(Some(gate.path().to_path_buf()), Some(long_tmp)), gate.path());
        let named = iyakki_testkit::root::choose_base(std::env::var_os(iyakki_testkit::root::SHORT_TMP_VAR).map(Into::into), Some(std::env::temp_dir()));
        assert_eq!(cx.root().path().parent(), Some(named.as_path()));
    });
}

/// Failure 5: the release scripts put `TMPDIR` inside the checkout, so a workspace a test made "outside every project" was inside one: git
/// and cargo walked up and found the checkout (the apps layer stalled on it). A kit root is never below a checkout, whatever `TMPDIR` says.
#[test]
fn a_checkout_above_the_temp_folder_is_not_seen_by_git_from_a_test_root() {
    iyakki_testkit::run("proof-no-checkout-above", |cx| {
        let have_git = std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success());
        // a checkout with the release scripts' temp folder inside it
        let checkout = cx.root().dir("checkout");
        std::fs::write(checkout.join("Cargo.toml"), "[workspace]\n").unwrap();
        let tmp_inside = cx.root().dir("checkout/target/tmp");
        if have_git {
            assert!(cx.root().git(&checkout).args(["init", "-q"]).status().unwrap().success());
            // what the old tests did: a "plain" folder below that temp folder IS inside the checkout for git
            let old_ws = cx.root().dir("checkout/target/tmp/ws");
            let found = cx.root().git(&old_ws).args(["rev-parse", "--show-toplevel"]).output().unwrap();
            assert!(found.status.success(), "the failure in small: git finds the checkout above a folder in its target/tmp");
        }
        // the kit never makes a root there
        let base = iyakki_testkit::root::choose_base(None, Some(tmp_inside.clone()));
        assert!(!base.starts_with(&checkout) && !iyakki_testkit::root::inside_a_project(&base), "{}", base.display());
        let root = TestRoot::new("ws");
        assert!(!iyakki_testkit::root::inside_a_project(root.path()));
        if have_git {
            let ws = root.dir("ws");
            let o = root.git(&ws).args(["rev-parse", "--show-toplevel"]).output().unwrap();
            assert!(!o.status.success(), "no repository is found from a test root: {}", String::from_utf8_lossy(&o.stdout));
        }
    });
}
