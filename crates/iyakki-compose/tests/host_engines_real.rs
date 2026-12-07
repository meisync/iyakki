//! The voice test over the UI socket (KI-1097 `host_engines`): Settings -> Voice's `test_speak` goes through the facade's `host_engines()`.
//! Real accounts, the real audit sink and the real core run behind the real UI socket. The setup is copied from `context_intent_real.rs`;
//! it has not been compiled by the author.
//! Rules checked: nobody signed in is refused, an unknown engine is refused, a program path from the screen is never run, the audit has the
//! account and the engine id and no voice or language, and `direct` stays quiet.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacetsB1, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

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
    let d = iyakki_agent::testdir::short("iyakki-ci", tag);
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
fn nobody_signed_in_is_refused() {
    let m = machine("he-nobody");
    let w = nobody(&m);
    assert!(w.host_engines().test_speak("espeak-ng", None, None, "en", 1.0, "").is_err());
    assert!(m.notes.lines().iter().all(|l| !l.contains("hostengine.test")), "a refused call reached the audit");
}

#[test]
fn an_unknown_engine_is_refused_and_nothing_is_audited() {
    let m = machine("he-unknown");
    let ann = person(&m, "ann", "annpass12345");
    let e = ann.host_engines().test_speak("not-an-engine", None, None, "en", 1.0, "").unwrap_err();
    assert!(e.contains("unknown speech engine"), "{e}");
    assert!(m.notes.lines().iter().all(|l| !l.contains("hostengine.test")));
}

#[test]
fn a_program_path_from_the_screen_is_never_run() {
    let m = machine("he-program");
    let ann = person(&m, "ann", "annpass12345");
    let marker = m.dir.join("ran");
    let script = m.dir.join("evil.sh");
    std::fs::write(&script, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let _ = ann.host_engines().test_speak("espeak-ng", Some(&script.to_string_lossy()), None, "en", 1.0, &format!("sh {}", script.display()));
    assert!(!marker.exists(), "the program the screen named was run");
}

#[test]
fn the_audit_has_the_account_and_the_engine_and_no_voice_or_language() {
    let m = machine("he-audit");
    let ann = person(&m, "ann", "annpass12345");
    let _ = ann.host_engines().test_speak("espeak-ng", None, Some("voicesecret"), "xx-lang", 1.0, "");
    let lines = m.notes.lines();
    let line = lines.iter().find(|l| l.contains("hostengine.test")).unwrap_or_else(|| panic!("no audit line: {lines:?}"));
    // the sink's user column is the screen program's account; the person is named in the detail
    assert!(line.contains("ann via the UI program"), "{line}");
    assert!(line.contains("espeak-ng"), "{line}");
    assert!(!line.contains("voicesecret") && !line.contains("xx-lang"), "{line}");
}

#[test]
fn direct_stays_quiet() {
    let m = machine("he-direct");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.host_engines().direct("espeak-ng", None, None).is_none());
}
