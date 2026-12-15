//! The Models and Gemini panels on the in-memory ports: the list and the choices are read through the port, a provider is added with a key that goes to the
//! port once and nowhere else, the model choosers set the right role and audit it, an administrator-only change is refused (and audited) for anyone else,
//! a test is a job read on the heartbeat, and the consent of Gemini is asked, kept and taken back.

use super::kit_tests::*;
use crate::gemini::GeminiPanel;
use crate::models::ModelsPanel;
use crate::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

const KEY: &str = "sk-CANARY-4417-never-shown";

fn models(admin: bool) -> (MemModels, H<ModelsPanel>) {
    let m = MemModels::new(admin);
    let h = host(crate::models::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn gem(admin: bool) -> (MemGemini, H<GeminiPanel>) {
    let m = MemGemini::new(admin);
    let h = host(crate::gemini::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn clean(texts: &[String], m: &[(String, String)], secret: &str) {
    for t in texts {
        assert!(!t.contains(secret), "a secret is on screen or in a sentence: {t}");
    }
    for (a, d) in m {
        assert!(!a.contains(secret) && !d.contains(secret), "a secret is in an audit line: {a} {d}");
    }
}

#[test]
fn the_list_and_the_choices_are_read_through_the_port() {
    let (_m, mut h) = models(true);
    let l = h.record();
    assert!(has_text(&l, "Chat model") && has_text(&l, "none selected") && has_text(&l, "Embeddings: built-in") && action_of(&l, "Tool routing for everyone").is_some());
    assert!(has_text(&l, "local-ollama") && has_text(&l, "openai") && has_text(&l, "Key stored"));
    tap(&mut h, "local-ollama");
    assert!(has_text(&h.record(), "http://localhost:11434"), "the address is in the details");
    let p = crate::models::panel(Box::new(MemModels::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("models", "ModelsPort", "Models"));
    assert!(p.summary().unwrap().contains("No AI model"));
}

// ---- Lane K2: the group "Try without a key" is listed read-only, with its state; no page of its own and nothing here changes it -------------------------

// ---- Lane K3 (2026-12-03): with no provider, a Claude Code or Copilot login is said in words; "No model providers yet" only when there is truly nothing.

#[test]
fn k3_no_provider_with_a_login_says_what_is_signed_in_and_does_not_read_as_a_failure() {
    let m = MemModels::new(true);
    m.clear_providers();
    m.set_signed_in(vec!["Claude Code".into()]);
    let mut h = host(crate::models::panel(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Signed in: Claude Code"), "the login is named");
    assert!(!has_text(&l, "No model providers yet"), "a login is not an absence");
}

#[test]
fn k3_no_provider_and_no_login_still_says_there_are_no_model_providers() {
    let m = MemModels::new(true);
    m.clear_providers();
    let mut h = host(crate::models::panel(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "No model providers yet"));
    assert!(!has_text(&l, "Signed in"));
}

#[test]
fn the_keyless_group_is_listed_read_only_with_the_state_and_where_to_change_it() {
    let m = MemModels::new(true);
    m.set_keyless(vec![
        KeylessRow { name: "Kilo AI Gateway".into(), state: "on, 150 of 200 requests left this hour".into() },
        KeylessRow { name: "OVHcloud AI Endpoints".into(), state: "off".into() },
    ]);
    let mut h = host(crate::models::panel(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Try without a key"), "the group has its heading");
    assert!(has_text(&l, "Kilo AI Gateway") && has_text(&l, "on, 150 of 200 requests left this hour") && has_text(&l, "OVHcloud AI Endpoints"));
    tap(&mut h, "Kilo AI Gateway");
    assert!(has_text(&h.record(), "Try a free model") && has_text(&h.record(), "keyless_disable"), "the details say where it is turned on and withdrawn");
    let l = h.record();
    // read only: no control of this group changes anything
    for name in ["Turn on", "Withdraw"] {
        assert!(action_of(&l, name).is_none(), "{name} is not a button here");
    }
    assert!(m.audited().is_empty());
    // a port that lists none (an older core) shows no group
    let (_m2, mut h2) = models(true);
    assert!(!has_text(&h2.record(), "Try without a key"));
}

#[test]
fn a_person_who_is_not_an_administrator_sees_no_address_and_no_change_button() {
    let (_m, mut h) = models(false);
    let l = h.record();
    assert!(!has_text(&l, "http://localhost:11434"), "the address is for administrators");
    for name in ["+ Add provider", "Add NVIDIA NIM", "Edit", "Delete", "API key", "Token price"] {
        assert!(action_of(&l, name).is_none(), "{name} is not offered");
    }
    assert!(action_of(&l, "Test (local-ollama)").is_some() && action_of(&l, "Tool routing for me").is_some());
}

#[test]
fn adding_a_provider_sends_the_key_to_the_port_once_and_audits_the_name_only() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    let l = h.record();
    assert!(has_text(&l, "Add model provider") && has_text(&l, "API key"));
    fill(&mut h, &[Some("work-openai"), None, Some("https://api.example.com/v1"), Some(KEY), None]);
    assert!(m.provider_ids().contains(&"work-openai".to_string()));
    assert_eq!(m.keys(), vec![("work-openai".to_string(), KEY.to_string())]);
    let l = h.record();
    assert!(has_text(&l, "work-openai"));
    let audited = m.audited();
    assert!(audited.iter().any(|(a, d)| a == "settings.provider.save" && d.contains("work-openai")), "{audited:?}");
    clean(&[everything(&l), h.app.p.status().unwrap().1], &audited, KEY);
    assert!(!everything(&h.record()).contains(KEY));
}

#[test]
fn a_name_that_exists_is_refused_on_the_form_and_nothing_is_stored() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("openai"), None, None, Some(KEY), None]);
    assert!(h.app.p.modal_open(), "the form stays open with the reason");
    assert!(has_text(&h.record(), "already exists"));
    assert_eq!(m.provider_ids().iter().filter(|i| *i == "openai").count(), 1);
    assert!(m.audited().is_empty());
}

#[test]
fn a_change_by_someone_who_is_not_an_administrator_is_refused_and_audited() {
    let (m, mut h) = models(false);
    key(&mut h, 'a');
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("Only an administrator"));
    assert!(m.audited().contains(&("settings.denied".to_string(), "Models".to_string())));
    key(&mut h, 'p');
    key(&mut h, 'T');
    assert_eq!(m.price(), 0);
    assert_eq!(m.routing_off(), (false, false));
    // each person's own switch is theirs
    key(&mut h, 'r');
    assert_eq!(m.routing_off(), (false, true));
}

#[test]
fn the_chat_model_is_chosen_from_a_list_and_audited() {
    let (m, mut h) = models(true);
    key(&mut h, 'm');
    assert!(h.app.p.modal_open() && h.app.p.modals().is_pick());
    assert_eq!(h.app.p.modals().pick_rows(), vec!["local-ollama/llama3".to_string(), "local-ollama/qwen3".to_string()], "the chosen provider's models");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.chat().as_deref(), Some("local-ollama/qwen3"));
    assert!(m.audited().contains(&("settings.chat_model".to_string(), "local-ollama/qwen3".to_string())));
    assert!(has_text(&h.record(), "Chat model: local-ollama/qwen3"));
    // Esc turns a list down without a change
    key(&mut h, 'm');
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.chat().as_deref(), Some("local-ollama/qwen3"));
}

#[test]
fn the_tidy_model_offers_automatic_first_and_every_provider_s_models() {
    let (m, mut h) = models(true);
    key(&mut h, 'y');
    let rows = h.app.p.modals().pick_rows();
    assert_eq!(rows[0], AUTO);
    assert_eq!(rows.len(), 5);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.tidy().as_deref(), Some("local-ollama/llama3"));
    key(&mut h, 'y');
    press(&mut h, UiKey::Enter);
    assert_eq!(m.tidy(), None, "automatic puts it back");
    assert!(m.audited().iter().any(|(a, d)| a == "settings.tidy_model" && d == "chat model"));
}

/// F-SDK-8901: the model that shortens the Chat's pending messages is chosen here, by every person for themselves (it is their own setting, not the
/// machine's), automatic first, and the choice is audited and shown on the page.
#[test]
fn the_shortening_model_is_chosen_by_any_person_automatic_first_and_audited() {
    for admin in [true, false] {
        let (m, mut h) = models(admin);
        assert!(has_text(&h.record(), "Shortening model") && has_text(&h.record(), "automatic"), "the page says what is used now");
        key(&mut h, 'z');
        let rows = h.app.p.modals().pick_rows();
        assert_eq!(rows[0], AUTO);
        assert!(rows.len() > 1, "the models are listed");
        press(&mut h, UiKey::Down);
        press(&mut h, UiKey::Enter);
        assert_eq!(m.shorten().as_deref(), Some("local-ollama/llama3"), "admin {admin}");
        assert!(has_text(&h.record(), "local-ollama/llama3"));
        assert!(m.audited().iter().any(|(a, d)| a == "settings.shorten_model" && d == "local-ollama/llama3"));
        key(&mut h, 'z');
        press(&mut h, UiKey::Enter);
        assert_eq!(m.shorten(), None, "automatic puts it back");
    }
}

#[test]
fn a_provider_test_is_a_job_read_on_the_heartbeat_and_a_second_one_waits() {
    let (m, mut h) = models(true);
    tap(&mut h, "Test (local-ollama)");
    assert_eq!(m.tests(), vec!["local-ollama".to_string()]);
    assert!(has_text(&h.record(), "Working: testing local-ollama"));
    tap(&mut h, "Test (local-ollama)");
    assert!(h.app.p.status().unwrap().1.contains("Wait until"), "one job at a time");
    m.finish(Ok("local-ollama: 2 models, 40 ms".into()));
    beat(&mut h);
    let l = h.record();
    assert!(has_text(&l, "2 models, 40 ms") && !has_text(&l, "Working:"));
    tap(&mut h, "Test (local-ollama)");
    m.finish(Err("local-ollama: connection refused".into()));
    beat(&mut h);
    let (ok, said) = h.app.p.status().unwrap();
    assert!(!ok && said.contains("connection refused"));
}

#[test]
fn the_nvidia_key_is_checked_stored_once_and_never_shown() {
    let (m, mut h) = models(true);
    key(&mut h, 'N');
    fill(&mut h, &[Some("short")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "starts with nvapi-"));
    let good = format!("nvapi-{}", "x".repeat(30));
    fill_again(&mut h, &[Some(&good)]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.keys(), vec![("nvidia".to_string(), good.clone())]);
    assert!(m.provider_ids().contains(&"nvidia".to_string()));
    let l = h.record();
    clean(&[everything(&l), h.app.p.status().unwrap().1], &m.audited(), &good);
    assert!(m.audited().contains(&("settings.provider.save".to_string(), "nvidia (NVIDIA NIM)".to_string())));
}

/// F-SDK-560: Check my models (NVIDIA only, administrators only) asks first because it spends the person's rate limit, audits, and runs as a job.
#[test]
fn check_my_models_is_for_an_nvidia_provider_asks_first_audits_and_starts_a_job() {
    let (m, mut h) = models(true);
    key(&mut h, 'K');
    assert!(has_text(&h.record(), "NVIDIA NIM provider") && m.checks().is_empty(), "no NVIDIA provider is chosen: nothing starts");
    key(&mut h, 'N');
    fill(&mut h, &[Some(&format!("nvapi-{}", "x".repeat(30)))]);
    m.finish(Ok("nvidia: 12 models".into()));
    h.event(&iyakki_ui_sdk::event::UiEvent::Tick);
    tap(&mut h, "nvidia");
    key(&mut h, 'K');
    assert!(has_text(&h.record(), "Check my models on nvidia") && has_text(&h.record(), "rate limit"));
    press(&mut h, UiKey::Esc);
    assert!(m.checks().is_empty(), "turning the question down starts nothing");
    key(&mut h, 'K');
    tap(&mut h, "Check");
    assert_eq!(m.checks(), vec!["nvidia".to_string()]);
    assert!(m.audited().contains(&("settings.models.check".to_string(), "nvidia".to_string())));
    let (p, mut h2) = models(false);
    key(&mut h2, 'K');
    assert!(p.checks().is_empty(), "a plain user cannot spend the key's rate limit");
}

#[test]
fn the_price_is_a_whole_number_of_cents_and_audited() {
    let (m, mut h) = models(true);
    key(&mut h, 'p');
    fill(&mut h, &[Some("-5")]);
    assert!(h.app.p.modal_open(), "a negative price is refused on the form");
    fill_again(&mut h, &[Some("250")]);
    assert_eq!(m.price(), 250);
    assert!(m.audited().contains(&("settings.token_price".to_string(), "250".to_string())));
    assert!(has_text(&h.record(), "250 cents per million tokens"));
}

#[test]
fn removing_a_provider_asks_first_and_turning_one_off_does_not() {
    let (m, mut h) = models(true);
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Remove provider"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.provider_ids().len(), 2);
    key(&mut h, 'x');
    assert!(h.app.p.status().unwrap().1.contains("disabled"));
    key(&mut h, 'd');
    tap(&mut h, "Remove");
    assert_eq!(m.provider_ids(), vec!["openai".to_string()]);
    assert!(m.audited().iter().any(|(a, d)| a == "settings.provider.remove" && d == "local-ollama"));
}

#[test]
fn a_refusal_of_the_port_is_said_on_the_page_and_the_form_keeps_its_words() {
    let (m, mut h) = models(true);
    m.refuse(Some("The settings are busy; try again."));
    key(&mut h, 'a');
    fill(&mut h, &[Some("busy-one"), None, None, None, None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "The settings are busy"));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'x');
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn the_buttons_open_the_pages_of_the_models_that_hold_the_rest() {
    let (_m, mut h) = models(true);
    tap(&mut h, "More (local-ollama)");
    tap(&mut h, "Request options (local-ollama)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("modelopts".into())));
    tap(&mut h, "More (local-ollama)");
    tap(&mut h, "Model host (local-ollama)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("modelhost".into())));
    assert_eq!(h.app.p.take_open(), None, "taken once");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- Gemini ----

#[test]
fn gemini_is_off_and_sends_nothing_until_the_person_says_yes() {
    let (m, mut h) = gem(true);
    let l = h.record();
    assert!(has_text(&l, "EXPERIMENTAL") && has_text(&l, "Nothing sent: no yes yet") && has_text(&l, "not stored"));
    tap(&mut h, "Test");
    assert!(h.app.p.modal_open(), "a test without a yes opens the consent card");
    assert_eq!(m.tests_sent(), 0);
}

#[test]
fn a_gemini_key_is_checked_stored_once_and_the_consent_card_follows() {
    let (m, mut h) = gem(true);
    key(&mut h, 'g');
    fill(&mut h, &[Some("too short"), None, None, None, None, None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "does not look like a Gemini key"));
    let good = "AIza-CANARY-0123456789abcdef";
    fill_again(&mut h, &[Some(good), None, None, None, None, None]);
    assert_eq!(m.key().as_deref(), Some(good));
    assert!(has_text(&h.record(), "Send audio and text to Google?"), "the consent card follows the setup");
    let l = h.record();
    clean(&[everything(&l), h.app.p.status().unwrap().1], &m.audited(), good);
    assert!(m.audited().iter().any(|(a, d)| a == "settings.gemini" && d.starts_with("setup: tier free")));
}

#[test]
fn saying_yes_keeps_it_tests_once_and_taking_it_back_asks() {
    let (m, mut h) = gem(true);
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    assert!(m.audited().contains(&("settings.gemini".to_string(), "consent given".to_string())));
    assert_eq!(m.tests_sent(), 1, "the yes is followed by one tiny test");
    assert!(has_text(&h.record(), "Working: asking Google Gemini"));
    m.finish(Ok("Google Gemini answered: OK".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "answered: OK") && has_text(&h.record(), "you said yes on"));
    key(&mut h, 'C');
    assert!(has_text(&h.record(), "Take it back?"));
    tap(&mut h, "Take it back");
    assert!(m.audited().contains(&("settings.gemini".to_string(), "consent taken back".to_string())));
    assert!(has_text(&h.record(), "Nothing sent: no yes yet"));
}

#[test]
fn answering_no_on_the_consent_card_keeps_everything_on_this_computer() {
    let (m, mut h) = gem(true);
    key(&mut h, 'C');
    fill(&mut h, &[None]);
    assert!(h.app.p.status().unwrap().1.contains("nothing is sent"));
    assert_eq!(m.tests_sent(), 0);
    assert!(m.audited().is_empty());
}

#[test]
fn gemini_setup_is_for_administrators_and_a_user_can_still_take_the_yes_back() {
    let (m, mut h) = gem(false);
    assert!(action_of(&h.record(), "Gemini setup").is_none());
    key(&mut h, 'g');
    assert!(!h.app.p.modal_open());
    assert!(m.audited().contains(&("settings.denied".to_string(), "Gemini".to_string())));
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    key(&mut h, 'C');
    tap(&mut h, "Take it back");
    assert!(has_text(&h.record(), "Nothing sent: no yes yet"));
}

// ---- D-SECR-6 addendum (2026-12-12): a key over plain http on the home network needs the person's Allow on a consent card --------------------------------

#[test]
fn a_home_network_http_provider_with_a_key_shows_the_consent_card_and_cancel_saves_nothing() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("homebox"), None, Some("http://192.168.1.20:8000/v1"), Some(KEY), None]);
    let l = h.record();
    assert!(has_text(&l, "Send the key over plain http on your home network?") && has_text(&l, "unencrypted") && has_text(&l, "Allow") && has_text(&l, "Cancel"), "the card is shown");
    assert!(!m.provider_ids().contains(&"homebox".to_string()), "nothing is saved before Allow");
    tap(&mut h, "Cancel");
    assert!(!m.provider_ids().contains(&"homebox".to_string()) && m.keys().is_empty(), "Cancel saves nothing and stores no key");
    assert!(m.audited().iter().all(|(a, _)| a != PLAIN_HTTP_AUDIT_ACTION), "no consent line for a Cancel");
    assert!(h.app.p.status().unwrap().1.contains("nothing was saved"));
}

#[test]
fn allow_saves_the_provider_and_audits_the_provider_and_never_the_key() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("homebox"), None, Some("http://192.168.1.20:8000/v1"), Some(KEY), None]);
    tap(&mut h, "Allow");
    assert!(m.provider_ids().contains(&"homebox".to_string()));
    assert_eq!(m.keys(), vec![("homebox".to_string(), KEY.to_string())]);
    let audited = m.audited();
    assert!(audited.iter().any(|(a, d)| a == PLAIN_HTTP_AUDIT_ACTION && d.contains("homebox")), "{audited:?}");
    clean(&[everything(&h.record()), h.app.p.status().unwrap().1], &audited, KEY);
}

