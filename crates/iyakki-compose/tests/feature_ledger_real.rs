//! The feature ledger over the UI socket (F-IDE-72, D-1202-1): the Features screen reads and changes the signed-in person's own ledger through the
//! object `CoreFeatureLedger`. Real accounts (`ann`, `bob`) run behind the real UI socket with a FAKE ledger that records what reaches it.
//! WHAT/WHY/HOW TO REMOVE: this file tests `served_featureledger.rs`; delete both together.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AuditApi, FeatureLedger, LedgerCard, LedgerChange, LedgerDetail, LedgerReply, LedgerRow};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteFeatureLedger, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The audit sink of the core: every record as (user, event, detail).
#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    /// One line per record: "user event detail".
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect()
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

/// A ledger that answers a fixed list and records every call that reaches it as (user, what).
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
}
impl FeatureLedger for Fake {
    fn rows(&self, user: &str) -> Result<Vec<LedgerRow>, String> {
        self.calls.lock().unwrap().push(format!("rows {user}"));
        Ok(vec![LedgerRow { id: format!("F-{user}-1"), title: "t".into(), branch: "b/x".into(), merge: "open".into(), agent: "claude-code".into(), state: "running".into(), orphan: true, start: Some(5), end: None }])
    }
    fn card(&self, user: &str) -> Result<Vec<LedgerCard>, String> {
        self.calls.lock().unwrap().push(format!("card {user}"));
        Ok(vec![LedgerCard { feature: "F-1".into(), title: "t".into(), agent: "claude-code".into(), cause: "reboot".into(), how: "continues its own session".into() }])
    }
    fn change(&self, user: &str, change: LedgerChange, feature: &str, what: &str, _why: &str, _ids: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        self.calls.lock().unwrap().push(format!("change {user} {} {feature} {what} {confirmed}", change.word()));
        Ok(LedgerReply { done: true, text: "ok".into() })
    }
    fn detail(&self, user: &str, feature: &str) -> Result<LedgerDetail, String> {
        self.calls.lock().unwrap().push(format!("detail {user} {feature}"));
        Ok(LedgerDetail { id: feature.into(), title: "t".into(), summary: format!("story of {user}"), cols: 2, rows: 1, ..Default::default() })
    }
    fn merge(&self, user: &str, feature: &str, confirmed: bool) -> Result<LedgerReply, String> {
        self.calls.lock().unwrap().push(format!("merge {user} {feature} {confirmed}"));
        Ok(LedgerReply { done: true, text: "merged".into() })
    }
    fn import(&self, user: &str, confirmed: bool) -> Result<LedgerReply, String> {
        self.calls.lock().unwrap().push(format!("import {user} {confirmed}"));
        Ok(LedgerReply { done: true, text: "imported".into() })
    }
    fn groups(&self, user: &str) -> Result<Vec<iyakki_agent_api::LedgerGroup>, String> {
        self.calls.lock().unwrap().push(format!("groups {user}"));
        Ok(vec![iyakki_agent_api::LedgerGroup { group: 1, id: format!("F-{user}-1"), status: "planned".into(), title: "t".into(), waits_for: vec!["F-X-1 (partial)".into()] }])
    }
    fn auto_resume(&self, user: &str) -> Result<iyakki_agent_api::LedgerAutoResume, String> {
        self.calls.lock().unwrap().push(format!("auto {user}"));
        Ok(iyakki_agent_api::LedgerAutoResume { enabled: true, agents: vec!["copilot".into()] })
    }
    fn set_auto_resume(&self, user: &str, on: bool, agents: &[String], confirmed: bool) -> Result<LedgerReply, String> {
        self.calls.lock().unwrap().push(format!("set_auto {user} {on} {} {confirmed}", agents.join(",")));
        Ok(LedgerReply { done: true, text: "ok".into() })
    }
}

struct Machine {
    notes: Arc<Notes>,
    sock: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str, ledger: Arc<Fake>) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-uc", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_feature_ledger(ledger);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does), as the ledger the screen holds.
