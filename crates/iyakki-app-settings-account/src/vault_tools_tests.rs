//! F-SDK-2900 (lane W9, test first): the Vault pages run their tools through `SettingsPanel::run_tool` over the in-memory port. `vault_status` reads the
//! state and never a value; `vault_request` opens the same masked form the page's New button opens, on the person's screen, and the assistant types nothing.

use super::kit_tests::*;
use crate::ports::*;
use crate::vault::{VaultPanel, VaultStatePanel};
use iyakki_settings_panel::SettingsPanel;

#[test]
fn vault_request_opens_the_masked_form_and_checks_the_name_first() {
    let m = MemVault::new(true);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    assert!(!p.modal_open());
    assert!(p.run_tool("vault_request", "{}").is_err(), "a name is needed");
    assert!(p.run_tool("vault_request", r#"{"name":"Bad Name"}"#).is_err(), "names are lowercase");
    assert!(!p.modal_open(), "a refused name opens nothing");
    let said = p.run_tool("vault_request", r#"{"name":"github-token"}"#).unwrap();
    assert!(p.modal_open(), "the form is open on the person's screen");
    assert!(said.contains("form") && said.contains("type"), "{said}");
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn a_system_secret_request_is_for_administrators() {
    let m = MemVault::new(false);
    let mut h = host(VaultPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    let who = p.run_tool("vault_request", r#"{"name":"x","system":true}"#).unwrap_err();
    assert!(who.contains("administrator"), "{who}");
    assert!(!p.modal_open());
}

#[test]
fn vault_status_says_the_state_and_never_a_value() {
    let m = MemVault::new(true);
    let mut h = host(VaultStatePanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let s = p.run_tool("vault_status", "{}").unwrap();
    assert!(s.contains("vault") && (s.contains("locked") || s.contains("open")), "{s}");
    assert!(!s.contains("ghp_"), "no value is ever said");
    assert!(p.run_tool("nothing", "{}").is_err());
}
