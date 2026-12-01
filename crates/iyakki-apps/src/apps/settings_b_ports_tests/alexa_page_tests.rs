//! The `alexa_page` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::alexa;

fn set_up(p: &FakeB) {
    std::fs::write(p.dir.join(alexa::CONFIG_FILE), r#"{"client_id":"id1","product_id":"p1"}"#).unwrap();
}

#[test]
fn with_no_owner_product_the_switch_and_the_card_refuse_in_words() {
    let p = FakeB::new(true, temp_dir("b-al-closed"));
    let mut a = app_on("b-al-closed-app", Tab::Alexa);
    a.handle_alexa(&Key::Char('o'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("no client id")));
    a.handle_alexa(&Key::Char('C'), &p);
    assert!(!a.has_modal(), "no card for a product that does not exist");
    assert!(!alexa::load(&p.dir).enabled && p.audited().is_empty());
}

#[test]
fn the_switch_is_for_administrators_and_a_change_is_audited() {
    let p = FakeB::new(false, temp_dir("b-al-switch"));
    set_up(&p);
    let mut a = app_on("b-al-switch-app", Tab::Alexa);
    a.handle_alexa(&Key::Char('o'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("administrator")));
    assert!(!alexa::load(&p.dir).enabled);
    p.admin.store(true, Ordering::SeqCst);
    a.handle_alexa(&Key::Char('o'), &p);
    assert!(alexa::load(&p.dir).enabled);
    assert_eq!(p.audited(), vec![("settings.alexa".to_string(), "switched on".to_string())]);
}

#[test]
fn the_card_starts_on_no_a_yes_is_kept_and_taking_it_back_asks_nothing() {
    let p = FakeB::new(false, temp_dir("b-al-consent"));
    set_up(&p);
    let mut a = app_on("b-al-consent-app", Tab::Alexa);
    a.handle_alexa(&Key::Char('C'), &p);
    assert!(a.has_modal());
    let no = SettingsApp::alexa_consent_form();
    a.alexa_consent_submit(&p, &no);
    assert!(alexa::consent_date(&p.dir, "amy").is_none(), "Enter alone never agrees");
    let mut yes = SettingsApp::alexa_consent_form();
    yes.set_choice(0, 1);
    a.alexa_consent_submit(&p, &yes);
    assert!(alexa::consent_date(&p.dir, "amy").is_some());
    a.handle_alexa(&Key::Char('C'), &p);
    assert!(alexa::consent_date(&p.dir, "amy").is_none());
    let acts: Vec<String> = p.audited().into_iter().map(|(_, s)| s).collect();
    assert_eq!(acts, vec!["consent given for the voice", "consent taken back"]);
}

#[test]
fn the_page_draws_at_five_sizes_with_the_rows_the_fake_shows() {
    let p = FakeB::new(true, temp_dir("b-al-draw"));
    let mut a = app_on("b-al-draw-app", Tab::Alexa);
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_alexa(&mut g, r, 1.0, &p);
    }
    assert!(a.alexa_row_text(&p, a.alexa_rows()[0]).1.contains("Alexa"));
}
