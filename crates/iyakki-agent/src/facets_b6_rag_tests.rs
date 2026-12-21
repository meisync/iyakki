//! KI-37301: the research the core runs for a program that reaches it over the UI socket (the core owns the model and does the loop).

use std::sync::Mutex;

use crate::agenticrag_tests::{pas, Model, Scripted};
use iyakki_shared::agenticrag::Stop;

#[test]
fn the_core_runs_the_research_loop_with_its_own_model_keeps_the_run_audits_it_and_says_what_it_does() {
    let dir = crate::testdir::unique("ragremote", "run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let retr = Scripted::new(|_| vec![pas("mine:a1#0", "keys.md", "The key is kept in the vault under ops.", 0.9)]);
    let model = Model::new(|kind, _| match kind {
        "plan" => Ok("[\"where is the key kept\"]".into()),
        "grade" => Ok("{\"1\":\"relevant\"}".into()),
        _ => Ok("The key is kept in the vault [1].".into()),
    });
    let store = iyakki_shared::ragtools::LedgerStore::open(&dir, "ann");
    let audit: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let said: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let l = super::research_in_core(&retr, &model, &store, &|a, d| audit.lock().unwrap().push(format!("{a} {d}")), "Where is the key kept?", 5, &mut |s| said.lock().unwrap().push(s.to_string()));
    assert!(l.searches >= 1, "a search was made: {}", l.searches);
    assert!(l.model_calls >= 1, "the model was called: {}", l.model_calls);
    assert_eq!(l.stop, Stop::Sufficient, "{:?}", l.notes);
    assert!(l.answer.contains("vault"), "{}", l.answer);
    assert_eq!(store.runs().len(), 1, "the run is kept in the person's ledger");
    let a = audit.lock().unwrap().clone();
    assert!(a.iter().any(|x| x.starts_with("rag.research") && !x.contains("Where is the key")), "one audit line, no question text: {a:?}");
    assert!(said.lock().unwrap().len() >= 2, "progress: a start line and an end line");
    let _ = std::fs::remove_dir_all(&dir);
}
