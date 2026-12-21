//! The remote client mode picker over a real loopback socket (F-SDK-1424): the program sees and changes only the choice of the person the core
//! bound to its connection, the machine default is for administrators, and a hostile program's forged arguments, unknown words and unsigned
//! connection change nothing. Level: real transport, fake machine.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::AccountsApi;
use iyakki_core_api::contract::RateLimit;
use iyakki_sec::policy::Role;
use iyakki_shared::remotemodes::{Mode, ModeBook, ModeEnv, Readiness};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{serve_client_modes, Host, Obj, RemoteAny, RemoteClientModes, Rpc};
use serde_json::{json, Value};

struct Env(Mutex<Vec<String>>);
impl ModeEnv for Env {
    fn readiness(&self, mode: Mode, _who: &str) -> Readiness {
        if mode == Mode::Frame { Readiness::not(iyakki_shared::remotemodes::Code::NotBuilt, "not built in this image") } else { Readiness::ready() }
    }
    fn is_admin(&self, who: &str) -> bool {
        who == "ann"
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    data: std::path::PathBuf,
    book: Arc<ModeBook>,
    env: Arc<Env>,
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

fn machine(tag: &str, with_object: bool) -> Machine {
    let data = std::path::PathBuf::from("/tmp").join(format!("iyk-cm-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let env = Arc::new(Env(Mutex::default()));
    let book = Arc::new(ModeBook::open(&data, env.clone()));
    let host = Host::new().with_root(Obj::AccountsApi(accounts));
    let host = if with_object { host.with_root(serve_client_modes(book.clone())) } else { host };
    let host = host.with_login_binding();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(Arc::new(host)), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread, data, book, env }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap())
}

fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = rpc(m);
    match r.root("AccountsApi") {
        Some(RemoteAny::AccountsApi(a)) => a.authenticate(who, &format!("pw-{who}-1234")).unwrap(),
        _ => panic!("the accounts trait is generated"),
    };
    r
}

fn raw_call(c: &mut Connection, method: &str, args: Value) -> Result<Value, String> {
    c.call("rpc.call", json!({"obj": 0, "iface": "ClientModes", "method": method, "args": args})).map_err(|e| e.message)
}

#[test]
fn a_connection_nobody_signed_in_on_is_refused_every_call_and_nothing_changes() {
    let m = machine("unbound", true);
    let cm = RemoteClientModes::new(&rpc(&m));
    assert!(cm.status("gus").unwrap_err().contains("nobody is signed in"));
    assert!(cm.set_default("gus", Mode::Browser).unwrap_err().contains("nobody is signed in"));
    assert!(cm.set_person("gus", Some(Mode::Browser)).unwrap_err().contains("nobody is signed in"));
    assert_eq!((m.book.machine_default(), m.book.person_choice("gus")), (Mode::Pixel, None));
    assert!(m.env.0.lock().unwrap().is_empty());
}

#[test]
fn a_person_reads_and_sets_their_own_choice_and_nobody_elses() {
    let m = machine("own", true);
    let gus = RemoteClientModes::new(&signed_in(&m, "gus"));
    let s = gus.status("gus").unwrap();
    assert_eq!((s.person, s.wanted, s.is_admin), (None, Mode::Pixel, false));
    let frame = s.rows.iter().find(|r| r.mode == Mode::Frame).unwrap();
    assert!(!frame.ready && frame.reason == "not built in this image", "not built is said, not hidden");
    let s = gus.set_person("gus", Some(Mode::Browser)).unwrap();
    assert_eq!(s.person, Some(Mode::Browser));
    assert_eq!(m.book.person_choice("gus"), Some(Mode::Browser));
    assert_eq!(m.book.person_choice("ann"), None, "another account is untouched");
    let ann = RemoteClientModes::new(&signed_in(&m, "ann"));
    assert_eq!(ann.status("ann").unwrap().person, None, "another account does not see it");
    assert_eq!(gus.set_person("gus", None).unwrap().person, None);
    assert!(m.env.0.lock().unwrap().iter().any(|l| l == "gus remote.mode.set own choice machine default -> browser"));
}

#[test]
fn a_program_cannot_name_another_account_on_the_raw_wire() {
    let m = machine("forged", true);
    // a connection nobody signed in on
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    assert!(raw_call(&mut c, "set_person", json!(["gus", "frame"])).unwrap_err().contains("nobody is signed in"));
    // gus signs in on a raw connection, then names ann in every way a hostile program could
    let v = c.call("rpc.call", json!({"obj": 0, "iface": "AccountsApi", "method": "authenticate", "args": ["gus", "pw-gus-1234"]})).unwrap();
    assert!(v.get("Ok").is_some(), "{v}");
    for (method, args) in [("set_person", json!(["ann", "frame"])), ("set_default", json!(["ann", "frame"])), ("status", json!(["ann"])), ("set_person", json!(["frame"])), ("set_person", json!([{"user": "ann"}, "frame"])), ("set_person", json!([null, "frame"]))] {
        let e = raw_call(&mut c, method, args.clone()).unwrap_err();
        assert!(e.contains("may not act as") || e.contains("names no account") || e.contains("wrong"), "{method} {args}: {e}");
    }
    assert_eq!((m.book.person_choice("ann"), m.book.machine_default()), (None, Mode::Pixel), "nothing of ann's or the machine's changed");
    let ok = raw_call(&mut c, "set_person", json!(["gus", "browser"])).unwrap();
    assert_eq!(ok["person"], "browser");
    assert_eq!((m.book.person_choice("gus"), m.book.person_choice("ann")), (Some(Mode::Browser), None));
}

#[test]
fn the_machine_default_is_an_administrators_and_a_guest_cannot_force_it_over_the_wire() {
    let m = machine("default", true);
    let gus = RemoteClientModes::new(&signed_in(&m, "gus"));
    let e = gus.set_default("gus", Mode::Browser).unwrap_err();
    assert!(e.contains("Only administrators"), "{e}");
    assert_eq!(m.book.machine_default(), Mode::Pixel);
    let ann = RemoteClientModes::new(&signed_in(&m, "ann"));
    let s = ann.set_default("ann", Mode::Browser).unwrap();
    assert_eq!((s.machine_default, s.is_admin), (Mode::Browser, true));
    assert_eq!(m.book.machine_default(), Mode::Browser);
    assert_eq!(gus.status("gus").unwrap().wanted, Mode::Browser, "a person without a choice follows the default");
    assert!(m.env.0.lock().unwrap().iter().any(|l| l == "ann remote.mode.set machine default pixel -> browser"));
}

#[test]
fn an_unknown_word_is_refused_and_changes_nothing() {
    let m = machine("word", true);
    let gus = RemoteClientModes::new(&signed_in(&m, "gus"));
    let r = rpc(&m);
    let _ = r;
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    c.call("rpc.call", json!({"obj": 0, "iface": "AccountsApi", "method": "authenticate", "args": ["gus", "pw-gus-1234"]})).unwrap();
    let e = raw_call(&mut c, "set_person", json!(["gus", "vnc"])).unwrap_err();
    assert!(e.contains("not a remote client mode"), "{e}");
    assert_eq!(m.book.person_choice("gus"), None);
    assert!(gus.status("gus").is_ok());
}

#[test]
fn a_core_that_serves_no_picker_answers_with_a_reason_not_a_made_up_status() {
    let m = machine("none", false);
    let cm = RemoteClientModes::new(&signed_in(&m, "gus"));
    let e = cm.status("gus").unwrap_err();
    assert!(!e.is_empty(), "{e}");
    assert!(cm.set_person("gus", Some(Mode::Frame)).is_err());
}
