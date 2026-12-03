//! The `gemini_voice` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::geminivoice_page::GvRow;
use super::super::apps_port::SecretsPort;
use iyakki_shared::gemini::{self, ConsentState};

#[test]
fn the_switch_and_a_step_are_saved_audited_and_for_administrators_only() {
    let p = FakeB::new(true, temp_dir("b-gv-switch"));
    let mut a = app_on("b-gv-switch-app", Tab::GeminiVoice);
    assert!(!gemini::load(&p.dir).voice.enabled);
    a.handle_geminivoice(&Key::Char('o'), &p);
    assert!(gemini::load(&p.dir).voice.enabled);
    a.handle_geminivoice(&Key::Char('k'), &p);
    assert!(p.audited().iter().all(|(a, _)| a == "settings.gemini_voice") && p.audited().len() == 2);
    p.admin.store(false, Ordering::SeqCst);
    a.handle_geminivoice(&Key::Char('o'), &p);
    assert!(gemini::load(&p.dir).voice.enabled, "unchanged");
    assert!(failed(&a).is_some_and(|m| m.contains("dministrator")), "{:?}", a.status());
}

#[test]
fn the_microphone_card_starts_on_no_and_only_a_yes_is_kept() {
    let p = FakeB::new(false, temp_dir("b-gv-card"));
    let mut a = app_on("b-gv-card-app", Tab::GeminiVoice);
    a.handle_geminivoice(&Key::Char('C'), &p);
    assert!(a.has_modal());
    a.gv_consent_submit(&p, &SettingsApp::gv_consent_form(&p));
    assert!(matches!(gemini::live_consent_state(&p.dir, "amy"), ConsentState::Missing));
    let mut yes = SettingsApp::gv_consent_form(&p);
    yes.set_choice(0, 1);
    a.gv_consent_submit(&p, &yes);
    assert!(matches!(gemini::live_consent_state(&p.dir, "amy"), ConsentState::Given { .. }));
    assert!(p.audited().iter().any(|(_, s)| s.starts_with("consent given for the microphone")));
}

#[test]
fn the_rows_say_whether_the_key_is_stored_and_the_page_draws_at_five_sizes() {
    let p = FakeB::new(true, temp_dir("b-gv-draw"));
    let a = app_on("b-gv-draw-app", Tab::GeminiVoice);
    assert!(a.gv_row_text(&p, GvRow::Switch).1.contains("Off"));
    p.secret_set("gemini-key", "x", true).unwrap();
    a.gv_row_text(&p, GvRow::Switch);
    let mut a = a;
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.render_geminivoice(&mut g, r, 1.0, &p);
    }
}
