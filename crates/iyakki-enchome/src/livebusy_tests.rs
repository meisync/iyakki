//! F-SDK-4903: a live restart of the core waits for every step of the encrypted home that moves data. Each entry point holds
//! `iyakki_sec::livebusy` while it runs. `taken_here` counts the guards of the calling thread only, so parallel tests cannot fool the check.
//! To remove: delete this file and its `mod` line in lib.rs.

use super::tests::*;
use super::*;

/// Run `f` and say whether the calling thread took a live-restart guard during it.
fn held(f: impl FnOnce()) -> bool {
    let before = iyakki_sec::livebusy::taken_here();
    f();
    iyakki_sec::livebusy::taken_here() > before
}

#[test]
fn every_step_that_makes_changes_or_opens_a_home_holds_the_live_restart_guard() {
    let r = rig("busy");
    r.home("amy");
    assert!(held(|| drop(r.env.create("amy", "pw-one", Some(MIN_PAYLOAD)))), "create");
    assert!(held(|| drop(r.env.lock("amy"))), "lock");
    assert!(held(|| drop(r.env.unlock("amy", &Secret::password("pw-one")))), "unlock");
    assert!(held(|| drop(r.env.change_password("amy", "pw-one", "pw-two"))), "change_password");
    assert!(held(|| drop(r.env.change_recovery("amy", "pw-two"))), "change_recovery");
    assert!(held(|| drop(r.env.set_admin_slot("amy", "pw-two", Some("admin-pw")))), "set_admin_slot");
    assert!(held(|| drop(r.env.reset_password_with("amy", &Secret::password("admin-pw"), "pw-three"))), "reset_password_with");
}

#[test]
fn a_migration_and_an_export_and_the_removal_of_the_old_copy_hold_the_guard_while_they_run() {
    let r = rig("busy-migrate");
    let h = r.home("amy");
    std::fs::write(h.join("a.txt"), b"alpha").unwrap();
    let seen = std::cell::Cell::new(false);
    let _ = migrate::run(&r.env, "amy", "pw", &mut |_| {
        // the guard is held by this thread right now, in the middle of the move
        seen.set(seen.get() || iyakki_sec::livebusy::count() > 0);
        true
    });
    assert!(seen.get(), "the migration did not hold the guard while it moved the home");
    assert!(held(|| drop(migrate::remove_plain_copy(&r.env, "amy"))), "remove_plain_copy");
    assert!(held(|| drop(migrate::recover_interrupted(&r.env, "amy"))), "recover_interrupted");
    assert!(held(|| drop(r.env.export_luks2("amy", "pw", &r.root.join("out.luks2"), &mut |_, _| {}))), "export_luks2");
}