#[test]
fn an_https_or_keyless_provider_shows_no_consent_card() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("secure"), None, Some("https://192.168.1.20/v1"), Some(KEY), None]);
    assert!(!h.app.p.modal_open() && m.provider_ids().contains(&"secure".to_string()));
    key(&mut h, 'a');
    fill(&mut h, &[Some("nokey"), None, Some("http://192.168.1.20:8000/v1"), None, None]);
    assert!(m.provider_ids().contains(&"nokey".to_string()));
}

// ---- F-SDK-9660 (2026-12-13): the provider's Type is a searchable dropdown --------------------------------------------------------------------------------

#[test]
fn the_provider_type_is_a_searchable_dropdown_typing_filters_and_enter_takes_the_match() {
    let (m, mut h) = models(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("pick-me")]);
    let l = h.record();
    assert!(action_of(&l, "Type").is_some(), "the Type box is one control");
    assert!(action_of(&l, "Previous Type").is_none() && action_of(&l, "Next Type").is_none(), "no arrows: a dropdown");
    h.event(&UiEvent::Text("open".into()));
    let l = h.record();
    assert!(action_of(&l, "Option OpenAI").is_some(), "the list shows what holds the typed letters");
    assert!(action_of(&l, "Option Ollama").is_none() && action_of(&l, "Option Lemonade").is_none(), "and nothing else");
    h.event(&UiEvent::Key(UiKey::Enter));
    // the pick keeps the keyboard on the Type box: Enter walks to the address, the key, the model, and the last one saves
    fill(&mut h, &[None, None, None, None]);
    assert!(!h.app.p.modal_open(), "saved");
    let row = ModelsPort::providers(&m).into_iter().find(|p| p.id == "pick-me").expect("the provider was added");
    assert_eq!(row.kind, "OpenAI", "the kind is the one picked from the filtered list");
}
