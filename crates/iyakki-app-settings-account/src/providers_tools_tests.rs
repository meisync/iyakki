//! F-SDK-2900 (lane W9, test first): the Secret providers page and the Encrypted home page run their tools through `SettingsPanel::run_tool` over the
//! in-memory ports. Reads answer at once and never show a token. Closing the encrypted folder is for administrators; the steps that take a password or a
//! key are done on the page, and the assistant is told so in words.

use super::kit_tests::*;
use crate::enchome::EncHomePanel;
use crate::ports::*;
use crate::providers::SecretProvidersPanel;
use iyakki_settings_panel::SettingsPanel;

#[test]
fn secret_providers_status_answers_and_the_unknown_tool_is_refused() {
    let m = MemProviders::new(true);
    let mut h = host(SecretProvidersPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let s = p.run_tool("secret_providers_status", "{}").unwrap();
    assert!(!s.is_empty() && s.contains("never in the chat"), "{s}");
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn encrypted_home_status_reads_and_the_password_steps_are_said_to_be_on_the_page() {
    let m = MemEncHome::new();
    let mut h = host(EncHomePanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let s = p.run_tool("encrypted_home_status", "{}").unwrap();
    assert!(!s.is_empty());
    let why = p.run_tool("encrypted_home_create", "{}").unwrap_err();
    assert!(why.contains("on the page"), "{why}");
    assert!(p.run_tool("encrypted_home_unlock", "{}").unwrap_err().contains("on the page"));
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn closing_the_encrypted_folder_is_for_administrators_only() {
    // The in-memory encrypted home is never an administrator (its is_admin is false), so this is the refusal path.
    let m = MemEncHome::new();
    let mut h = host(EncHomePanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    let who = p.run_tool("encrypted_home_lock", "{}").unwrap_err();
    assert!(who.contains("administrator"), "{who}");
}
