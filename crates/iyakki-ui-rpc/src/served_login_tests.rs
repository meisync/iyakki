//! Unit tests for the approval tickets: the ticketed calls table, the canonical text and hash a ticket binds, and the account-name reader.

use super::*;
use serde_json::json;

#[test]
fn the_ticketed_table_lists_eleven_calls_once_each() {
    assert_eq!(TICKETED.len(), 11);
    let mut pairs: Vec<(&str, &str)> = TICKETED.iter().map(|t| (t.iface, t.method)).collect();
    pairs.sort();
    pairs.dedup();
    assert_eq!(pairs.len(), 11);
}

#[test]
fn a_ticketed_call_names_its_approval_slot_and_its_wire_count() {
    let t = ticketed("PlatformApi", "connect_existing").expect("ticketed");
    assert_eq!((t.approved, t.wire_args), (4, 5));
    let p = ticketed("PackageApi", "install").expect("ticketed");
    assert_eq!((p.approved, p.wire_args), (1, 4));
}

#[test]
fn canon_sorts_object_keys_and_ends_every_list_item_with_a_comma() {
    let mut out = String::new();
    canon(&json!({"b": 1, "a": [true, null]}), &mut out);
    assert_eq!(out, r#"{"a":[true,null,],"b":1,}"#);
}

#[test]
fn canon_writes_a_key_with_its_quotes_escaped() {
    let mut out = String::new();
    canon(&json!({"a\"b": "x"}), &mut out);
    assert_eq!(out, r#"{"a\"b":"x",}"#);
}

#[test]
fn a_hash_ignores_the_approved_flag_and_any_ticket_argument() {
    let tk = ticketed("PlatformApi", "connect_existing").expect("ticketed");
    let plain = json!(["c", "x", "y", "z", false]);
    let approved = json!(["c", "x", "y", "z", true, "ticket-token"]);
    assert_eq!(args_hash(tk, &plain), args_hash(tk, &approved));
}

#[test]
fn a_hash_changes_with_any_other_argument() {
    let tk = ticketed("PlatformApi", "connect_existing").expect("ticketed");
    assert_ne!(args_hash(tk, &json!(["c", "x", "y", "z", false])), args_hash(tk, &json!(["c", "x", "y", "other", false])));
}

#[test]
fn a_hash_binds_the_call_as_well_as_the_arguments() {
    let apply = ticketed("PlatformApi", "apply").expect("ticketed");
    let upgrade = ticketed("PlatformApi", "upgrade").expect("ticketed");
    assert_ne!(args_hash(apply, &json!(["x", false])), args_hash(upgrade, &json!(["x", false])));
}

#[test]
fn a_hash_is_the_sha256_of_the_call_name_and_the_canonical_arguments() {
    let tk = ticketed("PlatformApi", "apply").expect("ticketed");
    let expected = iyakki_dash::s3::sha256_hex(br#"PlatformApi::apply|["x",true,]"#);
    assert_eq!(args_hash(tk, &json!(["x", false])), expected);
}

#[test]
fn an_account_name_is_read_from_its_string_slot_or_refused() {
    let a = json!(["alice", 3]);
    assert_eq!(name_at(&a, 0), Ok("alice".to_string()));
    assert_eq!(name_at(&a, 1), Err("not served over the UI socket: the call names no account".to_string()));
    assert!(name_at(&a, 9).is_err());
}

#[test]
fn the_core_runs_its_own_step_for_a_person_after_their_sign_in_or_resume_and_not_for_a_sign_out() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = seen.clone();
    let host = crate::Host::new().with_sign_in_hook(Arc::new(move |who: &str| s2.lock().unwrap().push(who.to_string())));
    let reg = crate::Registry { host: &host, conn: 7 };
    settle(&reg, "ServicesHandle", "on_login", &json!(["ann", "pw", true]), &json!({}));
    settle(&reg, "ServicesHandle", "on_resume", &json!(["bob", false]), &json!({}));
    settle(&reg, "ServicesHandle", "on_logout", &json!(["ann"]), &json!(null));
    settle(&reg, "ServicesHandle", "update_sound", &json!(["ann"]), &json!(null));
    assert_eq!(*seen.lock().unwrap(), vec!["ann".to_string(), "bob".to_string()], "once per sign-in, nothing for a sign-out or another call");
    // a host with no hook (a core built for a test of one object) signs in as before
    let plain = crate::Host::new();
    settle(&crate::Registry { host: &plain, conn: 1 }, "ServicesHandle", "on_login", &json!(["ann", "pw", true]), &json!({}));
}

// Seen on the real Lenovo: the screen program's person was bound by a resume (`AccountsApi::resume_session`) after the core had started
// again, so the core never learned who the agents run as, and the Claude Code sign-in check looked in `/.claude` (HOME=/) instead of the
// person's home: "not signed in" with the login file sitting in the person's folder. Every bind (password or resume) tells the core.
#[test]
fn every_bind_of_a_person_to_a_connection_tells_the_core_who_it_is() {
    use std::sync::{Arc, Mutex};
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let s2 = seen.clone();
    let host = crate::Host::new().with_bound_hook(Arc::new(move |who: &str| s2.lock().unwrap().push(who.to_string())));
    let reg = crate::Registry { host: &host, conn: 7 };
    settle(&reg, "AccountsApi", "resume_session", &json!(["ann"]), &json!({"user": "ann"}));
    settle(&reg, "AccountsApi", "authenticate", &json!(["bob", "pw"]), &json!({"Ok": {"user": "bob"}}));
    settle(&reg, "AccountsApi", "authenticate", &json!(["cy", "wrong"]), &json!({"Err": "no"}));
    assert_eq!(*seen.lock().unwrap(), vec!["ann".to_string(), "bob".to_string()], "a resume and a password sign-in tell the core; a refused one does not");
}

#[test]
fn a_second_socket_of_the_screen_program_acts_as_the_one_person_signed_in_and_never_as_a_guess() {
    use std::collections::HashMap;
    let mut m: HashMap<u64, String> = HashMap::new();
    assert_eq!(person_for(&m, 7), None, "nobody is signed in: nobody");
    m.insert(1, "ann".into());
    assert_eq!(person_for(&m, 1).as_deref(), Some("ann"), "its own sign-in");
    assert_eq!(person_for(&m, 7).as_deref(), Some("ann"), "another socket of the program: the person the program signed in");
    m.insert(2, "ann".into());
    assert_eq!(person_for(&m, 7).as_deref(), Some("ann"), "the same person on two sockets is still one person");
    m.insert(3, "bob".into());
    assert_eq!(person_for(&m, 7), None, "two people signed in: no guess");
    assert_eq!(person_for(&m, 3).as_deref(), Some("bob"), "a socket with its own sign-in keeps it");
}
