//! The `displays` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_core_api::MonitorInfo;

fn mon(id: &str, pct: u8, chosen: bool) -> MonitorInfo {
    MonitorInfo { id: Some(id.into()), label: format!("Screen {id}"), connector: "DP-1".into(), percent: Ok(pct), chosen }
}

#[test]
fn a_person_who_is_not_an_administrator_is_refused_and_it_is_audited() {
    let p = FakeDevicePort::new(false, "disp-deny");
    *p.monitors.lock().unwrap() = vec![mon("a", 50, false)];
    let mut a = app_on(Tab::Displays);
    a.handle_displays(&Key::Char('e'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("administrators")));
    assert_eq!(p.audited(), vec![("settings.denied".to_string(), Tab::Displays.label().to_string())]);
    assert!(!a.disp.mons_looked, "nothing was asked of the monitors");
}

#[test]
fn looking_choosing_and_dimming_a_monitor_are_audited_and_show_what_it_read_back() {
    let p = FakeDevicePort::new(true, "disp-ddc");
    let mut a = app_on(Tab::Displays);
    a.handle_displays(&Key::Char('b'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("Press e first")));
    a.handle_displays(&Key::Char('e'), &p);
    assert!(a.status().is_some_and(|s| s.0.contains("No external monitor")), "an empty list says why");
    *p.monitors.lock().unwrap() = vec![mon("a", 50, false), mon("b", 80, false)];
    a.handle_displays(&Key::Char('e'), &p);
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("2 monitor(s)")));
    a.handle_displays(&Key::Char('u'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("Choose a monitor")));
    a.handle_displays(&Key::Char('b'), &p);
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("Monitor a is chosen")));
    a.handle_displays(&Key::Char('u'), &p);
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("60%")));
    a.handle_displays(&Key::Char('j'), &p);
    a.handle_displays(&Key::Char('j'), &p);
    assert_eq!(p.monitors.lock().unwrap()[0].percent, Ok(40), "10 down twice from 60");
    assert_eq!(
        p.audited(),
        vec![
            ("settings.display.monitor_choose".to_string(), "a".to_string()),
            ("settings.display.monitor_brightness".to_string(), "60%".to_string()),
            ("settings.display.monitor_brightness".to_string(), "50%".to_string()),
            ("settings.display.monitor_brightness".to_string(), "40%".to_string()),
        ]
    );
    // b goes on to the next monitor, then to none
    a.handle_displays(&Key::Char('b'), &p);
    assert!(p.monitors.lock().unwrap()[1].chosen);
    a.handle_displays(&Key::Char('b'), &p);
    assert!(a.status().is_some_and(|s| s.0.contains("No monitor is chosen")));
}

#[test]
fn a_monitor_that_refuses_shows_the_reason_and_audits_nothing() {
    let p = FakeDevicePort::new(true, "disp-refuse");
    *p.monitors.lock().unwrap() = vec![mon("a", 50, true)];
    let mut a = app_on(Tab::Displays);
    a.handle_displays(&Key::Char('e'), &p);
    *p.monitor_error.lock().unwrap() = Some("the screen did not answer".into());
    a.handle_displays(&Key::Char('u'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("did not answer")));
    a.handle_displays(&Key::Char('b'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("did not answer")));
    assert!(p.audited().is_empty());
}

#[test]
fn the_screen_features_switch_goes_round_in_this_machines_data_folder() {
    let p = FakeDevicePort::new(true, "disp-switch");
    let mut a = app_on(Tab::Displays);
    let first = crate::memgate::read_switch(&p.data_dir());
    a.handle_displays(&Key::Char('s'), &p);
    let next = crate::memgate::read_switch(&p.data_dir());
    assert_ne!(first, next);
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains(next.label())));
}

#[test]
fn the_page_draws_the_memory_line_of_the_fake_at_several_sizes() {
    let p = FakeDevicePort::new(true, "disp-draw");
    *p.mem.lock().unwrap() = crate::memgate::MemFacts { total: 8 << 30, available: 6 << 30 };
    let mut a = app_on(Tab::Displays);
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_displays(g, r, s, &p));
        let (line, _) = a.disp_gate_on(&p);
        assert!(!line.is_empty());
        assert!(g.layout_log.texts.iter().any(|t| t.3.contains("One picture on every screen") || t.3.contains("drives each display")), "{w}x{h}: the page says how the displays are driven");
    }
}
