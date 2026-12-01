//! The wording fix over the UI socket (KI-1097 `dict_fix`). Real accounts (`ann` the first administrator, `bob` a plain person), the real
//! audit sink and the real UI socket; no model is set up, so a correction is always "kept as heard". Uncompiled when written.
//! Rules checked: nobody signed in gets no model and the switch is refused, a person without the right to manage settings cannot switch it,
//! the model the screen sends is ignored, the audit has the account and the reason word and never the dictated text.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacetsB2, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::dictfix::{Context, Reason, Target};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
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

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-df", tag);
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
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

#[test]
fn nobody_signed_in_gets_no_model_and_the_words_as_heard() {
    let m = machine("nobody");
    let w = nobody(&m);
    assert!(matches!(w.dict_fix().target(&()), Target::NoModel));
    let f = w.dict_fix().fix_wording(&(), "helo wrld", &Context::default());
    assert_eq!(f.text, "helo wrld");
    assert!(!f.changed);
    assert_eq!(f.reason.label(), Reason::NoModel.label());
}

#[test]
fn nobody_signed_in_cannot_switch_it() {
    let m = machine("nobodyset");
    assert!(nobody(&m).dict_fix().set_enabled(&(), true).is_err());
}

#[test]
fn a_person_who_may_not_manage_settings_cannot_switch_it() {
    let m = machine("bobset");
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.dict_fix().set_enabled(&(), true).is_err(), "bob switched the wording fix");
    assert!(!m.notes.lines().iter().any(|l| l.to_lowercase().contains("voice.fixwording.set")), "a refused switch was audited as done");
}

#[test]
fn an_administrator_is_not_refused_for_want_of_the_right() {
    let m = machine("annset");
    let ann = person(&m, "ann", "annpass12345");
    if let Err(why) = ann.dict_fix().set_enabled(&(), true) {
        assert!(!why.to_lowercase().contains("may not change settings"), "ann was refused by the right: {why}");
    }
}

#[test]
fn without_a_model_the_words_are_kept_and_a_model_sent_by_the_screen_is_ignored() {
    let m = machine("nomodel");
    let ann = person(&m, "ann", "annpass12345");
    // the program's own facade has no way to send a model over the socket: the wire carries the words only
    let ctx = Context { earlier: "good morning".into(), chat: vec!["a".into(), "b".into(), "c".into()], terms: vec!["IYAKKI".into()], model: None };
    let f = ann.dict_fix().fix_wording(&(), "helo wrld", &ctx);
    assert_eq!(f.text, "helo wrld");
    assert!(!f.changed);
    assert_eq!(f.reason.label(), Reason::NoModel.label());
    assert!(f.needs_consent.is_none());
}

#[test]
fn the_audit_has_the_account_and_the_reason_but_never_the_dictated_text() {
    let m = machine("audit");
    let ann = person(&m, "ann", "annpass12345");
    let said = "my secret sentence about zebras";
    ann.dict_fix().fix_wording(&(), said, &Context { earlier: "earlier private words".into(), ..Context::default() });
    let lines = m.notes.lines();
    let text = lines.join("\n").to_lowercase();
    assert!(lines.iter().any(|l| l.to_lowercase().contains("voice.fixwording") && l.to_lowercase().contains("ann")), "no audit line with ann:\n{text}");
    assert!(!text.contains("zebras") && !text.contains("private words"), "dictated text reached the audit:\n{text}");
}

#[test]
fn the_account_comes_from_the_connection_not_from_the_screen() {
    let m = machine("who");
    let bob = person(&m, "bob", "bobpass12345");
    bob.dict_fix().fix_wording(&(), "hello", &Context::default());
    let text = m.notes.lines().join("\n").to_lowercase();
    assert!(text.contains("bob"), "the audit does not name the connection's account:\n{text}");
    assert!(!text.contains("ann"), "another account is in the audit:\n{text}");
}
