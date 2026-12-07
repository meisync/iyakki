//! The Documents (RAG), Order of found passages, Skills and Model router panels on the in-memory ports: the retrieval settings move in steps the port keeps
//! inside their limits, a backend's credential goes to the port once, indexing is a job, a skill is added from the clipboard, a form or a file and a shared
//! one only by someone who may, and every change of the router asks on a card first and is applied only after the yes.

use super::kit_tests::*;
use crate::rag::RagPanel;
use crate::ragorder::RagOrderPanel;
use crate::router::RouterPanel;
use crate::skills::SkillsPanel;
use crate::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::event::UiKey;

const KEY: &str = "qd-CANARY-token-8841";
const SKILL: &str = "---\nname: tidy-notes\ndescription: Tidy my notes\ntriggers: tidy, notes\n---\nDo it.\n";

fn rag(admin: bool) -> (MemRag, H<RagPanel>) {
    let m = MemRag::new(admin);
    let h = host(crate::rag::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn order(admin: bool) -> (MemRagOrder, H<RagOrderPanel>) {
    let m = MemRagOrder::new(admin);
    let h = host(crate::ragorder::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn skills(admin: bool) -> (MemSkills, H<SkillsPanel>) {
    let m = MemSkills::new(admin);
    let h = host(crate::skills::panel(Box::new(m.clone())), TALL);
    (m, h)
}

// UX words (lane W1, rows 34-35): a router page with no models says what to do, in plain words.
#[test]
fn the_router_with_no_models_says_to_add_a_provider_first() {
    let (m, mut h) = router(true);
    m.clear_models();
    assert!(has_text(&h.record(), "none yet, add a provider first"), "{:?}", h.record().texts());
    key(&mut h, 'r');
    assert!(h.app.p.status().unwrap().1.contains("There are no models yet. Add a provider first."), "{:?}", h.app.p.status());
}

fn router(admin: bool) -> (MemRouter, H<RouterPanel>) {
    let m = MemRouter::new(admin);
    let h = host(crate::router::panel(Box::new(m.clone())), TALL);
    (m, h)
}

// ---- Documents (RAG) ----

#[test]
fn the_retrieval_settings_and_the_knowledge_base_are_read_through_the_port() {
    let (_m, mut h) = rag(true);
    let l = h.record();
    assert!(has_text(&l, "Chunk size: 800") && has_text(&l, "Overlap: 100") && has_text(&l, "Results: 5"));
    assert!(has_text(&l, "shared") && has_text(&l, "3 docs, 40 chunks") && has_text(&l, "2 without vectors"));
    assert!(has_text(&l, "choose Add backend"));
}

#[test]
fn the_steps_move_the_settings_and_the_port_keeps_them_in_their_limits() {
    let (m, mut h) = rag(true);
    tap(&mut h, "Increase Chunk size");
    assert_eq!(m.now().chunk, 900);
    tap(&mut h, "Increase Results");
    tap(&mut h, "Increase Overlap");
    let s = m.now();
    assert_eq!((s.top_k, s.overlap), (6, 120));
    for _ in 0..12 {
        tap(&mut h, "Decrease Chunk size");
    }
    let s = m.now();
    assert_eq!(s.chunk, 100);
    assert!(s.overlap < 50, "the overlap follows the chunk down: {}", s.overlap);
    assert!(m.audited().iter().all(|(a, _)| a == "settings.rag") && !m.audited().is_empty());
}

#[test]
fn a_person_who_is_not_an_administrator_changes_no_setting_but_indexes_their_documents() {
    let (m, mut h) = rag(false);
    let l = h.record();
    assert!(action_of(&l, "Increase Chunk size").is_none() && action_of(&l, "Add backend").is_none());
    key(&mut h, '=');
    assert!(m.audited().contains(&("settings.denied".to_string(), "Documents".to_string())));
    assert_eq!(m.now().chunk, 800);
    tap(&mut h, "Index documents");
    assert!(has_text(&h.record(), "Working: indexing documents"));
    m.finish(Ok("user/amy: 2 new document(s) indexed (3 files scanned in docs).".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "2 new document(s) indexed") && !has_text(&h.record(), "Working:"));
    tap(&mut h, "Re-embed");
    assert!(has_text(&h.record(), "Working: re-embedding documents"));
}

#[test]
fn a_backend_is_added_with_a_credential_that_goes_to_the_port_once() {
    let (m, mut h) = rag(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("team-qdrant"), None, Some("ftp://nope"), Some("docs"), Some(KEY)]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "must start with http"));
    fill_again(&mut h, &[Some("team-qdrant"), None, Some("http://q.example:6333"), Some("docs"), Some(KEY)]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.keys(), vec![KEY.to_string()]);
    let l = h.record();
    assert!(has_text(&l, "team-qdrant") && has_text(&l, "Qdrant") && has_text(&l, "On"));
    assert!(m.audited().contains(&("settings.external.save".to_string(), "team-qdrant".to_string())));
    assert!(!everything(&l).contains(KEY));
    for (a, d) in m.audited() {
        assert!(!a.contains(KEY) && !d.contains(KEY));
    }
}

#[test]
fn a_backend_is_tested_as_a_job_switched_off_and_removed_after_asking() {
    let (m, mut h) = rag(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("b1"), None, Some("http://b1.example"), Some("c"), Some("")]);
    tap(&mut h, "Test backend (b1)");
    assert!(has_text(&h.record(), "Working: testing backend b1"));
    m.finish(Err("b1: connection refused".into()));
    beat(&mut h);
    assert!(!h.app.p.status().unwrap().0 && has_text(&h.record(), "connection refused"));
    tap(&mut h, "b1 on/off");
    assert!(!m.now().backends[0].enabled);
    tap(&mut h, "More (b1)");
    tap(&mut h, "Delete (b1)");
    assert!(has_text(&h.record(), "Remove backend"));
    tap(&mut h, "Remove");
    assert!(m.now().backends.is_empty());
}

#[test]
fn the_order_page_opens_from_a_button() {
    let (_m, mut h) = rag(true);
    tap(&mut h, "Order of found passages");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("ragorder".into())));
}

