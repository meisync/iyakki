//! F-SDK-7600 (added 2026-12-02): a NEW secret typed into a masked field of the data source form goes to the vault through the port and the form keeps only the
//! reference it got back. To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-7600. Written first and seen to fail
//! before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::host::Host;

use super::edit_tests::{asked, has_text, host, press, tap, typed};
use super::*;

/// The form of a new prometheus source with the name and the address typed, the cursor on the vault reference field of the token.
fn to_the_token(mem: &MemDash) -> Host<DashApp> {
    let mut h = host(mem);
    h.app.open_sources();
    tap(&mut h, "Add data source");
    typed(&mut h, "Garden prom");
    tap(&mut h, "Next");
    typed(&mut h, "http://prom.garden:9090");
    press(&mut h, UiKey::Tab);
    h
}

/// Nothing the app draws or names holds this text.
fn nowhere(h: &mut Host<DashApp>, secret: &str) {
    let l = h.record();
    assert!(!l.texts().iter().any(|t| t.contains(secret)), "drawn: {:?}", l.texts());
    assert!(!l.a11y().iter().any(|n| n.name.contains(secret) || format!("{n:?}").contains(secret)), "named");
}

#[test]
fn a_new_secret_typed_in_the_masked_field_goes_to_the_vault_and_the_source_keeps_only_the_reference() {
    let mem = MemDash::demo();
    let mut h = to_the_token(&mem);
    assert!(has_text(&h.record(), "new secret"), "a masked field beside the reference: {:?}", h.record().texts());
    press(&mut h, UiKey::Tab);
    typed(&mut h, "hunter2");
    nowhere(&mut h, "hunter2");
    tap(&mut h, "Save the data source");
    let saved = mem.saved_source("prometheus").expect("saved");
    assert_eq!(saved.secrets.len(), 1);
    let r = saved.secrets[0].1.clone();
    assert!(r.starts_with("uvault:"), "{r}");
    assert_eq!(mem.vault_value(&r).as_deref(), Some("hunter2"), "the vault has it");
    assert_eq!(asked(&mem, "new_secret"), vec!["new_secret prometheus token".to_string()], "the call names the field, never the secret");
    for line in mem.asked() {
        assert!(!line.contains("hunter2"), "{line}");
    }
    assert!(!format!("{saved:?}").contains("hunter2"));
    nowhere(&mut h, "hunter2");
    assert!(h.app.status().is_some_and(|s| s.1), "{:?}", h.app.status());
}

#[test]
fn a_refused_vault_keeps_the_form_clears_the_masked_field_and_says_why_without_the_secret() {
    let mem = MemDash::demo();
    mem.deny_vault("Your vault is locked: sign in again with your password.");
    let mut h = to_the_token(&mem);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "hunter2");
    tap(&mut h, "Save the data source");
    assert!(h.app.wants_keyboard(), "the form stays open");
    assert!(has_text(&h.record(), "vault is locked"), "{:?}", h.record().texts());
    assert!(mem.saved_source("prometheus").is_none(), "nothing was saved");
    nowhere(&mut h, "hunter2");
    assert!(!mem.asked().iter().any(|a| a.contains("hunter2")));
}

#[test]
fn a_save_refused_after_the_vault_took_the_secret_keeps_the_reference_not_the_secret() {
    let mem = MemDash::demo();
    mem.deny_save("The data source could not be saved.");
    let mut h = to_the_token(&mem);
    // the save is refused, but the vault already holds the secret
    press(&mut h, UiKey::Tab);
    typed(&mut h, "hunter2");
    tap(&mut h, "Save the data source");
    assert!(h.app.wants_keyboard() && mem.saved_source("prometheus").is_none());
    nowhere(&mut h, "hunter2");
    assert!(has_text(&h.record(), "uvault:"), "the reference is in the reference field now: {:?}", h.record().texts());
    assert_eq!(asked(&mem, "new_secret").len(), 1);
}
