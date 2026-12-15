//! KI-1097 `context_intent`: the undo handles the core keeps, and the pure message reading that stays in the program.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::ContextUndo;
use iyakki_shared::contextintent::{detect, Detected, Intent};
use iyakki_ui_rpc::served_context_intent::{detected_ok, Tokens};

fn undo(tag: &str) -> ContextUndo {
    ContextUndo(Arc::new(tag.to_string()))
}

fn tag(u: &ContextUndo) -> String {
    u.0.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn the_owner_gets_the_change_back_once() {
    let mut t = Tokens::default();
    let k = t.issue("ann", Path::new("/w/a"), undo("one"));
    assert_eq!(tag(&t.take(&k, "ann", Path::new("/w/a")).unwrap()), "one");
    assert!(t.take(&k, "ann", Path::new("/w/a")).is_err(), "a handle works once");
    assert!(t.is_empty());
}

#[test]
fn another_account_or_root_is_refused_and_the_handle_stays() {
    let mut t = Tokens::default();
    let k = t.issue("ann", Path::new("/w/a"), undo("one"));
    assert!(t.take(&k, "bob", Path::new("/w/a")).is_err());
    assert!(t.take(&k, "ann", Path::new("/w/b")).is_err());
    assert_eq!(t.len(), 1);
    assert!(t.take(&k, "ann", Path::new("/w/a")).is_ok());
}

#[test]
fn an_unknown_handle_is_refused() {
    let mut t = Tokens::default();
    assert!(t.take("nope", "ann", Path::new("/w/a")).is_err());
}

#[test]
fn handles_differ_and_are_not_a_counter() {
    let mut t = Tokens::default();
    let a = t.issue("ann", Path::new("/w/a"), undo("1"));
    let b = t.issue("ann", Path::new("/w/a"), undo("2"));
    assert_ne!(a, b);
    assert_eq!(a.len(), 32);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn the_table_is_bounded() {
    let mut t = Tokens::default();
    for i in 0..300 {
        t.issue("ann", Path::new("/w/a"), undo(&i.to_string()));
    }
    assert!(t.len() <= 256);
}

#[test]
fn detect_stays_in_the_program() {
    let d = detect("remember that we use pnpm").expect("an add");
    assert!(matches!(d.intent, Intent::Add { .. }));
    assert!(detect("what is the weather").is_none());
}

#[test]
fn a_detected_message_goes_over_the_wire_and_back() {
    let d = detect("remember that we use pnpm").unwrap();
    let back: Detected = serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}

#[test]
fn an_oversized_message_is_refused() {
    let d = Detected { intent: Intent::Add { text: "x".repeat(4001) }, rest: String::new() };
    assert!(detected_ok(&d).is_err());
    let ok = Detected { intent: Intent::List, rest: String::new() };
    assert!(detected_ok(&ok).is_ok());
}