// ---- Order of found passages ----

#[test]
fn graph_rag_and_the_scorer_are_switches_audited_with_what_they_became() {
    let (m, mut h) = order(true);
    tap(&mut h, "Graph RAG");
    tap(&mut h, "In-house scorer");
    assert_eq!((m.now().graph, m.now().mode.as_str()), (true, "Lexical"));
    assert!(m.audited().contains(&("settings.rag".to_string(), "graph on".to_string())));
    assert!(m.audited().contains(&("settings.rag".to_string(), "rerank Lexical".to_string())));
    let l = h.record();
    assert!(has_text(&l, "Graph RAG") && has_text(&l, "An in-house scorer looks at the question's words"));
    key(&mut h, 'O');
    fill(&mut h, &[Some("rerank-1")]);
    assert_eq!((m.now().mode.as_str(), m.now().model.as_str()), ("Model", "rerank-1"));
    assert!(m.audited().contains(&("settings.rag".to_string(), "rerank Model rerank-1".to_string())));
    key(&mut h, 'O');
    fill(&mut h, &[Some("")]);
    assert_eq!(m.now().mode, "Off");
}

#[test]
fn a_person_who_is_not_an_administrator_reads_the_order_and_changes_nothing() {
    let (m, mut h) = order(false);
    assert!(has_text(&h.record(), "Off") && action_of(&h.record(), "Graph RAG").is_none());
    key(&mut h, 'g');
    assert!(!m.now().graph);
    assert_eq!(m.audited(), vec![("settings.denied".to_string(), "Order of found passages".to_string())]);
    tap(&mut h, "Open Documents");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("rag".into())));
}

// ---- Skills ----

#[test]
fn a_skill_is_added_from_the_clipboard_and_audited_with_its_scope_and_name() {
    let (m, mut h) = skills(true);
    assert!(has_text(&h.record(), "No skills yet"));
    tap(&mut h, "Add from the clipboard");
    assert!(h.app.p.status().unwrap().1.contains("clipboard is empty"));
    m.set_clipboard(SKILL);
    tap(&mut h, "Add from the clipboard");
    assert_eq!(m.names(), vec![("tidy-notes".to_string(), false)]);
    assert!(m.audited().contains(&("skills.add".to_string(), "user:tidy-notes".to_string())));
    let l = h.record();
    assert!(has_text(&l, "Saved user skill `tidy-notes`.") && has_text(&l, "Triggers: tidy, notes") && has_text(&l, "Do it."));
}

