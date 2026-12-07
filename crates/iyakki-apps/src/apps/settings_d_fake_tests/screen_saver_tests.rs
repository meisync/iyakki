//! The `screen_saver` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::lockscreen::{self, LockConfig};
use iyakki_shared::screensaver::{self as ss, First, SaverConfig};
use std::sync::atomic::Ordering;

fn rows(admin: bool) -> &'static [super::super::screensaver_page::SsRow] {
    SettingsApp::ss_rows(admin)
}

#[test]
fn a_person_has_nine_cards_and_an_administrator_also_the_three_of_the_sign_in_screen() {
    let person = FakeDevicePort::new(false, "ss-rows");
    assert_eq!(SettingsApp::ss_len(&person), 9);
    let admin = FakeDevicePort::new(true, "ss-rows-a");
    assert_eq!(SettingsApp::ss_len(&admin), 12);
    assert_eq!(rows(true).len(), 12);
}

#[test]
fn a_choice_is_kept_in_this_persons_own_file_and_audited() {
    let p = FakeDevicePort::new(false, "ss-person");
    let mut a = app_on(Tab::ScreenSaver);
    let want = First::ALL[1];
    a.ss_sub(0, 'b', &p); // the second choice of the first card
    assert_eq!(SaverConfig::load(&p.data_dir(), "amy").first, want);
    assert_eq!(p.audited(), vec![("settings.screensaver".to_string(), format!("when idle: {}", want.label()))]);
    assert!(a.status().is_some_and(|s| s.1 && s.0 == "Saved."));
    // Enter takes the next choice of the selected card
    a.sel[a.tab] = 0;
    a.handle_screensaver(&Key::Enter, &p);
    assert_ne!(SaverConfig::load(&p.data_dir(), "amy").first, want);
}

#[test]
fn the_sign_in_screen_choices_are_the_machines_and_only_for_administrators() {
    let person = FakeDevicePort::new(false, "ss-signin-deny");
    let mut a = app_on(Tab::ScreenSaver);
    // a person cannot even reach the card; a forced click is answered, nothing is saved or audited
    a.ss_choose(super::super::screensaver_page::SsRow::SiAfter, 1, &person);
    assert!(a.status().is_some_and(|s| s.0.contains("Only administrators change the sign-in screen")));
    assert_eq!(person.settings_get().screensaver_signin.0, SaverConfig::signin_default());
    assert!(person.audited().is_empty());

    let p = FakeDevicePort::new(true, "ss-signin");
    a.ss_sub(10, 'b', &p); // SiAfter
    assert_ne!(p.settings_get().screensaver_signin.0.after_min, SaverConfig::signin_default().after_min);
    assert_eq!(p.audited().len(), 1);
    assert_eq!(p.audited()[0].0, "settings.screensaver.signin");
    // busy settings are told and nothing is audited
    p.busy.store(true, Ordering::SeqCst);
    a.ss_sub(10, 'a', &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("busy")));
    assert_eq!(p.audited().len(), 1);
}

#[test]
fn a_guest_uses_the_standard_choices_and_cannot_lock() {
    let p = FakeDevicePort::new(false, "ss-guest");
    p.guest.store(true, Ordering::SeqCst);
    let mut a = app_on(Tab::ScreenSaver);
    a.ss_sub(0, 'b', &p);
    assert!(a.status().is_some_and(|s| s.0.contains("Guests use the standard choices")));
    assert_eq!(SaverConfig::load(&p.data_dir(), "amy"), SaverConfig::load(&p.data_dir(), "nobody"));
    a.ss_sub(8, 'a', &p); // lock now
    assert!(a.status().is_some_and(|s| s.0.contains("Guests have no password")));
    assert!(p.audited().is_empty());
}

#[test]
fn locking_now_the_automatic_lock_and_the_preview_leave_their_requests_for_the_shell() {
    let p = FakeDevicePort::new(false, "ss-lock");
    let mut a = app_on(Tab::ScreenSaver);
    a.ss_sub(7, 'b', &p); // the automatic lock, second choice
    assert_eq!(LockConfig::load(&p.data_dir(), "amy").auto_min, lockscreen::AUTO_CHOICES[1]);
    assert!(p.audited().iter().any(|l| l.0 == "settings.lockscreen"));
    a.ss_sub(8, 'a', &p);
    assert!(a.status().is_some_and(|s| s.0.contains("Locking the screen")));
    assert!(lockscreen::take_request(&p.data_dir(), "amy"), "the shell finds the lock request");
    a.ss_sub(6, 'a', &p);
    assert!(a.status().is_some_and(|s| s.0.contains("Showing the screen saver")));
    assert!(ss::take_request(&p.data_dir(), "amy").is_some());
}

#[test]
fn the_page_draws_its_cards_at_several_sizes() {
    for admin in [false, true] {
        let p = FakeDevicePort::new(admin, "ss-draw");
        let mut a = app_on(Tab::ScreenSaver);
        for (w, h) in SIZES {
            let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_screensaver(g, r, s, &p));
            assert!(!g.layout_log.texts.is_empty() && !g.hits.is_empty(), "{w}x{h} admin={admin}");
        }
    }
}
