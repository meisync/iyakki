//! The `display_page` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;

/// The text size, theme and wallpaper are process-wide in the toolkit: a test that changes them holds this lock.
fn globals() -> iyakki_testkit::lock::Lock {
    iyakki_testkit::lock::lock("appearance-globals")
}

fn display_app(tag: &str) -> SettingsApp {
    let cx = crate::apps::tests::cx_with_admin_store(tag);
    let (env, _) = super::super::tests::fake_machine(tag);
    SettingsApp::new(&cx).on(Tab::Display).with_hardware(env)
}

#[test]
fn a_person_who_is_not_an_administrator_is_refused_a_row_key_and_it_is_audited() {
    let p = FakeDevicePort::new(false, "disp-deny");
    let mut a = display_app("disp-deny");
    a.handle_display(&Key::Char('+'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("administrators")));
    assert_eq!(p.audited().into_iter().map(|l| l.0).collect::<Vec<_>>(), vec!["settings.denied".to_string()]);
}

#[test]
fn the_text_size_keys_save_for_this_person_and_are_audited_and_stop_at_the_ends() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "disp-size");
    let mut a = display_app("disp-size");
    let before = crate::uisize::load(&p.data_dir(), &p.user());
    a.handle_display(&Key::Char('u'), &p);
    assert_eq!(crate::uisize::load(&p.data_dir(), &p.user()), (before + 1).min(crate::uisize::LEVELS.len() - 1));
    assert!(p.audited().iter().any(|l| l.0 == "settings.display.text_size"));
    for _ in 0..crate::uisize::LEVELS.len() {
        a.handle_display(&Key::Char('U'), &p);
    }
    assert_eq!(crate::uisize::load(&p.data_dir(), &p.user()), 0);
    assert!(a.status().is_some_and(|s| s.0.contains("smallest")), "the smallest size says so and changes nothing");
    crate::uisize::apply(Some(before));
}

#[test]
fn a_theme_key_chooses_the_theme_is_audited_and_a_number_out_of_range_is_told() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "disp-theme");
    let mut a = display_app("disp-theme");
    let before = crate::theme::current_id();
    a.handle_display(&Key::Char('2'), &p);
    assert_eq!(crate::theme::current_id(), crate::theme::ALL[1]);
    assert!(p.audited().iter().any(|l| l.0 == "settings.display.theme"));
    a.handle_display(&Key::Char('9'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("no theme")));
    crate::theme::apply(Some(before));
}

#[test]
fn the_wallpaper_keys_change_it_for_this_person_and_are_audited() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "disp-wall");
    let mut a = display_app("disp-wall");
    let before = iyakki_uikit::wallpaper::current();
    a.handle_display(&Key::Char('w'), &p);
    assert_ne!(iyakki_uikit::wallpaper::current(), before);
    assert!(p.audited().iter().any(|l| l.0 == "settings.display.wallpaper"));
    iyakki_uikit::wallpaper::set_current(before);
}

#[test]
fn look_again_changes_nothing_and_says_so() {
    let p = FakeDevicePort::new(true, "disp-look");
    let mut a = display_app("disp-look");
    a.handle_display(&Key::Char('r'), &p);
    assert!(a.status().is_some_and(|s| s.0.contains("again")));
    assert!(p.audited().is_empty());
}

#[test]
fn the_page_draws_its_cards_and_rows_at_several_sizes() {
    let _g = globals();
    let p = FakeDevicePort::new(true, "disp-draw");
    for (w, h) in SIZES {
        let mut a = display_app("disp-draw");
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_display(g, r, s, &p));
        assert_eq!((g.width(), g.height()), (w, h));
    }
}