#[test]
fn a_skill_is_written_in_a_form_or_imported_from_a_file_the_person_may_read() {
    let (m, mut h) = skills(true);
    key(&mut h, 'a');
    fill(&mut h, &[Some("write-mail"), Some("Draft mail"), Some("mail, draft"), Some("Keep it short."), None]);
    assert_eq!(m.names(), vec![("write-mail".to_string(), false)]);
    m.put_file("/home/amy/skill.md", SKILL);
    key(&mut h, 'i');
    fill(&mut h, &[Some("/etc/shadow"), None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "you may not read this"));
    fill_again(&mut h, &[Some("/home/amy/skill.md"), None]);
    assert!(m.names().contains(&("tidy-notes".to_string(), false)));
}

#[test]
fn the_shared_skills_are_for_those_who_may_and_everyone_else_is_refused_and_audited() {
    let (m, mut h) = skills(false);
    m.set_clipboard(SKILL);
    assert!(action_of(&h.record(), "Share the clipboard").is_none());
    key(&mut h, 'C');
    assert!(h.app.p.status().unwrap().1.contains("may not edit the shared skills"));
    assert!(m.names().is_empty());
    assert!(m.audited().contains(&("settings.denied".to_string(), "skills.shared".to_string())));
    let (m, mut h) = skills(true);
    m.set_clipboard(SKILL);
    tap(&mut h, "Share the clipboard");
    assert_eq!(m.names(), vec![("tidy-notes".to_string(), true)]);
    assert!(m.audited().contains(&("skills.add".to_string(), "shared:tidy-notes".to_string())));
}

#[test]
fn deleting_a_skill_asks_first_and_is_audited() {
    let (m, mut h) = skills(true);
    m.set_clipboard(SKILL);
    tap(&mut h, "Add from the clipboard");
    tap(&mut h, "More (tidy-notes)");
    tap(&mut h, "Delete (tidy-notes)");
    assert!(has_text(&h.record(), "Delete the user skill"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.names().len(), 1);
    tap(&mut h, "More (tidy-notes)");
    tap(&mut h, "Delete (tidy-notes)");
    tap_last(&mut h, "Delete");
    assert!(m.names().is_empty());
    assert!(m.audited().contains(&("skills.delete".to_string(), "user:tidy-notes".to_string())));
}

#[test]
fn a_person_without_the_skills_permission_sees_a_line_that_says_so() {
    let (m, mut h) = skills(false);
    m.forbid();
    let l = h.record();
    assert!(has_text(&l, "Skills are not enabled for your account") && action_of(&l, "Write a skill").is_none());
    key(&mut h, 'a');
    assert!(!h.app.p.modal_open());
    let p = crate::skills::panel(Box::new(MemSkills::new(true)));
    assert_eq!(p.summary().as_deref(), Some("0 skill(s)"));
}

// ---- Model router ----

#[test]
fn the_router_page_shows_the_rules_the_models_and_which_are_too_far() {
    let (_m, mut h) = router(true);
    let l = h.record();
    assert!(has_text(&l, "Router") && has_text(&l, "network or closer") && has_text(&l, "200000 tokens, 60 calls"));
    assert!(has_text(&l, "local-ollama/llama3") && has_text(&l, "Usable") && has_text(&l, "Too far"));
    assert!(has_text(&l, "cheapest") && has_text(&l, "Your script, 420 bytes"));
}

#[test]
fn a_change_asks_on_a_card_and_nothing_is_changed_until_the_yes() {
    let (m, mut h) = router(true);
    tap(&mut h, "Router");
    assert!(has_text(&h.record(), "Turn the model router on?"));
    press(&mut h, UiKey::Esc);
    assert!(m.applied().is_empty(), "turned down: nothing changed");
    tap(&mut h, "Router");
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied(), vec![RouterChange::Enabled(true)]);
    assert!(m.audited().iter().any(|(a, _)| a == "settings.router"));
    assert!(switch_on(&h.record(), "Router"));
}

#[test]
fn a_models_role_cost_place_and_use_each_ask_with_the_sentence_of_the_old_page() {
    let (m, mut h) = router(true);
    tap(&mut h, "More (local-ollama/llama3)");
    tap(&mut h, "Role (local-ollama/llama3)");
    assert!(has_text(&h.record(), "local-ollama/llama3: use it as both?"));
    tap(&mut h, "Yes, change it");
    tap(&mut h, "More (local-ollama/llama3)");
    tap(&mut h, "Cost (local-ollama/llama3)");
    tap(&mut h, "Yes, change it");
    tap(&mut h, "More (local-ollama/llama3)");
    tap(&mut h, "Where it runs (local-ollama/llama3)");
    assert!(has_text(&h.record(), "local-ollama/llama3: it runs on network?"));
    tap(&mut h, "Yes, change it");
    tap(&mut h, "local-ollama/llama3 on/off");
    assert!(has_text(&h.record(), "stop using it for the router?"));
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied().len(), 4);
    assert_eq!(m.applied()[0], RouterChange::Role("local-ollama/llama3".into(), "both".into()));
    assert_eq!(m.applied()[3], RouterChange::ModelEnabled("local-ollama/llama3".into(), false));
}

