//! The `bluetooth_page` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;

fn bt_app(tag: &str) -> SettingsApp {
    let cx = crate::apps::tests::cx_with_admin_store(tag);
    let (env, _) = super::super::tests::fake_machine(tag);
    SettingsApp::new(&cx).on(Tab::Bluetooth).with_hardware(env)
}

#[test]
fn a_person_who_is_not_an_administrator_does_not_reach_the_page_and_nothing_is_logged() {
    let p = FakeDevicePort::new(false, "bt-deny");
    let mut a = bt_app("bt-deny");
    assert!(!a.bluetooth_event(&Event::Key(Key::Char('e')), &p));
    assert!(p.audited().is_empty(), "a refused event is not logged");
}

#[test]
fn while_the_navigation_has_focus_a_key_does_not_reach_the_page() {
    let p = FakeDevicePort::new(true, "bt-nav");
    let mut a = bt_app("bt-nav");
    a.nav_focus = true;
    assert!(!a.bluetooth_event(&Event::Key(Key::Char('e')), &p));
    assert!(p.audited().is_empty());
}

#[test]
fn the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(true, "bt-draw");
    for (w, h) in SIZES {
        let mut a = bt_app("bt-draw");
        let g = draw_at(&mut a, w, h, |a, g, r, s| {
            a.bt_tick(&p);
            a.bt.render(g, r, s)
        });
        assert_eq!((g.width(), g.height()), (w, h));
    }
}