fn person(m: &Machine, name: &str, pw: &str) -> Arc<RemoteFeatureLedger> {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteFeatureLedger::connect(&rpc).unwrap()
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn each_person_reads_through_the_socket_as_their_own_account_and_the_screen_names_nobody() {
    let fake = Arc::new(Fake::default());
    let m = machine("own", fake.clone());
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    assert_eq!(ann.rows("bob").unwrap()[0].id, "F-ann-1", "the name the screen sends is ignored: the account of the connection is used");
    assert_eq!(bob.rows("ann").unwrap()[0].id, "F-bob-1");
    assert_eq!(bob.card("x").unwrap()[0].cause, "reboot");
    assert!(ann.rows("x").unwrap()[0].orphan);
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_reaches_the_ledger() {
    let fake = Arc::new(Fake::default());
    let m = machine("nobody", fake.clone());
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let l = RemoteFeatureLedger::connect(&rpc).unwrap();
    assert!(l.rows("ann").unwrap_err().contains("nobody is signed in"));
    assert!(l.change("ann", LedgerChange::Note, "F-1", "x", "", &[], true).unwrap_err().contains("nobody is signed in"));
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn a_change_without_the_yes_is_only_a_question_and_never_reaches_the_ledger() {
    let fake = Arc::new(Fake::default());
    let m = machine("ask", fake.clone());
    let ann = person(&m, "ann", "annpass12345");
    let q = ann.change("ann", LedgerChange::Note, "F-1", "a private thought", "", &[], false).unwrap();
    assert!(!q.done && q.text.contains("F-1") && !q.text.contains("private"), "{q:?}");
    assert!(fake.calls.lock().unwrap().iter().all(|c| !c.starts_with("change")), "{:?}", fake.calls.lock().unwrap());
    assert!(m.notes.lines().iter().all(|l| !l.contains("features.")), "nothing was changed, so nothing is audited as a change");
}

#[test]
fn a_confirmed_change_is_made_for_the_account_of_the_connection_and_audited_without_the_text() {
    let fake = Arc::new(Fake::default());
    let m = machine("do", fake.clone());
    let bob = person(&m, "bob", "bobpass12345");
    let r = bob.change("ann", LedgerChange::Note, "F-1", "a private thought", "", &[], true).unwrap();
    assert!(r.done);
    assert_eq!(*fake.calls.lock().unwrap(), vec!["change bob note F-1 a private thought true".to_string()]);
    let text = m.notes.lines().join("\n");
    assert!(text.contains("features.note") && text.contains("bob"), "{text}");
    assert!(!text.contains("private") && !text.contains("F-1"), "the audit line holds no typed text and no feature words:\n{text}");
}

#[test]
fn an_oversized_change_is_refused_before_the_ledger() {
    let fake = Arc::new(Fake::default());
    let m = machine("big", fake.clone());
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.change("ann", LedgerChange::Note, "F-1", &"x".repeat(5000), "", &[], true).is_err());
    assert!(ann.change("ann", LedgerChange::Resume, "", "", "", &vec!["F-1".to_string(); 100], true).is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
}

// ---- F-IDE-85, F-IDE-86: the story, the merge and the import over the socket (written before the wire carried them)

#[test]
fn the_story_of_a_feature_is_read_for_the_account_of_the_connection() {
    let fake = Arc::new(Fake::default());
    let m = machine("story", fake.clone());
    let bob = person(&m, "bob", "bobpass12345");
    let d = bob.detail("ann", "F-1").unwrap();
    assert_eq!(d.summary, "story of bob", "the name the screen sends is ignored");
    assert_eq!(*fake.calls.lock().unwrap(), vec!["detail bob F-1".to_string()]);
    assert!(bob.detail("bob", &"x".repeat(200)).is_err(), "an oversized id is refused before the ledger");
}

#[test]
fn a_merge_or_an_import_without_the_yes_is_only_the_question_and_with_it_is_audited_by_name() {
    let fake = Arc::new(Fake::default());
    let m = machine("merge", fake.clone());
    let ann = person(&m, "ann", "annpass12345");
    let q = ann.merge("ann", "F-1", false).unwrap();
    assert!(!q.done && q.text.contains("F-1"), "{q:?}");
    let q = ann.import("ann", false).unwrap();
    assert!(!q.done);
    assert!(fake.calls.lock().unwrap().is_empty(), "no question reaches the ledger: {:?}", fake.calls.lock().unwrap());
    assert!(ann.merge("ann", "F-1", true).unwrap().done);
    assert!(ann.import("ann", true).unwrap().done);
    assert_eq!(*fake.calls.lock().unwrap(), vec!["merge ann F-1 true".to_string(), "import ann true".to_string()]);
    let text = m.notes.lines().join("\n");
    assert!(text.contains("features.merge") && text.contains("features.import") && text.contains("ann"), "{text}");
}

#[test]
fn the_auto_resume_setting_crosses_asks_first_and_is_audited_by_name_without_the_agents() {
    let fake = Arc::new(Fake::default());
    let m = machine("auto", fake.clone());
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.auto_resume("x").unwrap().enabled, "the fake answers on");
    let q = ann.set_auto_resume("x", true, &["copilot".to_string()], false).unwrap();
    assert!(!q.done && q.text.contains("copilot"));
    assert!(ann.set_auto_resume("x", true, &[], false).is_err(), "on with nobody named is refused before it is asked");
    assert!(!fake.calls.lock().unwrap().iter().any(|c| c.starts_with("set_auto")), "{:?}", fake.calls.lock().unwrap());
    assert!(ann.set_auto_resume("x", true, &["copilot".to_string()], true).unwrap().done);
    assert_eq!(fake.calls.lock().unwrap().last().unwrap(), "set_auto ann true copilot true");
    let text = m.notes.lines().join("\n");
    assert!(text.contains("features.auto_resume") && text.contains("ann") && !text.contains("copilot"), "{text}");
}

// ---- F-SDK-7411: the feature map over the socket (written before the wire carried it)

#[test]
fn the_feature_map_is_read_for_the_account_of_the_connection_writes_nothing_and_needs_a_sign_in() {
    let fake = Arc::new(Fake::default());
    let m = machine("map", fake.clone());
    let bob = person(&m, "bob", "bobpass12345");
    let g = bob.groups("ann").unwrap();
    assert_eq!((g[0].id.as_str(), g[0].group, g[0].waits_for.clone()), ("F-bob-1", 1, vec!["F-X-1 (partial)".to_string()]), "the name the screen sends is ignored");
    assert_eq!(*fake.calls.lock().unwrap(), vec!["groups bob".to_string()]);
    assert!(m.notes.lines().iter().all(|l| !l.contains("features.")), "a read is not audited as a change");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let anon = RemoteFeatureLedger::connect(&rpc).unwrap();
    assert!(anon.groups("ann").unwrap_err().contains("nobody is signed in"));
}