#[test]
fn the_budget_is_checked_on_the_form_and_asks_with_its_numbers() {
    let (m, mut h) = router(true);
    key(&mut h, 'b');
    fill(&mut h, &[None, None, None, None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Nothing changed."));
    fill_again(&mut h, &[Some("0"), None, None, None]);
    assert!(has_text(&h.record(), "need at least 1"));
    fill_again(&mut h, &[Some("300000"), None, None, Some("9")]);
    assert!(has_text(&h.record(), "need at least 1"), "rounds 0 to 5");
    fill_again(&mut h, &[Some("300000"), None, None, Some("4")]);
    assert!(has_text(&h.record(), "Limit a run to 300000 tokens and 60 calls, 3 tries and 4 rounds"));
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied(), vec![RouterChange::Budget([300_000, 60, 3, 4])]);
}

#[test]
fn a_strategy_is_chosen_from_a_list_and_a_script_is_read_in_full_before_it_is_added() {
    let (m, mut h) = router(true);
    key(&mut h, 's');
    assert_eq!(h.app.p.modals().pick_rows(), ["default", "cheapest"]);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Use the strategy cheapest to decide which model takes each step?"));
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied(), vec![RouterChange::Strategy("cheapest".into())]);
    m.put_file("/home/amy/pick.js", "function decide(input) { return 0; }");
    key(&mut h, 'a');
    fill(&mut h, &[Some("default"), Some("/home/amy/pick.js")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "lowercase letters, digits"));
    fill_again(&mut h, &[Some("picker"), Some("/home/amy/pick.js")]);
    let l = h.record();
    assert!(has_text(&l, "The script picker (36 bytes)") && has_text(&l, "function decide(input)") && has_text(&l, "no file, network or program access"));
    assert_eq!(m.applied().len(), 1, "reading is not adding");
    tap(&mut h, "Add this script");
    assert!(has_text(&h.record(), "Add the strategy script picker? It is tried on a sample first."));
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied()[1], RouterChange::AddScript("picker".into(), "function decide(input) { return 0; }".into()));
}

#[test]
fn a_script_can_be_turned_down_after_reading_and_removed_after_asking() {
    let (m, mut h) = router(true);
    m.put_file("/home/amy/pick.js", "x");
    key(&mut h, 'a');
    fill(&mut h, &[Some("picker"), Some("/home/amy/pick.js")]);
    key(&mut h, 'n');
    assert!(action_of(&h.record(), "Add this script").is_none());
    key(&mut h, 'x');
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Remove the strategy script cheapest?"));
    tap(&mut h, "Yes, change it");
    assert_eq!(m.applied(), vec![RouterChange::RemoveScript("cheapest".into())]);
    key(&mut h, 'x');
    assert!(h.app.p.status().unwrap().1.contains("no scripts of yours"));
}

#[test]
fn a_run_in_progress_is_shown_and_cancelled_and_a_refusal_is_said() {
    let (m, mut h) = router(true);
    m.set_progress(Some("step 2 of 5: planner is asked"));
    let l = h.record();
    assert!(has_text(&l, "A run is going on") && has_text(&l, "step 2 of 5"));
    tap(&mut h, "Cancel the run");
    assert!(has_text(&h.record(), "cancelled after the model call that is running") && action_of(&h.record(), "Cancel the run").is_none());
    m.refuse(Some("the router is busy"));
    key(&mut h, 'o');
    tap(&mut h, "Yes, change it");
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("busy"));
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_change_the_router() {
    let (m, mut h) = router(false);
    key(&mut h, 'o');
    assert!(!h.app.p.modal_open() && m.applied().is_empty());
    assert!(m.audited().contains(&("settings.denied".to_string(), "Model router".to_string())));
    assert!(crate::router::panel(Box::new(MemRouter::new(false))).gate().admin_only);
}

/// Whether the switch with this name is drawn on.
fn switch_on(l: &iyakki_ui_sdk::list::DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, h) if h.name == name && h.state & iyakki_ui_sdk::canvas::Hit::CHECKED != 0))
}
