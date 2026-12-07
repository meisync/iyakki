//! The `gemini_card` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::SecretsPort;
use iyakki_shared::gemini::{self, ConsentState};

fn setup_form(a: &mut SettingsApp, p: &FakeB) -> Form {
    a.gem_open_setup(p);
    match a.modal.take() {
        Some(Modal::Form(FormKind::GeminiSetup, f)) => f,
        _ => panic!("the setup card did not open"),
    }
}

const KEY: &str = "AIzaSyFAKE-KEY-0123456789abcdef";

#[test]
fn setup_stores_the_key_by_name_saves_the_choices_audits_and_asks_for_the_yes() {
    let p = FakeB::new(true, temp_dir("b-gm-setup"));
    let mut a = app_on("b-gm-setup-app", Tab::Models);
    let mut f = setup_form(&mut a, &p);
    f.set_value(0, KEY);
    f.set_choice(4, 1);
    let next = a.gem_submit(&p, &mut f);
    assert!(matches!(next, Some(Modal::Form(FormKind::GeminiConsent, _))), "no yes yet: the consent card follows");
    assert!(p.secret_has_ref(gemini::KEY_REF), "the key is in the vault");
    let s = p.settings_get();
    assert!(s.chat.as_ref().is_some_and(|m| m.provider == gemini::PROVIDER_ID));
    let acts: Vec<String> = p.audited().into_iter().map(|(a, _)| a).collect();
    assert_eq!(acts, vec!["vault.system.set", "settings.gemini"]);
    assert!(!p.audited().iter().any(|(_, s)| s.contains(KEY)), "the key is never in the audit log");
}

#[test]
fn a_short_key_a_locked_vault_and_a_person_who_is_not_an_administrator_change_nothing() {
    let p = FakeB::new(true, temp_dir("b-gm-bad"));
    let mut a = app_on("b-gm-bad-app", Tab::Models);
    let mut f = setup_form(&mut a, &p);
    f.set_value(0, "short");
    assert!(matches!(a.gem_submit(&p, &mut f), Some(Modal::Form(FormKind::GeminiSetup, g)) if g.error.as_deref().is_some_and(|e| e.contains("does not look like"))));
    f.set_value(0, KEY);
    p.vault_locked.store(true, Ordering::SeqCst);
    assert!(matches!(a.gem_submit(&p, &mut f), Some(Modal::Form(FormKind::GeminiSetup, g)) if g.error.as_deref().is_some_and(|e| e.contains("vault is locked"))));
    assert!(p.settings_get().providers.is_empty() && p.audited().is_empty());
    p.admin.store(false, Ordering::SeqCst);
    assert!(a.gem_submit(&p, &mut f).is_none());
    assert!(p.audited().iter().any(|(a, _)| a == "settings.denied"));
}

#[test]
fn the_yes_is_a_person_s_card_and_taking_it_back_is_audited() {
    let p = FakeB::new(true, temp_dir("b-gm-yes"));
    let mut a = app_on("b-gm-yes-app", Tab::Models);
    assert_eq!(SettingsApp::gem_chip(&p).0, "nothing sent: no yes yet");
    let no = SettingsApp::gem_consent_form(&p);
    a.gem_consent_submit(&p, &no);
    assert!(matches!(gemini::consent_state(&p.dir, "amy"), ConsentState::Missing));
    let mut yes = SettingsApp::gem_consent_form(&p);
    yes.set_choice(0, 1);
    a.gem_consent_submit(&p, &yes);
    assert!(matches!(gemini::consent_state(&p.dir, "amy"), ConsentState::Given { .. }));
    assert_eq!(SettingsApp::gem_chip(&p).0, "sends to Google: you said yes");
    a.gem_revoke(&p);
    assert!(matches!(gemini::consent_state(&p.dir, "amy"), ConsentState::Missing));
    assert!(p.audited().iter().any(|(_, s)| s == "consent taken back"));
}

#[test]
fn the_test_request_waits_for_the_yes_and_then_goes_through_the_port() {
    let p = FakeB::new(true, temp_dir("b-gm-test"));
    let mut a = app_on("b-gm-test-app", Tab::Models);
    a.gem_test(&p);
    assert!(matches!(a.modal, Some(Modal::Form(FormKind::GeminiConsent, _))), "no yes: the card, nothing sent");
    a.modal = None;
    gemini::grant(&p.dir, "amy").unwrap();
    *p.ping_answer.lock().unwrap() = Err("429 quota".into());
    a.gem_test(&p);
    assert!(a.is_busy(), "the request runs as a job");
    let cx = cx_with_admin_store("b-gm-test-cx");
    let mut n = 0;
    while a.is_busy() && n < 2_000_000 {
        a.handle(&Event::Tick, &cx);
        n += 1;
        std::thread::yield_now();
    }
    assert!(failed(&a).is_some_and(|m| m.contains("429")), "{:?}", a.status());
}
