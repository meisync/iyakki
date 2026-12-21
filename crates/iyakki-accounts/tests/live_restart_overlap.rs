//! Test 70 (F-SDK-762, 2026-12-16): the live-restart guard seen from ANOTHER thread while a REAL sign-in runs (real Argon2id check over the real users file).
//! One test in its own program, so the counter is exact (no other test takes a guard here).
//! Not covered: the live restart of a core process itself in the middle of a sign-in (needs a guest).
//! To remove: delete this file.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iyakki_accounts::UserStore;
use iyakki_sec::policy::Role;

#[test]
fn a_restart_asked_from_another_thread_is_refused_while_a_real_sign_in_runs_and_allowed_after_it() {
    let root = iyakki_testkit::TestRoot::new("w21-762");
    let file = root.join("users.json");
    let mut s = UserStore::open(&file).unwrap();
    s.create_first_admin("root", "correct horse").unwrap();
    let admin = s.authenticate("root", "correct horse").unwrap();
    s.create_user(&admin, "amy", "amypassword1", Role::User).unwrap();
    assert_eq!(iyakki_sec::livebusy::count(), 0, "nothing is half done before the sign-in");
    assert!(iyakki_sec::livebusy::now().is_none());

    // a second store opened from the file the first one wrote: the sign-in reads the real file and checks the real hash
    let mut other = UserStore::open(&file).unwrap();
    let running = Arc::new(AtomicBool::new(true));
    let r2 = running.clone();
    let t = std::thread::spawn(move || {
        let mut ok = 0;
        // many sign-ins in a row, so the window the poller needs is wide on any machine
        for _ in 0..12 {
            if other.authenticate("amy", "amypassword1").is_ok() {
                ok += 1;
            }
        }
        r2.store(false, Ordering::SeqCst);
        ok
    });
    let mut refused_while_running = 0;
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        if let Some(sentence) = iyakki_sec::livebusy::now() {
            assert!(sentence.contains("half done"), "{sentence}");
            assert!(iyakki_sec::livebusy::count() <= 1, "one sign-in at a time on one thread");
            refused_while_running += 1;
        }
        refused_while_running > 0 || !running.load(Ordering::SeqCst)
    });
    assert!(refused_while_running > 0, "the restart was never refused while a real sign-in was running");
    assert_eq!(t.join().unwrap(), 12, "every real sign-in worked");
    assert_eq!(iyakki_sec::livebusy::count(), 0, "the guard is let go when the last sign-in ends");
    assert!(iyakki_sec::livebusy::now().is_none(), "a restart is allowed again");
}
