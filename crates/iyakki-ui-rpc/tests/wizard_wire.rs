//! KI-37401: a setup wizard of an installed app could not be started from the screen, because the program had no wizard backend (the trait default
//! has nothing installed). Over a real loopback socket with the real accounts the program now gets the core's backend of the person signed in:
//! the installed and waiting wizards, the screen's start (`wizard.start`), the checks and the migration of the core, and the five audit lines.
//! Nothing the program names that the person has not installed is run; the audit names are fixed; a person cannot ask for another person's backend.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::facets_b3::AuditLine;
use iyakki_agent_api::{AccountsApi, ServicesFacetB3};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::wizard::WizardSpec;
use iyakki_sec::policy::Role;
use iyakki_shared::wizardrun::{Env, State};
use iyakki_shared::wizardtools::{screen, Backend};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};
use serde_json::{json, Value};

type Calls = Arc<Mutex<Vec<String>>>;

fn spec() -> WizardSpec {
    serde_json::from_value(json!({
        "id": "setup", "title": "Set up Notes", "trigger": {"on": "on_install"},
        "steps": [
            {"kind": "form", "id": "who", "title": "Who", "fields": [{"id": "name", "label": "Name", "kind": "text", "required": true}]},
            {"kind": "check", "id": "net", "check": "net.reach", "param": "example.com"},
            {"kind": "migration", "id": "mig", "migration": "colour"},
            {"kind": "summary", "id": "end", "text": "Done"}
        ]
    }))
    .unwrap()
}

/// The core's side of one person: what is installed, what waits, and what was asked of the environment.
/// The same double is the environment of one app (`app` set) and the person's backend (`app` empty): both only note what they were asked.
struct FakeBackend {
    user: String,
    app: String,
    calls: Calls,
    audit: AuditLine,
    waiting: Arc<Mutex<bool>>,
}
impl Env for FakeBackend {
    fn check(&self, check: &str, param: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("check {} {check} {param}", self.app));
        Ok(())
    }
    fn migrate(&self, reference: &str, from: Option<&str>, to: Option<&str>, answers: &std::collections::BTreeMap<String, Value>) -> Result<String, String> {
        self.calls.lock().unwrap().push(format!("migrate {} {reference} {from:?} {to:?} {}", self.app, answers.len()));
        Ok("moved".into())
    }
}
impl Backend for FakeBackend {
    fn installed(&self) -> Vec<(String, String, WizardSpec)> {
        vec![("notes".into(), "1.0.0".into(), spec())]
    }
    fn pending(&self) -> Vec<(String, String, String, String)> {
        if *self.waiting.lock().unwrap() { vec![("notes".into(), "setup".into(), "on_install".into(), "Set up Notes".into())] } else { Vec::new() }
    }
    fn clear_pending(&self, app: &str, wizard: &str) {
        self.calls.lock().unwrap().push(format!("clear {app}/{wizard} for {}", self.user));
        *self.waiting.lock().unwrap() = false;
    }
    fn env(&self) -> Arc<dyn Env> {
        self.env_for("")
    }
    fn env_for(&self, app: &str) -> Arc<dyn Env> {
        Arc::new(FakeBackend { user: self.user.clone(), app: app.to_string(), calls: self.calls.clone(), audit: self.audit.clone(), waiting: self.waiting.clone() })
    }
    fn run(&self) -> Arc<Mutex<Option<(String, iyakki_shared::wizardrun::Run)>>> {
        panic!("the core's own run is never used: the run lives in the program")
    }
    fn audit(&self, what: &str, detail: &str) {
        (self.audit)(what, detail)
    }
}

struct Core3 {
    calls: Calls,
    waiting: Arc<Mutex<bool>>,
}
impl ServicesFacetB3 for Core3 {
    fn wizard_backend(&self, user: &str, audit: AuditLine) -> Arc<dyn Backend> {
        Arc::new(FakeBackend { user: user.to_string(), app: String::new(), calls: self.calls.clone(), audit, waiting: self.waiting.clone() })
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: std::path::PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
    calls: Calls,
}
impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn machine(tag: &str) -> Machine {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("wizard-wire-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let audit_fn: iyakki_shared::gitkeys::AuditFn = Arc::new(move |what, detail| sink.lock().unwrap().push(format!("{what} {detail}")));
    let calls: Calls = Arc::default();
    let host = Host::new().with_root(Obj::AccountsApi(accounts.clone())).with_root(Obj::ServicesFacetB3(Arc::new(Core3 { calls: calls.clone(), waiting: Arc::new(Mutex::new(true)) })));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, None, data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, audit, calls }
}

struct Table;
impl iyakki_shared::store_catalog::Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::AccountsApi(a)) = r.root("AccountsApi") else { panic!("the trait is generated") };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

