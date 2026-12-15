//! The `usbc` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::directlink::fake::FakeEnv;
use iyakki_shared::directlink::Env;
use std::sync::Arc;

fn setup(admin: bool, tag: &str) -> (SettingsApp, FakeDevicePort, Arc<FakeEnv>) {
    let p = FakeDevicePort::new(admin, tag);
    let env = Arc::new(FakeEnv::new());
    *p.usb_env.lock().unwrap() = Some(env.clone());
    let mut a = app_on(Tab::Developer);
    a.devel.usb.sync = true;
    (a, p, env)
}

#[test]
fn the_page_gets_its_view_of_the_cable_from_the_port() {
    let (mut a, p, env) = setup(true, "usb-env");
    a.handle_usb(&Key::Char('r'), &p);
    assert!(a.devel.usb.report().is_some(), "the check ran against the port's env");
    assert!(a.devel.usb.engine.is_some());
    // without an env from the port the page falls back to the made-up machine and still checks
    *p.usb_env.lock().unwrap() = None;
    let mut b = app_on(Tab::Developer);
    b.devel.usb.sync = true;
    b.handle_usb(&Key::Char('r'), &p);
    assert!(b.devel.usb.report().is_some());
    let _ = env;
}

#[test]
fn the_two_switches_save_in_the_envs_config_and_are_audited() {
    let (mut a, p, env) = setup(true, "usb-switch");
    let before = env.config();
    a.handle_usb(&Key::Char('f'), &p);
    a.handle_usb(&Key::Char('m'), &p);
    let after = env.config();
    assert_eq!(after.fixed_pair, !before.fixed_pair);
    assert_eq!(after.allow_more, !before.allow_more);
    let audit = p.audited();
    assert_eq!(audit.len(), 2);
    assert!(audit.iter().all(|l| l.0 == "directlink.config"));
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_authorize_pair_or_switch() {
    let (mut a, p, env) = setup(false, "usb-deny");
    let before = env.config();
    for c in ['z', 'p', 's', 'f', 'm'] {
        a.handle_usb(&Key::Char(c), &p);
    }
    assert_eq!(env.config(), before);
    assert!(p.audited().iter().all(|l| l.0 == "settings.denied"), "{:?}", p.audited());
    assert!(!a.devel.usb.code_focus, "no pairing code asked for");
    // anyone may look again and watch the port
    a.handle_usb(&Key::Char('r'), &p);
    assert!(a.devel.usb.report().is_some());
}

#[test]
fn authorizing_is_audited_and_the_page_draws_at_several_sizes() {
    let (mut a, p, _env) = setup(true, "usb-draw");
    a.handle_usb(&Key::Char('z'), &p);
    assert_eq!(p.audited(), vec![("directlink.authorize".to_string(), "approve the Thunderbolt device on the cable".to_string())]);
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_usb(g, r, s, &p));
        assert!(!g.layout_log.texts.is_empty(), "{w}x{h}");
    }
}
