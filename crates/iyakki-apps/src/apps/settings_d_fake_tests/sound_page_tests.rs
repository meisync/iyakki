//! The `sound_page` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;

#[test]
fn the_rows_draw_at_several_sizes_and_a_look_down_the_list_changes_nothing_on_the_port() {
    let p = FakeDevicePort::new(true, "snd-page");
    let cx = crate::apps::tests::cx_with_admin_store("snd-page");
    let (env, _) = super::super::tests::fake_machine("snd-page");
    let mut a = SettingsApp::new(&cx).on(Tab::Sound).with_hardware(env);
    a.handle_sound(&Key::Down, &p);
    assert!(p.audited().is_empty());
    for (w, h) in SIZES {
        let mut a = SettingsApp::new(&cx).on(Tab::Sound).with_hardware(super::super::tests::fake_machine("snd-page-draw").0);
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_sound(g, r, s, &p));
        assert_eq!((g.width(), g.height()), (w, h));
    }
}