fn backend_of(r: &Rpc, user: &str) -> Arc<dyn Backend> {
    let Some(RemoteAny::ServicesFacetB3(b3)) = r.root("ServicesFacetB3") else { panic!("the trait is generated") };
    b3.wizard_backend(user, Arc::new(|_, _| panic!("the program's audit callback must never run")))
}

fn calls(m: &Machine) -> Vec<String> {
    m.calls.lock().unwrap().clone()
}

#[test]
fn the_program_sees_the_installed_and_waiting_wizards_and_starts_one_from_the_screen() {
    let m = machine("start");
    let r = signed_in(&m, "ann");
    let be = backend_of(&r, "ann");
    assert_eq!(be.installed().len(), 1, "the installed wizard is listed (it was empty before: 'that app has no such wizard')");
    assert_eq!(be.pending().len(), 1);
    screen::open(be.as_ref(), "notes", "setup", None).expect("the screen's w starts the first waiting setup");
    let shown = screen::shown(be.as_ref()).expect("a wizard is open");
    assert_eq!(shown.app, "notes");
    assert!(m.audit.lock().unwrap().iter().any(|l| l.starts_with("wizard.start ann via the UI program: notes/setup")), "{:?}", m.audit.lock().unwrap());
    screen::cancel(be.as_ref());
    assert!(m.audit.lock().unwrap().iter().any(|l| l.starts_with("wizard.cancel ann via the UI program")), "{:?}", m.audit.lock().unwrap());
}

#[test]
fn the_form_the_checks_and_the_migration_run_in_the_core_and_the_waiting_one_is_cleared_at_the_end() {
    let m = machine("run");
    let r = signed_in(&m, "ann");
    let be = backend_of(&r, "ann");
    screen::open(be.as_ref(), "notes", "setup", None).unwrap();
    let mut values = std::collections::BTreeMap::new();
    values.insert("name".to_string(), json!("Ann"));
    screen::answer(be.as_ref(), &values).expect("the form is accepted");
    assert_eq!(screen::run_steps(be.as_ref()).unwrap(), State::Running, "the summary is still to be read");
    screen::finish(be.as_ref()).unwrap();
    assert_eq!(calls(&m), ["check notes net.reach example.com", "migrate notes colour None None 1", "clear notes/setup for ann"]);
    // (the program caches the waiting list for about a second: the kit's bounded poll waits for it to look again)
    iyakki_testkit::wait_until(Duration::from_secs(10), || be.pending().is_empty());
}

#[test]
fn an_app_or_a_check_the_person_has_not_installed_is_never_run_for_the_programs_word() {
    let m = machine("names");
    let r = signed_in(&m, "ann");
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    let ok = c.call("rpc.call", json!({"obj": 0, "iface": "AccountsApi", "method": "authenticate", "args": ["ann", "pw-ann-1234"]})).unwrap();
    assert!(ok.get("Ok").is_some(), "{ok}");
    let obj: u64 = serde_json::from_value(c.call("rpc.call", json!({"obj": 0, "iface": "ServicesFacetB3", "method": "wizard_backend", "args": ["ann"]})).unwrap()).unwrap();
    let ask = |c: &mut Connection, method: &str, args: Value| -> Value { c.call("rpc.call", json!({"obj": obj, "iface": "CoreWizardBackend", "method": method, "args": args})).unwrap() };
    for (method, args) in [
        ("check", json!(["other-app", "net.reach", "example.com"])),
        ("check", json!(["../notes", "net.reach", "example.com"])),
        ("migrate", json!(["other-app", "colour", [], [], {}])),
        ("migrate", json!(["notes", "../../etc/x", [], [], {}])),
        ("migrate", json!(["notes", "a/b", [], [], {}])),
        ("clear_pending", json!(["other-app", "setup"])),
        ("audit", json!(["access.revoke", "x"])),
        ("audit", json!(["wizard.start", "x".repeat(600)])),
    ] {
        let v = ask(&mut c, method, args.clone());
        assert!(v.get("Err").is_some(), "{method} {args}: {v}");
    }
    assert!(calls(&m).is_empty(), "nothing reached the core's environment: {:?}", calls(&m));
    assert!(!m.audit.lock().unwrap().iter().any(|l| l.starts_with("wizard.") || l.starts_with("access.")), "no line of a refused call was written: {:?}", m.audit.lock().unwrap());
    drop(r);
}

#[test]
fn a_program_cannot_name_another_person_for_the_wizard_backend() {
    let m = machine("other");
    let _r = signed_in(&m, "gus");
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    let ok = c.call("rpc.call", json!({"obj": 0, "iface": "AccountsApi", "method": "authenticate", "args": ["gus", "pw-gus-1234"]})).unwrap();
    assert!(ok.get("Ok").is_some(), "{ok}");
    let e = c.call("rpc.call", json!({"obj": 0, "iface": "ServicesFacetB3", "method": "wizard_backend", "args": ["ann"]})).map_err(|e| e.message).unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
}
