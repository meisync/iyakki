//! The Kept app data panel on the made-up core (F-SDK-9905): the list with sizes, the typed-name delete, a wrong word, and the sizes of the page. To remove: delete this file with
//! `kept.rs`.

use super::kit_tests::*;
use crate::kept::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

fn kept() -> Vec<KeptRoot> {
    vec![
        KeptRoot { app: "notes".into(), folders: vec![("document".into(), 2048), ("cache".into(), 0)] },
        KeptRoot { app: "mail".into(), folders: vec![("document".into(), 5 << 20)] },
    ]
}

fn panel(admin: bool) -> (MemKept, H<KeptPanel>) {
    let m = MemKept::new(kept(), admin);
    let h = host(KeptPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_page_lists_each_kept_folder_with_its_size_and_the_non_empty_folders_and_summarises_itself() {
    let (_m, mut h) = panel(false);
    let l = h.record();
    assert!(has_text(&l, "2.0 KB (document 2.0 KB)"), "{:?}", l.texts());
    assert!(has_text(&l, "5.0 MB (document 5.0 MB)") && !has_text(&l, "cache empty"));
    let p = KeptPanel::new(Box::new(MemKept::new(kept(), false)));
    assert_eq!((p.id(), p.port(), p.summary().unwrap().as_str()), ("kept", "KeptRootsPort", "2 kept, 5.0 MB"));
    assert!(p.tool_specs().iter().any(|t| t.name == "kept_data_delete" && t.ask) && p.tool_specs().iter().any(|t| t.name == "kept_data_status" && !t.ask));
    let empty = KeptPanel::new(Box::new(MemKept::new(vec![], false)));
    assert_eq!(empty.summary().unwrap(), "Nothing kept");
}

#[test]
fn deleting_for_good_asks_for_the_name_typed_a_wrong_word_deletes_nothing_and_the_right_one_does_and_is_audited() {
    let (m, mut h) = panel(false);
    tap(&mut h, "More (notes)");
    tap(&mut h, "Delete for good (notes)");
    let l = h.record();
    assert!(has_text(&l, "Type notes to confirm") && has_text(&l, "There is no way back"), "{:?}", l.texts());
    fill(&mut h, &[Some("mail")]);
    assert_eq!(m.kept().len(), 2, "a wrong word deletes nothing");
    assert!(has_text(&h.record(), "Type the app's name") || has_text(&h.record(), "Type notes"), "the form stays open with the reason");
    fill_again(&mut h, &[Some("notes")]);
    assert_eq!(m.kept().iter().map(|k| k.app.as_str()).collect::<Vec<_>>(), ["mail"]);
    assert!(has_text(&h.record(), "Deleted what was kept for notes."));
    assert_eq!(*m.audit.lock().unwrap(), vec![("appdata.kept.delete".to_string(), "notes".to_string())], "the line names the app and nothing it held");
}

#[test]
fn x_asks_too_a_no_changes_nothing_and_an_empty_list_says_so() {
    let (m, mut h) = panel(false);
    key(&mut h, 'x');
    assert!(has_text(&h.record(), "Type notes to confirm"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.kept().len(), 2);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "Esc leaves the page once the question is gone");
    let h2 = host(KeptPanel::new(Box::new(MemKept::new(vec![], false))), TALL);
    let mut h2 = h2;
    assert!(has_text(&h2.record(), "No app data is kept."));
    assert!(KeptPanel::new(Box::new(MemKept::new(vec![], false))).status().is_none());
}

#[test]
fn sizes_are_said_in_words_and_the_page_fits_every_size() {
    assert_eq!((size_words(0).as_str(), size_words(5).as_str(), size_words(1536).as_str(), size_words(3 << 30).as_str()), ("empty", "5 bytes", "1.5 KB", "3.0 GB"));
    draw_at_all_sizes(&|| KeptPanel::new(Box::new(MemKept::new(kept(), false))));
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its own tools ----

#[test]
fn the_kept_tools_list_the_folders_and_delete_one_only_with_the_name_the_person_typed() {
    let m = MemKept::new(kept(), false);
    let mut p = KeptPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("kept_data_status", "{}").unwrap();
    assert!(said.contains("notes: 2.0 KB (document 2.0 KB)") && said.contains("mail: 5.0 MB"), "{said}");
    assert!(p.run_tool("kept_data_delete", r#"{"app":"notes","confirm":"nope"}"#).is_err(), "a wrong word deletes nothing (the port checks it)");
    assert!(p.run_tool("kept_data_delete", r#"{"app":"notes"}"#).is_err(), "no typed confirmation: refused before the port");
    assert_eq!(m.kept().len(), 2);
    assert!(m.audit.lock().unwrap().is_empty(), "a refusal is not audited as a deletion");
    let said = p.run_tool("kept_data_delete", r#"{"app":"notes","confirm":"notes"}"#).unwrap();
    assert!(said.contains("Deleted what was kept for notes"), "{said}");
    assert_eq!(m.kept().len(), 1);
    assert_eq!(m.audit.lock().unwrap().last().unwrap(), &("appdata.kept.delete".to_string(), "notes".to_string()), "the same audit line as the page: the app's name, never its content");
    assert!(p.run_tool("kept_data_delete", r#"{"app":"gone","confirm":"gone"}"#).unwrap_err().contains("Nothing is kept"));
    let mut empty = KeptPanel::new(Box::new(MemKept::new(vec![], false)));
    assert!(empty.run_tool("kept_data_status", "{}").unwrap().contains("No app data is kept"));
}

// ---- F-SDK-9571 (test first): the usage block of the page ----

fn uses() -> Vec<AppUse> {
    vec![AppUse { app: "mail".into(), used: 3000, limit: Some(64 << 20) }, AppUse { app: "notes".into(), used: 100, limit: None }]
}

#[test]
fn the_page_draws_the_space_each_apps_folder_uses_with_its_limit_asking_the_core_once() {
    let m = MemKept::new(kept(), false).with_usage(Ok(uses()));
    let mut h = host(KeptPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Space used by each app's folder"), "{:?}", l.texts());
    assert!(has_text(&l, "mail: 2.9 KB of 64.0 MB") && has_text(&l, "notes: 100 bytes (no limit)"), "{:?}", l.texts());
    h.record();
    h.record();
    assert_eq!(m.usage_calls(), 1, "the page does not call the core on every frame");
    key(&mut h, 'r');
    h.record();
    assert_eq!(m.usage_calls(), 2, "r asks again");
    assert_eq!(use_line(&uses()[0]), "mail: 2.9 KB of 64.0 MB");
}

#[test]
fn a_core_that_does_not_answer_is_said_in_words_with_a_retry_and_an_empty_answer_says_nothing_is_kept_in_folders() {
    let m = MemKept::new(kept(), false).with_usage(Err("not served over the UI socket".into()));
    let mut h = host(KeptPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "The core did not answer: not served over the UI socket"), "{:?}", l.texts());
    assert!(!has_text(&l, "No app keeps data in a folder of its own yet."), "an unanswered call is never shown as none");
    let _m = m.with_usage(Ok(uses()));
    tap(&mut h, "Retry");
    let l = h.record();
    assert!(has_text(&l, "mail: 2.9 KB of 64.0 MB") && !has_text(&l, "did not answer"), "{:?}", l.texts());
    let mut h2 = host(KeptPanel::new(Box::new(MemKept::new(vec![], false).with_usage(Ok(vec![])))), TALL);
    assert!(has_text(&h2.record(), "No app keeps data in a folder of its own yet."));
}
