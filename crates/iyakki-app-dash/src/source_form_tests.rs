//! F-SDK-3032 (added 2026-12-02): adding and editing a data source from a form made from the kind's fields, and the chat tools. Secrets are vault references only.
//! To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-3032. Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::dash::{DashPort, MemDash, SourceDraft};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

use super::edit_tests::{app, asked, has_control, has_text, host, press, tap};
use super::*;

fn typed(h: &mut Host<DashApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

#[test]
fn a_source_is_added_in_two_steps_the_kind_and_name_then_the_kinds_own_fields() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open_sources();
    assert!(has_control(&h.record(), "Add data source"));
    tap(&mut h, "Add data source");
    assert!(h.app.wants_keyboard());
    // step one: the kind and the name; a name is required
    let l = h.record();
    assert!(has_text(&l, "Kind") && has_text(&l, "Name"), "{:?}", l.texts());
    tap(&mut h, "Next");
    assert!(has_text(&h.record(), "Kind"), "still the first step: a name is required");
    typed(&mut h, "Garden prom");
    tap(&mut h, "Next");
    // step two: the fields of the kind, from the engine's description
    let l = h.record();
    assert!(has_text(&l, "Address") && has_text(&l, "Timeout") && has_text(&l, "Token"), "{:?}", l.texts());
    typed(&mut h, "http://prom.garden:9090");
    tap(&mut h, "Save the data source");
    assert_eq!(asked(&mem, "save_source"), vec!["save_source new prometheus".to_string()]);
    assert!(h.app.status().is_some_and(|s| s.1), "{:?}", h.app.status());
    assert!(!h.app.wants_keyboard());
    assert!(has_text(&h.record(), "Garden prom"), "the new source is in the list: {:?}", h.record().texts());
    let saved = mem.saved_source("prometheus").expect("saved under a new id");
    assert_eq!(saved.name, "Garden prom");
    assert!(saved.values.contains(&("url".to_string(), "http://prom.garden:9090".to_string())) && saved.secrets.is_empty());
}

#[test]
fn a_secret_field_takes_a_vault_reference_and_a_typed_secret_is_refused_in_words_with_the_form_kept() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open_sources();
    tap(&mut h, "Add data source");
    typed(&mut h, "Garden prom");
    tap(&mut h, "Next");
    typed(&mut h, "http://prom.garden:9090");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "hunter2");
    tap(&mut h, "Save the data source");
    assert!(h.app.wants_keyboard(), "the form stays open so the person can fix it");
    assert!(has_text(&h.record(), "vault reference"), "{:?}", h.record().texts());
    assert!(mem.saved_source("prometheus").is_none());
    // the secret is never in the picture the app draws once it was refused
    assert!(!h.record().texts().iter().any(|t| t.contains("hunter2") && !t.contains("vault")), "{:?}", h.record().texts());
    for _ in 0..7 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "uvault:garden-token");
    tap(&mut h, "Save the data source");
    let saved = mem.saved_source("prometheus").expect("saved now");
    assert_eq!(saved.secrets, vec![("token".to_string(), "uvault:garden-token".to_string())]);
    assert!(!format!("{saved:?}").contains("hunter2"));
}

#[test]
fn a_source_of_the_persons_own_is_changed_from_its_current_values() {
    let mem = MemDash::demo();
    mem.seed_source_draft(SourceDraft { id: "prom".into(), kind: "prometheus".into(), name: "Prometheus (lab)".into(), values: vec![("url".into(), "http://prom.lab:9090".into())], secrets: vec![("token".into(), "uvault:lab-token".into())] });
    let mut h = host(&mem);
    h.app.open_sources();
    press(&mut h, UiKey::Down);
    tap(&mut h, "Edit data source");
    let l = h.record();
    assert!(has_text(&l, "Prometheus (lab)") && has_text(&l, "http://prom.lab:9090") && has_text(&l, "uvault:lab-token"), "{:?}", l.texts());
    // the name is the first field: change it
    for _ in 0..16 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "Lab prom");
    tap(&mut h, "Save the data source");
    assert_eq!(asked(&mem, "save_source"), vec!["save_source prom".to_string()]);
    let saved = mem.saved_source("prom").unwrap();
    assert_eq!((saved.name.as_str(), saved.secrets.len()), ("Lab prom", 1));
    assert!(saved.values.contains(&("url".to_string(), "http://prom.lab:9090".to_string())), "what was not touched stays");
}

#[test]
fn a_port_with_no_kinds_shows_no_add_button_and_the_chat_tools_list_the_kinds_and_save_after_asking() {
    let mut bare = MemDash::demo();
    bare.set_kinds(Vec::new());
    let mut h = host(&bare);
    h.app.open_sources();
    assert!(!has_control(&h.record(), "Add data source"));
    let (mut a, mem) = app();
    let specs = crate::chat_tools::tool_specs();
    assert!(specs.iter().any(|t| t.name == "dash_source_kinds" && !t.ask), "listing the kinds only reads");
    assert!(specs.iter().any(|t| t.name == "dash_source_save" && t.ask), "saving a source asks");
    let kinds = a.run_tool("dash_source_kinds", "{}").unwrap();
    assert!(kinds.contains("prometheus") && kinds.contains("Address") && kinds.contains("vault reference"), "{kinds}");
    let ok = a.run_tool("dash_source_save", r#"{"kind":"prometheus","name":"From chat","values":{"url":"http://prom.chat:9090"},"secrets":{"token":"uvault:chat-token"}}"#).unwrap();
    assert!(ok.contains("From chat"), "{ok}");
    assert_eq!(asked(&mem, "save_source"), vec!["save_source new prometheus".to_string()]);
    // a secret that is not a reference is refused with the port's own sentence and nothing is saved
    let e = a.run_tool("dash_source_save", r#"{"kind":"prometheus","name":"Bad","values":{"url":"http://x:1"},"secrets":{"token":"hunter2"}}"#).unwrap_err();
    assert!(e.contains("vault reference"), "{e}");
    assert!(!e.contains("hunter2"), "the refusal never repeats the secret: {e}");
}
