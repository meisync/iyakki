//! The `appearance` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_uikit::look::BarItem;
use iyakki_uikit::look_registry as reg;

/// The type, font and wallpaper choices are process-wide in the toolkit: a test that changes them holds this lock.
fn globals() -> iyakki_testkit::lock::Lock {
    iyakki_testkit::lock::lock("appearance-globals")
}

#[test]
fn a_part_of_the_look_changes_for_this_person_only_and_is_audited() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "ap-look");
    let mut a = app_on(Tab::Appearance);
    let before = SettingsApp::ap_look(&p).dock.running;
    a.handle_appearance(&Key::Char('r'), &p);
    assert_eq!(reg::current(&p.data_dir(), "amy").look.dock.running, !before);
    assert_eq!(reg::current(&p.data_dir(), "nobody").look.dock.running, before, "another person is untouched");
    assert_eq!(p.audited(), vec![("settings.display.look".to_string(), "dock running dots".to_string())]);
    let pos0 = SettingsApp::ap_look(&p).dock.position;
    a.handle_appearance(&Key::Char('d'), &p);
    assert_ne!(SettingsApp::ap_look(&p).dock.position, pos0);
}

#[test]
fn a_top_bar_item_goes_and_comes_back_in_its_place() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "ap-bar");
    let mut a = app_on(Tab::Appearance);
    a.handle_appearance(&Key::Char('k'), &p);
    assert!(!SettingsApp::ap_look(&p).topbar.items.contains(&BarItem::Clock));
    assert!(a.status().is_some_and(|s| s.0.contains("Clock in the top bar: hidden")));
    a.handle_appearance(&Key::Char('k'), &p);
    assert_eq!(SettingsApp::ap_look(&p).topbar.items.iter().position(|i| *i == BarItem::Clock), Some(0));
}

#[test]
fn pinning_and_unpinning_apps_keeps_the_dock_list_and_stops_at_ten() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "ap-dock");
    let mut a = app_on(Tab::Appearance);
    let start = SettingsApp::ap_pinned(&p);
    a.handle_appearance(&Key::Char('a'), &p);
    let after = SettingsApp::ap_pinned(&p);
    assert_eq!(after.len(), start.len() + 1);
    assert!(!start.contains(after.last().unwrap()), "the first app that was not in the dock");
    assert_eq!(p.audited().last().unwrap().0, "settings.display.dock");
    a.handle_appearance(&Key::Char('x'), &p);
    assert_eq!(SettingsApp::ap_pinned(&p), start);
    // every pinnable app in: the page says so
    *p.pinnable_apps.lock().unwrap() = start.iter().map(|id| (id.clone(), id.to_uppercase())).collect();
    a.handle_appearance(&Key::Char('a'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("dock is full")));
    a.handle_appearance(&Key::Char('o'), &p);
    assert!(reg::load_dock(&p.data_dir(), "amy").is_none(), "the dock is the usual one again");
    assert_eq!(p.audited().last().unwrap(), &("settings.display.dock".to_string(), "default".to_string()));
}

#[test]
fn the_new_screens_of_edit_are_the_default_and_cli_is_the_persons_choice_and_both_are_audited() {
    let p = FakeDevicePort::new(false, "ap-sdk");
    let mut a = app_on(Tab::Appearance);
    // owner 2026-12-16: EDIT opens the new screens by default, CLI waits for the person (KI-4040), so the first t goes back and the first T goes forward
    assert!(p.sdk_app_chosen("edit") && !p.sdk_app_chosen("cli"));
    a.handle_appearance(&Key::Char('t'), &p);
    assert!(!p.sdk_app_chosen("edit") && !p.sdk_app_chosen("cli"));
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("next time the app is opened")));
    a.handle_appearance(&Key::Char('T'), &p);
    assert!(p.sdk_app_chosen("cli"));
    a.handle_appearance(&Key::Char('t'), &p);
    assert!(p.sdk_app_chosen("edit"));
    let audit: Vec<String> = p.audited().into_iter().map(|l| l.1).collect();
    assert_eq!(audit, ["edit off", "cli on", "edit on"]);
}

#[test]
fn the_master_switch_turns_every_app_version_on_and_off_over_the_same_kept_text() {
    let p = FakeDevicePort::new(false, "ap-sdk-all");
    assert!(!p.sdk_all_chosen());
    let said = p.sdk_all_set(true).unwrap();
    assert!(p.sdk_all_chosen() && p.sdk_app_chosen("edit") && p.sdk_app_chosen("dash"));
    assert!(said.contains("EDIT: the SDK version") && said.contains("DASH: the SDK version"), "{said}");
    // one app off: the master reads off, and that app's own switch brings it back
    p.sdk_app_set("cli", false).unwrap();
    assert!(!p.sdk_all_chosen() && !p.sdk_app_chosen("cli"));
    p.sdk_app_set("cli", true).unwrap();
    assert!(p.sdk_all_chosen());
    p.sdk_all_set(false).unwrap();
    assert!(!p.sdk_all_chosen() && !p.sdk_app_chosen("edit") && !p.sdk_app_chosen("store"));
}

#[test]
fn type_and_font_choices_are_kept_for_this_person_and_audited() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "ap-type");
    let mut a = app_on(Tab::Appearance);
    let (ui0, code0) = (iyakki_uikit::fonts::current_ui(), iyakki_uikit::fonts::current_code());
    a.handle_appearance(&Key::Char('f'), &p);
    a.handle_appearance(&Key::Char('P'), &p);
    a.handle_appearance(&Key::Char('u'), &p);
    let audit: Vec<String> = p.audited().into_iter().map(|l| l.0).collect();
    assert_eq!(audit, ["settings.display.font", "settings.display.font", "settings.display.type"]);
    // put the process-wide choices back for the tests that follow
    iyakki_uikit::fonts::set_ui(ui0);
    iyakki_uikit::fonts::set_code(code0);
}

#[test]
fn the_page_draws_at_several_sizes() {
    let _g = globals();
    let p = FakeDevicePort::new(false, "ap-draw");
    let mut a = app_on(Tab::Appearance);
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_appearance(g, r, s, &p));
        assert!(g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('r'))) || g.hits.iter().any(|h| matches!(h.ev, Event::Key(_))), "{w}x{h}: rows to click");
    }
}
