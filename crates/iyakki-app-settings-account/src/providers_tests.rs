//! The Secret providers panel on the in-memory port: the list, the add form with its masked token, the order check then store then save then audit, a refusal at
//! each step, the remove question, the polled test, and a person who is not an administrator.

use super::kit_tests::*;
use crate::ports::*;
use crate::providers::{valid_provider_id, SecretProvidersPanel};
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const TOKEN: &str = "hvs.CAESIJ-very-secret-token";

fn pv(admin: bool) -> (MemProviders, H<SecretProvidersPanel>) {
    let m = MemProviders::new(admin);
    let h = host(SecretProvidersPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn spec(alias: &str) -> ProviderSpec {
    ProviderSpec { alias: alias.into(), kind: ProviderKind::Hashicorp, addr: "https://vault.example.com:8200".into(), mount: "secret".into(), namespace: Some("team".into()), token_ref: format!("vault:{alias}-token") }
}

fn yes(h: &mut H<SecretProvidersPanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_is_listed_for_everyone_and_its_tool_never_returns_a_token() {
    let p = SecretProvidersPanel::new(Box::new(MemProviders::new(false)));
    assert_eq!((p.id(), p.port()), ("secretproviders", "SecretProvidersPort"));
    assert!(!p.gate().admin_only);
    assert!(!p.tool_specs()[0].ask && p.tool_specs()[0].description.contains("never a token"));
    assert!(valid_provider_id("corp-vault_2") && !valid_provider_id("1corp") && !valid_provider_id("Corp") && !valid_provider_id(""));
}

#[test]
fn the_list_shows_each_provider_with_its_type_address_mount_and_namespace() {
    let (m, mut h) = pv(true);
    assert!(has_text(&h.record(), "No provider yet"));
    m.add(spec("corp"));
    m.add(ProviderSpec { alias: "ops".into(), kind: ProviderKind::Onepassword, addr: "https://op.example.com".into(), mount: String::new(), namespace: None, token_ref: "vault:ops-token".into() });
    let l = h.record();
    assert!(has_text(&l, "https://vault.example.com:8200, mount secret, namespace team") && has_text(&l, "HashiCorp"), "{:?}", l.texts());
    assert!(has_text(&l, "ops") && has_text(&l, "1Password") && has_text(&l, "https://op.example.com"));
    tap(&mut h, "corp");
    assert!(has_text(&h.record(), "ext:corp/<path>#<field>"));
}

#[test]
fn adding_checks_then_stores_the_token_then_saves_then_audits_the_alias_only() {
    let (m, mut h) = pv(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("corp"), None, Some("https://vault.example.com:8200"), Some(TOKEN), Some("secret"), Some("team")]);
    assert_eq!(m.tokens(), vec![("corp-token".to_string(), TOKEN.to_string())], "the token reached the port once");
    let saved = m.providers();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].token_ref, "vault:corp-token");
    assert_eq!(saved[0].namespace.as_deref(), Some("team"));
    assert_eq!(m.audited(), vec![("vault.system.set".to_string(), "corp-token".to_string()), ("settings.secret_provider.save".to_string(), "corp".to_string())]);
    let l = h.record();
    assert!(has_text(&l, "corp") && has_text(&l, "HashiCorp"));
    assert!(!everything(&l).contains(TOKEN), "the token is not in the frame");
    assert!(!format!("{saved:?}").contains(TOKEN));
    assert!(h.app.p.status().unwrap().1.contains("Saved secret provider"));
}

#[test]
fn the_token_is_dots_while_it_is_typed() {
    let (_m, mut h) = pv(true);
    key(&mut h, 'a');
    for _ in 0..3 {
        h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    }
    type_text(&mut h, TOKEN);
    assert!(!everything(&h.record()).contains(TOKEN));
}

#[test]
fn a_bad_alias_or_address_is_refused_before_any_token_is_stored() {
    let (m, mut h) = pv(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("1bad"), None, Some("https://x"), Some(TOKEN), None, None]);
    assert!(has_text(&h.record(), "Alias: lowercase letters"));
    fill_again(&mut h, &[Some("good"), None, Some("http://insecure"), None, None, None]);
    assert!(has_text(&h.record(), "must start with https://"));
    assert!(m.tokens().is_empty() && m.providers().is_empty() && m.audited().is_empty(), "nothing stored, nothing saved");
    assert!(!everything(&h.record()).contains(TOKEN));
}

#[test]
fn a_refused_token_store_stops_before_the_provider_is_saved() {
    let (m, mut h) = pv(true);
    m.refuse(Some("The system vault is locked. Sign in as an administrator who has access to it."));
    key(&mut h, 'a');
    fill(&mut h, &[Some("corp"), None, Some("https://v.example.com"), Some(TOKEN), None, None]);
    assert!(has_text(&h.record(), "The system vault is locked."));
    assert!(m.providers().is_empty() && m.audited().is_empty());
    assert!(h.app.p.modal_open(), "the form is kept");
}

#[test]
fn removing_asks_first_and_a_no_keeps_the_provider() {
    let (m, mut h) = pv(true);
    m.add(spec("corp"));
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Remove secret provider \u{201C}corp\u{201D}?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.providers().len(), 1);
    key(&mut h, 'd');
    yes(&mut h);
    assert!(m.providers().is_empty());
    assert!(h.app.p.status().unwrap().1.contains("Removed `corp`."));
}

#[test]
fn a_test_is_started_and_its_result_is_read_on_the_next_beat() {
    let (m, mut h) = pv(false);
    m.add(spec("corp"));
    key(&mut h, 't');
    assert_eq!(m.tests(), vec!["corp".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Testing corp"));
    h.tick(5);
    assert!(h.app.p.status().unwrap().1.contains("Testing corp"), "no result yet");
    m.finish_test("corp", Ok(()));
    h.tick(10);
    assert_eq!(h.app.p.status().unwrap(), &(true, "corp: reachable, token accepted".to_string()));
    key(&mut h, 't');
    m.finish_test("corp", Err("403 forbidden".into()));
    h.tick(15);
    assert_eq!(h.app.p.status().unwrap(), &(false, "corp: 403 forbidden".to_string()));
}

#[test]
fn a_person_who_is_not_an_administrator_can_test_but_not_add_or_remove() {
    let (m, mut h) = pv(false);
    m.add(spec("corp"));
    key(&mut h, 'a');
    assert!(!h.app.p.modal_open() && h.app.p.status().unwrap().1.contains("Only an administrator"));
    key(&mut h, 'd');
    assert!(!h.app.p.modal_open());
    let l = h.record();
    assert!(!has_text(&l, "Add provider") && !has_text(&l, "Delete") && has_text(&l, "Test"));
    assert!(m.providers().len() == 1 && m.tokens().is_empty());
}

#[test]
fn escape_closes_the_form_then_leaves_and_the_page_draws_at_five_sizes() {
    let (_m, mut h) = pv(true);
    key(&mut h, 'a');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    for size in SIZES {
        let (m, mut h) = pv(true);
        m.add(spec("corp"));
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'a');
        let l = h.record();
        assert!(has_text(&l, "Add external secret provider") && big_enough(&l), "{size:?}");
    }
}
