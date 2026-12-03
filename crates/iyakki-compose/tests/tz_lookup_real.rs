//! The time zone lookup over the real UI socket (F-SDK-7492, KI-3916): Settings, Time, Detect now and the shell's first-start zone ask call
//! `b0().tz_refresh_in_background`; the program's proxy did not carry it and answered the trait default `false` for ever ("A lookup is already
//! running."). Here the lookup runs in the core (the real `ServicesB0`, the real accounts and audit sink) against a GATED fake web client (the
//! test decides when the answer arrives; nothing reaches the network). The program's end is `RemoteServicesHandle` (`services.b0()`).
//! Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AuditApi, ServicesHandle};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteServicesHandle, Rpc};
use serde_json::{json, Value};

/// The core's "a lookup is running" flag is one per process: the tests take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// A web client that holds every request until the test opens the gate, then answers with a zone name.
struct Gated(Arc<AtomicBool>);
impl iyakki_proxy::Upstream for Gated {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        let end = Instant::now() + Duration::from_secs(60);
        while !self.0.load(Ordering::SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(iyakki_proxy::UpstreamResponse { status: 200, body: b"Asia/Kolkata\n".to_vec() })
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
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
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
    gate: Arc<AtomicBool>,
    sock: PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: PathBuf,
    _turn: MutexGuard<'static, ()>,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.gate.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signed_in(path: &Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn b0_id(rpc: &Rpc) -> u64 {
    rpc.call::<u64>("ServicesHandle", 0, "b0", json!([])).unwrap()
}

fn machine(tag: &str) -> Machine {
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-tz", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let gate = Arc::new(AtomicBool::new(false));
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Gated(gate.clone())), Arc::new(Dead)).unwrap();
    // "Detect automatically" is on and the zone is something else: a found zone is a change
    svc.settings
        .lock()
        .unwrap()
        .update(|st| {
            st.time.zone_auto = true;
            st.time.zone = "UTC".into();
        })
        .unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, gate, sock, _on: on, dir: d, _turn: turn }
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(v) = f() {
            return v;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

// ---------------------------------------------------------------------------------------------------------------- the tests

/// Start, start again while one runs, the answer, then the result is taken once.
#[test]
fn a_lookup_starts_once_runs_in_the_core_and_its_zone_is_taken_once() {
    let m = machine("run");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let id = b0_id(&ann);
    // the flag is the process's: the previous test's lookup may still be finishing
    until("the first start", || ann.call::<bool>("B0Services", id, "tz_lookup_start", json!([true])).unwrap().then_some(()));
    assert!(!ann.call::<bool>("B0Services", id, "tz_lookup_start", json!([true])).unwrap(), "a second start while one runs");
    assert_eq!(ann.call::<Vec<String>>("B0Services", id, "tz_lookup_result", json!([])).unwrap(), Vec::<String>::new(), "no answer yet");
    m.gate.store(true, Ordering::SeqCst);
    let zone = until("the zone", || ann.call::<Vec<String>>("B0Services", id, "tz_lookup_result", json!([])).unwrap().into_iter().next());
    assert_eq!(zone, "Asia/Kolkata");
    assert_eq!(ann.call::<Vec<String>>("B0Services", id, "tz_lookup_result", json!([])).unwrap(), Vec::<String>::new(), "the result is cleared once taken");
    let audit = m.notes.everything();
    assert!(audit.contains("tz.lookup-start") && audit.contains("ann"), "no audit line for the start:\n{audit}");
    assert!(!audit.contains("Kolkata"), "the zone reached the audit:\n{audit}");
}

/// The path the pages take: the program's proxy of `tz_refresh_in_background` starts the lookup and tells `on_change` the zone it polls.
#[test]
fn the_programs_proxy_tells_on_change_the_zone_the_core_found() {
    let m = machine("proxy");
    m.gate.store(true, Ordering::SeqCst);
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let b0 = RemoteServicesHandle::new(ann).b0();
    let got: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = got.clone();
    let on_change: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(move |z: &str| sink.lock().unwrap().push(z.to_string()));
    until("the proxy to start a lookup", || b0.tz_refresh_in_background(true, on_change.clone()).then_some(()));
    let zones = until("on_change", || Some(got.lock().unwrap().clone()).filter(|v| !v.is_empty()));
    assert_eq!(zones, vec!["Asia/Kolkata".to_string()]);
}

#[test]
fn nobody_signed_in_is_refused_in_words() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = b0_id(&rpc);
    for (method, args) in [("tz_lookup_start", json!([true])), ("tz_lookup_result", json!([]))] {
        let e = rpc.call::<Value>("B0Services", id, method, args).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{method}: {e}");
    }
}

/// A plain person may look the zone up (the lookup needs no administrator right).
#[test]
fn a_plain_person_may_look_up() {
    let m = machine("plain");
    m.gate.store(true, Ordering::SeqCst);
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let id = b0_id(&bob);
    until("a free lookup", || bob.call::<bool>("B0Services", id, "tz_lookup_start", json!([true])).unwrap().then_some(()));
}
