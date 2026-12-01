//! The `app_events` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_core_api::appevents::AppEvents;

fn p_with_two_registrations(tag: &str) -> FakeB {
    let p = FakeB::new(true, temp_dir(tag));
    p.events.grant("notes", "events.network");
    p.events.grant("notes", "events.power");
    p.events.register("amy", "notes", "connectivity.changed", "").unwrap();
    p.events.register("amy", "notes", "peers.changed", "").unwrap();
    p
}

#[test]
fn the_switch_goes_through_the_core_and_is_audited_by_names() {
    let p = p_with_two_registrations("b-ev-switch");
    let mut a = app_on("b-ev-switch-app", Tab::AppEvents);
    assert_eq!(SettingsApp::appevents_len(&p), 2);
    a.handle_appevents(&Key::Enter, &p);
    assert!(!SettingsApp::appevents_rows(&p)[0].enabled);
    assert_eq!(p.audited(), vec![("appevents.switch".to_string(), "notes connectivity.changed off".to_string())]);
    assert!(said(&a).is_some_and(|m| m.contains("no longer hears connectivity.changed")));
    a.appevents_sub(0, 't', &p);
    assert!(SettingsApp::appevents_rows(&p)[0].enabled);
}

#[test]
fn taking_the_permission_away_ends_what_needed_it_and_is_audited() {
    let p = p_with_two_registrations("b-ev-perm");
    let mut a = app_on("b-ev-perm-app", Tab::AppEvents);
    a.handle_appevents(&Key::Char('p'), &p);
    assert!(said(&a).is_some_and(|m| m.contains("can no longer use events.network")), "{:?}", a.status());
    assert!(p.audited().iter().any(|(a, s)| a == "appevents.permission" && s.contains("events.network taken away")));
    assert!(SettingsApp::appevents_rows(&p).is_empty(), "both registrations needed that scope");
}

#[test]
fn nothing_chosen_and_a_refusal_of_the_core_are_told_in_words() {
    let p = FakeB::new(true, temp_dir("b-ev-none"));
    let mut a = app_on("b-ev-none-app", Tab::AppEvents);
    a.handle_appevents(&Key::Char('t'), &p);
    assert_eq!(failed(&a).as_deref(), Some("Nothing is chosen."));
    a.handle_appevents(&Key::Char('p'), &p);
    assert_eq!(failed(&a).as_deref(), Some("Nothing is chosen."));
    assert!(p.audited().is_empty(), "nothing happened, nothing is audited");
}

#[test]
fn the_page_draws_empty_and_with_rows_at_five_sizes() {
    let empty = FakeB::new(true, temp_dir("b-ev-draw0"));
    let full = p_with_two_registrations("b-ev-draw1");
    let mut a = app_on("b-ev-draw-app", Tab::AppEvents);
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_appevents(&mut g, r, 1.0, &empty);
        let (mut g, r) = blank(w, h);
        a.render_appevents(&mut g, r, 1.0, &full);
        assert!(g.hits.iter().any(|x| x.ev == Event::Sub(0, Key::Char('t'))), "{w}x{h}: the switch of the first row");
    }
}
