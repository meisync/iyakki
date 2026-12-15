//! The clock from the network over the real UI socket (F-SDK-6713, KI-1097): the Settings > Time page of the UI program read the agent facade's `ntp()`,
//! which answered the quiet default (the status was empty, setting the clock and "Ask the network time now" did nothing). Here the core serves it as
//! `CoreNtp`: the real accounts (`ann` an administrator, `bob` a plain person), the real audit sink and a FAKE clock facet that records what the core
//! asked of it (no network, no real clock is set). The program's end is `RemoteAgentApi::ntp()`, the call the page makes.
//! Linux only: the UI socket reads the peer's credentials (SO_PEERCRED), which macOS does not give, so the server drops every connection there.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig, UiServer};
use iyakki_agent_api::{AgentFacetsB2, AuditApi, NtpFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::ntp::Status as NtpStatus;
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
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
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

/// The clock the core serves in the tests: it answers a fixed status, and records every set and every sync the core asked of it.
#[derive(Default)]
struct FakeNtp {
    set: Mutex<Vec<f64>>,
    seen: Mutex<Vec<String>>,
}

impl NtpFacet for FakeNtp {
    fn status(&self) -> NtpStatus {
        NtpStatus { last_sync: 1_700_000_000, server: "time.fake.test".into(), offset: 0.25, message: "fake clock answer".into(), pending_back: Some(3.0) }
    }
    fn set_clock(&self, unix: f64) -> Result<(), String> {
        self.set.lock().unwrap().push(unix);
        Ok(())
    }
    fn sync_once(&self, servers: &[String], force_back: bool, _timeout: Duration, apply: &dyn Fn(f64) -> Result<(), String>) -> NtpStatus {
        self.seen.lock().unwrap().push(format!("{servers:?} force={force_back}"));
        let r = apply(1_700_000_010.0);
        NtpStatus { message: format!("fake sync, set={}", r.is_ok()), ..NtpStatus::default() }
    }
    fn reset_status(&self) {
        self.seen.lock().unwrap().push("reset".into());
    }
}

struct Machine {
    notes: Arc<Notes>,
    fake: Arc<FakeNtp>,
    sock: PathBuf,
    dir: PathBuf,
    _on: UiServer,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A connection signed in as `name` (the sign-in the page does).
fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-ntp", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let fake = Arc::new(FakeNtp::default());
    let roots = RpcRoots::new()
        .with_audit(notes.clone())
        .with_accounts(accounts)
        .with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope))
        .with_host(Arc::new(Host))
        .with_ntp(fake.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, fake, sock, dir: d, _on: on }
}

const ANN: (&str, &str) = ("ann", "annpass12345");
const BOB: (&str, &str) = ("bob", "bobpass12345");

#[test]
fn a_signed_in_person_reads_the_clock_status_the_core_has() {
    let m = machine("status");
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    let s = api.ntp().status();
    assert_eq!(s.message, "fake clock answer", "the page got the quiet default instead of the core's status");
    assert_eq!(s.server, "time.fake.test");
    assert_eq!(s.pending_back, Some(3.0));
}

#[test]
fn nobody_signed_in_gets_no_clock_answer_and_no_clock_is_set() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "core_ntp", json!([])).unwrap();
    let e = rpc.call::<Value>("CoreNtp", id, "status", json!([])).expect_err("nobody is signed in");
    assert!(e.contains("sign in"), "{e}");
    let e = rpc.call::<Result<(), String>>("CoreNtp", id, "set_clock", json!([1_900_000_000.0])).expect_err("nobody is signed in");
    assert!(e.contains("sign in"), "{e}");
    assert!(m.fake.set.lock().unwrap().is_empty(), "the core set a clock for nobody");
}

#[test]
fn a_plain_person_cannot_set_the_clock_and_the_core_keeps_the_clock() {
    let m = machine("plain");
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    let r = api.ntp().set_clock(1_900_000_000.0);
    let why = r.expect_err("a plain person set the clock");
    assert!(why.contains("administrator"), "{why}");
    assert!(m.fake.set.lock().unwrap().is_empty(), "the core set the clock for a plain person");
    assert!(m.notes.everything().contains("ntp.set-clock"), "the refusal is not audited: {}", m.notes.everything());
    assert!(!m.notes.everything().contains("1900000000"), "the audit names a clock value");
}

#[test]
fn an_administrator_sets_the_clock_through_the_program_and_a_time_out_of_range_is_refused() {
    let m = machine("admin");
    let api = RemoteAgentApi::new(signed_in(&m.sock, ANN.0, ANN.1));
    api.ntp().set_clock(1_900_000_000.0).expect("an administrator sets the clock");
    assert_eq!(*m.fake.set.lock().unwrap(), vec![1_900_000_000.0]);
    let why = api.ntp().set_clock(1.0).expect_err("a time in 1970 was accepted");
    assert!(why.contains("not one the clock can be set to"), "{why}");
    assert_eq!(m.fake.set.lock().unwrap().len(), 1, "the out-of-range time reached the clock");
}

#[test]
fn a_sync_by_a_plain_person_reports_the_answer_and_never_sets_or_puts_back_the_clock() {
    let m = machine("sync-plain");
    let api = RemoteAgentApi::new(signed_in(&m.sock, BOB.0, BOB.1));
    // the program's own closure never crosses: it must not run, the core sets nothing for a plain person
    let program_sets = AtomicUsize::new(0);
    let st = api.ntp().sync_once(&["time.fake.test".to_string()], true, Duration::from_secs(2), &|_| {
        program_sets.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert_eq!(program_sets.load(Ordering::SeqCst), 0, "the program's closure ran");
    assert_eq!(st.message, "fake sync, set=false", "a plain person's sync set the clock or was not asked");
    assert_eq!(*m.fake.seen.lock().unwrap(), vec!["[\"time.fake.test\"] force=false".to_string()], "force_back reached the clock for a plain person");
    assert!(m.fake.set.lock().unwrap().is_empty(), "the core set the clock for a plain person");
}

#[test]
fn an_administrator_sync_sets_the_clock_in_the_core_and_bad_server_lists_never_reach_the_clock() {
    let m = machine("sync-admin");
    let api = RemoteAgentApi::new(signed_in(&m.sock, ANN.0, ANN.1));
    let st = api.ntp().sync_once(&["time.fake.test".to_string()], true, Duration::from_secs(2), &|_| Ok(()));
    assert_eq!(st.message, "fake sync, set=true");
    assert_eq!(*m.fake.set.lock().unwrap(), vec![1_700_000_010.0], "the core did not set the clock for an administrator");
    // a name the settings do not accept, and too many names, are refused in words before any query
    let bad = api.ntp().sync_once(&["bad name;rm".to_string()], false, Duration::from_secs(2), &|_| Ok(()));
    assert!(bad.message.contains("not one the settings accept"), "{}", bad.message);
    let many: Vec<String> = (0..9).map(|i| format!("t{i}.fake.test")).collect();
    let too_many = api.ntp().sync_once(&many, false, Duration::from_secs(2), &|_| Ok(()));
    assert!(too_many.message.contains("Too many time servers"), "{}", too_many.message);
    assert_eq!(m.fake.seen.lock().unwrap().len(), 1, "a refused list reached the clock");
}
