//! KI-9560: the core sends a git host call with the token it holds; the UI gets the answer only. Fake core: a scripted `FakeGitHttp`, a real
//! `Conns` over a memory vault.

use super::*;
use iyakki_shared::gitconn::{Connection, FakeGitHttp, Kind, Method};
use iyakki_shared::gitkeys::MemStore;
use std::sync::{Arc, Mutex};

const TOKEN: &str = "tok-SECRET-1234";

fn conns(tag: &str) -> Conns {
    let d = std::env::temp_dir().join(format!("iyakki-gh-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let c = Conns::new(&d, Arc::new(MemStore::default()), Arc::new(|_, _| {}));
    let base = Connection { id: String::new(), name: "actest".into(), kind: Kind::Gitea, url: "http://192.168.52.100:30300".into(), account: String::new(), method: Method::Token, key: String::new(), token_vault: String::new(), cluster: String::new(), default: false, identity_name: String::new(), identity_email: String::new(), pinned: String::new(), last_test: None };
    c.add(base, Some(TOKEN)).unwrap();
    c
}

fn call(url: &str) -> Value {
    json!(["GET", url, ["application/json"], 0, 20, []])
}

type Lines = Mutex<Vec<(String, String)>>;
fn run(http: &FakeGitHttp, c: &Conns, a: Value) -> (Result<Value, String>, Lines) {
    let lines: Lines = Mutex::new(Vec::new());
    let r = host_send(http, c, &|w, d| lines.lock().unwrap().push((w.into(), d.into())), a);
    (r, lines)
}

#[test]
fn the_core_adds_the_token_it_holds_and_answers_the_body_only() {
    let http = FakeGitHttp::default();
    http.answer("/api/v1/user/repos", 200, &[("x-total-count", "1")], "[{\"full_name\":\"ac-test/demo\"}]");
    let c = conns("a");
    let (r, _) = run(&http, &c, call("http://192.168.52.100:30300/api/v1/user/repos?page=1"));
    let v = r.unwrap();
    assert_eq!(v["ok"][0], 200);
    assert_eq!(v["ok"][2], "[{\"full_name\":\"ac-test/demo\"}]");
    assert_eq!(http.requests()[0].token.as_deref(), Some(TOKEN), "the core attached its own token");
    assert!(!v.to_string().contains(TOKEN), "the answer never carries the token");
}

#[test]
fn a_token_the_ui_puts_in_the_call_is_not_used_and_the_call_has_no_place_for_one() {
    let http = FakeGitHttp::default();
    http.answer("/api/v1/", 200, &[], "{}");
    let c = conns("b");
    let (r, _) = run(&http, &c, json!(["GET", "http://192.168.52.100:30300/api/v1/user", [], 0, 0, [["Authorization", "token EVIL"]]]));
    assert!(r.is_ok());
    assert_eq!(http.requests()[0].token.as_deref(), Some(TOKEN));
}

#[test]
fn an_address_under_no_connection_is_refused_and_nothing_is_sent() {
    let http = FakeGitHttp::default();
    let c = conns("c");
    for url in ["https://evil.example/api/v1/user", "http://192.168.52.100:30300/other", "http://192.168.52.100:30300/api/v1.evil/x", "http://192.168.52.100:30301/api/v1/user"] {
        let (r, lines) = run(&http, &c, call(url));
        assert_eq!(r, Err(NOT_A_HOST.to_string()), "{url}");
        assert!(lines.lock().unwrap().is_empty());
    }
    assert!(http.requests().is_empty());
}

#[test]
fn only_a_read_is_served() {
    let http = FakeGitHttp::default();
    let c = conns("d");
    let (r, _) = run(&http, &c, json!(["POST", "http://192.168.52.100:30300/api/v1/user", [], 0, 0, []]));
    assert!(r.unwrap_err().starts_with("not served over the UI socket"));
    assert!(http.requests().is_empty());
}

#[test]
fn one_audit_line_names_the_connection_and_host_never_the_address_or_the_token() {
    let http = FakeGitHttp::default();
    http.answer("/api/v1/", 200, &[], "{}");
    let c = conns("e");
    let (_, lines) = run(&http, &c, call("http://192.168.52.100:30300/api/v1/repos/ac-test/demo?secret=1"));
    let l = lines.lock().unwrap();
    assert_eq!(*l, vec![("git.host.read".to_string(), "actest 192.168.52.100".to_string())]);
}

#[test]
fn a_network_failure_is_answered_by_kind() {
    let http = FakeGitHttp::default();
    let c = conns("f");
    let (r, _) = run(&http, &c, call("http://192.168.52.100:30300/api/v1/user"));
    assert_eq!(r.unwrap()["err"][0], "unreachable");
}

#[test]
fn the_programs_end_reads_the_cores_answer_as_a_response_or_a_failure_of_its_kind() {
    let r = dec_answer(json!({"ok": [200, [["x-total-count", "3"]], "[]"]})).unwrap();
    assert_eq!((r.status, r.header("x-total-count"), r.body.as_str()), (200, Some("3"), "[]"));
    assert_eq!(dec_answer(json!({"err": ["unreachable", "down"]})), Err(NetErr::Unreachable("down".into())));
    assert_eq!(dec_answer(json!({"err": ["tls", "pin"]})), Err(NetErr::Tls("pin".into())));
    assert_eq!(dec_answer(json!({"err": ["other", "x"]})), Err(NetErr::Other("x".into())));
    assert!(matches!(dec_answer(json!(7)), Err(NetErr::Other(_))));
}
