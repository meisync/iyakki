//! The `developer` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use std::sync::atomic::Ordering;

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_and_it_is_audited() {
    let p = FakeDevicePort::new(false, "dev-deny");
    let mut a = app_on(Tab::Developer);
    for c in ['K', 'Y', 'U', 'R', 'W', 'e'] {
        a.handle_developer(&Key::Char(c), &p);
    }
    assert!(!p.dev.core_on.load(Ordering::SeqCst) && !p.dev.relay_on.load(Ordering::SeqCst));
    assert!(!p.ui_socket.load(Ordering::SeqCst) && !p.resume_switch.load(Ordering::SeqCst) && !p.settings_get().wasm_tiles);
    assert!(p.dev.called().is_empty());
    assert!(p.audited().iter().all(|l| l.0 == "settings.denied"));
}

#[test]
fn the_core_contract_the_ui_socket_the_resume_and_the_wasm_switches_save_and_are_audited() {
    let p = FakeDevicePort::new(true, "dev-switches");
    let mut a = app_on(Tab::Developer);
    a.handle_developer(&Key::Char('K'), &p);
    assert!(p.dev.core_on.load(Ordering::SeqCst));
    a.handle_developer(&Key::Char('U'), &p);
    assert!(p.ui_socket.load(Ordering::SeqCst));
    a.handle_developer(&Key::Char('R'), &p);
    assert!(p.resume_switch.load(Ordering::SeqCst));
    a.handle_developer(&Key::Char('W'), &p);
    assert!(p.settings_get().wasm_tiles && p.wasm_tiles_enabled());
    assert_eq!(
        p.audited(),
        vec![
            ("settings.developer".to_string(), "core contract on".to_string()),
            ("settings.developer".to_string(), "ui socket on".to_string()),
            ("settings.developer".to_string(), "resume after restart on".to_string()),
            ("settings.wasm_tiles".to_string(), "on".to_string()),
        ]
    );
    // pressing again switches them off
    for c in ['K', 'U', 'R', 'W'] {
        a.handle_developer(&Key::Char(c), &p);
    }
    assert!(!p.dev.core_on.load(Ordering::SeqCst) && !p.ui_socket.load(Ordering::SeqCst) && !p.resume_switch.load(Ordering::SeqCst) && !p.settings_get().wasm_tiles);
}

#[test]
fn busy_settings_stop_the_wasm_switch_and_nothing_is_audited_for_it() {
    let p = FakeDevicePort::new(true, "dev-busy");
    p.busy.store(true, Ordering::SeqCst);
    let mut a = app_on(Tab::Developer);
    a.handle_developer(&Key::Char('W'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("busy")));
    assert!(p.audited().is_empty());
}

#[test]
fn the_relay_needs_an_address_before_it_goes_on_and_a_refusal_shows() {
    let p = FakeDevicePort::new(true, "dev-relay");
    let mut a = app_on(Tab::Developer);
    a.handle_developer(&Key::Char('Y'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("relay's address")));
    assert!(p.audited().is_empty());
    *p.dev.relay_address.lock().unwrap() = "relay.example:443".into();
    a.handle_developer(&Key::Char('Y'), &p);
    assert!(p.dev.relay_on.load(Ordering::SeqCst));
    assert_eq!(p.audited(), vec![("settings.developer".to_string(), "relay on".to_string())]);
    *p.dev.refuse.lock().unwrap() = Some("the owner's policy does not allow this".into());
    a.handle_developer(&Key::Char('Y'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("policy")));
    assert!(p.dev.relay_on.load(Ordering::SeqCst), "a refused change leaves it as it was");
    assert_eq!(p.audited().len(), 1);
}

#[test]
fn switching_developer_mode_off_is_audited() {
    let p = FakeDevicePort::new(true, "dev-off");
    p.dev.on.store(true, Ordering::SeqCst);
    let mut a = app_on(Tab::Developer);
    a.handle_developer(&Key::Char('e'), &p);
    assert!(!p.dev.on.load(Ordering::SeqCst));
    assert_eq!(p.audited(), vec![("devmode.off".to_string(), "switched off in Settings".to_string())]);
}

#[test]
fn the_page_draws_off_and_on_at_several_sizes() {
    let p = FakeDevicePort::new(true, "dev-draw");
    *p.addresses.lock().unwrap() = vec![("eth0".into(), "192.168.1.5".into())];
    let mut a = app_on(Tab::Developer);
    for on in [false, true] {
        p.dev.on.store(on, Ordering::SeqCst);
        for (w, h) in SIZES {
            let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_developer(g, r, s, &p));
            assert!(!g.layout_log.texts.is_empty(), "{w}x{h} on={on}");
        }
    }
}
