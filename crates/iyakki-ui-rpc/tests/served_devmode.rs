//! Developer mode of the core as the UI program uses it over the socket (F-SPLIT-03, D-SPLIT-10-DEVMODE): what a paired computer queued
//! (`iyakki dev input`, `iyakki dev run`) reaches the program, the program's two flags reach the core only when they change, the answers to a
//! shell-access question cross as asked, and the data folder is the core's. Real loopback transport, a fake developer-mode facet that records
//! what the core was asked.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::DevModeFacet;
use iyakki_core_api::contract::RateLimit;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::devmode::grants::ShellRequest;
use iyakki_shared::devmode::input::InputEv;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use serde_json::{json, Value};
use iyakki_ui_rpc::{remote_devmode, serve_devmode, Host, RemoteDevMode, Rpc};

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn machine(host: Host) -> Machine {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let served = Served {
        hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }),
        settings: None,
        vault: None,
        flows: None,
        assistant: None,
        cameras: None,
            stereo: None,
        appevents: None,
        rpc: Some(Arc::new(host)),
        ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]),
    };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    Machine { addr, stop, thread }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The core's developer mode: records every call with the folder it was given, holds a queue of inputs and of opened apps.
#[derive(Default)]
struct FakeDev {
    calls: Mutex<Vec<String>>,
    input: Mutex<Vec<InputEv>>,
    input_from: Mutex<Vec<(InputEv, String)>>,
    opened: Mutex<Vec<String>>,
    admin_asked: Mutex<Vec<bool>>,
}

impl FakeDev {
    fn log(&self, s: String) {
        self.calls.lock().unwrap().push(s);
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl DevModeFacet for FakeDev {
    fn is_on(&self, data: &Path) -> bool {
        self.log(format!("is_on {}", data.display()));
        true
    }
    fn top_sign(&self, _data: &Path) -> Option<String> {
        Some("DEV".into())
    }
    fn take_input(&self, data: &Path) -> Vec<InputEv> {
        self.log(format!("take_input {}", data.display()));
        std::mem::take(&mut *self.input.lock().unwrap())
    }
    fn take_input_from(&self, data: &Path) -> Vec<(InputEv, String)> {
        self.log(format!("take_input_from {}", data.display()));
        let mut v = std::mem::take(&mut *self.input_from.lock().unwrap());
        v.extend(self.take_input(data).into_iter().map(|e| (e, String::new())));
        v
    }
    fn take_open(&self, _data: &Path) -> Vec<String> {
        std::mem::take(&mut *self.opened.lock().unwrap())
    }
    fn set_secret_focus(&self, _data: &Path, on: bool) {
        self.log(format!("secret {on}"));
    }
    fn set_approval_card(&self, _data: &Path, on: bool) {
        self.log(format!("card {on}"));
    }
    fn shell_pending(&self, _data: &Path) -> Vec<ShellRequest> {
        vec![ShellRequest { kind: "shell".into(), computer: "laptop".into(), account: "amy".into(), as_root: false, minutes: 30, why: "tests".into(), at: 7 }]
    }
    fn shell_approve(&self, _data: &Path, policy: &Policy, user: &str, computer: &str, minutes: u32) -> Result<(String, String), String> {
        self.log(format!("approve {user} {computer} {minutes} admin={}", *policy == Role::Admin.template()));
        Ok(("laptop".into(), "30 minutes".into()))
    }
    fn shell_deny(&self, _data: &Path, _policy: &Policy, _user: &str, _computer: &str) -> Result<(), String> {
        Err("no such request".into())
    }
    fn mobile_offer(&self, _data: &Path, policy: &Policy, user: &str, urls: &[String]) -> Result<(String, String, String, u32), String> {
        self.log(format!("offer {user} admin={} urls={}", *policy == Role::Admin.template(), urls.len()));
        Ok(("iyakki://offer".into(), "abcd efgh".into(), "1234 5678".into(), 10))
    }
    fn compat_lines(&self, _data: &Path, admin: bool) -> Vec<String> {
        self.admin_asked.lock().unwrap().push(admin);
        vec!["line".into()]
    }
}

struct Table;
impl iyakki_shared::store_catalog::Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}
struct Rules;
impl iyakki_core_api::FileScope for Rules {}

/// A machine with two accounts (`ann` administrator, `gus` guest) whose developer mode is `fake`, over a real socket.
fn setup(fake: &Arc<FakeDev>) -> (Machine, Arc<RemoteDevMode>) {
    let data = std::env::temp_dir().join(format!("iyakki-served-devmode-{}-{:p}", std::process::id(), Arc::as_ptr(fake)));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let audit: iyakki_shared::gitkeys::AuditFn = Arc::new(|_, _| {});
    let facet: Arc<dyn DevModeFacet> = fake.clone();
    let host = Host::new().with_root(serve_devmode(facet, PathBuf::from("/the-cores-own-folder"))).with_store_side(Arc::new(Table), audit, accounts, Some(Arc::new(Rules)), data.clone());
    let m = machine(host);
    let rpc = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    (m, remote_devmode(&rpc, 0))
}

#[test]
fn a_key_a_tap_a_swipe_and_a_text_a_computer_queued_reach_the_program_in_order() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    *fake.input.lock().unwrap() = vec![InputEv::Key("Esc".into()), InputEv::Tap(10, 20), InputEv::Swipe(1, 2, 3, 4, 250), InputEv::Text("hello".into())];
    assert_eq!(dev.take_input(Path::new("/the-program-names-this")), vec![InputEv::Key("Esc".into()), InputEv::Tap(10, 20), InputEv::Swipe(1, 2, 3, 4, 250), InputEv::Text("hello".into())]);
    assert!(dev.take_input(Path::new("/x")).is_empty(), "what was taken is gone");
    assert!(fake.calls().iter().all(|c| !c.contains("the-program-names-this")), "the folder the program names is never used: {:?}", fake.calls());
    assert!(fake.calls().iter().any(|c| c == "take_input /the-cores-own-folder"));
}

#[test]
fn an_app_a_computer_asked_to_open_is_handed_over_once() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    fake.opened.lock().unwrap().push("my-tile".into());
    assert_eq!(dev.take_open(Path::new("")), vec!["my-tile".to_string()]);
    assert!(dev.take_open(Path::new("")).is_empty());
}

#[test]
fn the_two_flags_reach_the_core_only_when_they_change() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    for _ in 0..5 {
        dev.set_secret_focus(Path::new(""), false);
        dev.set_approval_card(Path::new(""), false);
    }
    assert!(fake.calls().is_empty(), "the starting values are false: nothing to say {:?}", fake.calls());
    dev.set_secret_focus(Path::new(""), true);
    dev.set_secret_focus(Path::new(""), true);
    dev.set_approval_card(Path::new(""), true);
    dev.set_secret_focus(Path::new(""), false);
    assert_eq!(fake.calls(), ["secret true", "card true", "secret false"]);
}

#[test]
fn the_sign_and_the_switch_are_asked_once_in_a_short_while() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    for _ in 0..50 {
        assert!(dev.is_on(Path::new("")));
        assert_eq!(dev.top_sign(Path::new("")).as_deref(), Some("DEV"));
    }
    assert_eq!(fake.calls().iter().filter(|c| c.starts_with("is_on")).count(), 1, "kept for a moment, not asked on every tick");
}

#[test]
fn the_question_of_a_computer_and_the_answers_cross() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    let pending = dev.shell_pending(Path::new(""));
    assert_eq!((pending[0].computer.as_str(), pending[0].minutes), ("laptop", 30));
    // the policy the program sends is a claim: the core writes the named account's own over it (served_auth::RULES)
    assert_eq!(dev.shell_approve(Path::new(""), &Role::Guest.template(), "ann", "laptop", 30), Ok(("laptop".to_string(), "30 minutes".to_string())));
    assert_eq!(dev.shell_approve(Path::new(""), &Role::Admin.template(), "gus", "laptop", 30), Ok(("laptop".to_string(), "30 minutes".to_string())));
    let calls = fake.calls();
    assert!(calls.iter().any(|c| c == "approve ann laptop 30 admin=true"), "a guest's claim for the administrator is the administrator's own policy: {calls:?}");
    assert!(calls.iter().any(|c| c == "approve gus laptop 30 admin=false"), "an administrator's claim for the guest is the guest's own policy: {calls:?}");
    let n = fake.calls().len();
    assert!(dev.shell_approve(Path::new(""), &Role::Admin.template(), "nobody", "laptop", 30).is_err(), "an account the core does not know is refused");
    assert_eq!(fake.calls().len(), n, "and the facet was never asked");
    assert_eq!(dev.shell_deny(Path::new(""), &Role::Admin.template(), "ann", "laptop"), Err("no such request".to_string()), "a refusal of the core comes back as the refusal");
}

/// The same machine with the accounts of `setup`, an audit log and the connection signed in as `who` (`None`: nobody signed in).
fn setup_as(fake: &Arc<FakeDev>, who: Option<&str>) -> (Machine, Arc<RemoteDevMode>, Arc<Mutex<Vec<String>>>) {
    let data = std::env::temp_dir().join(format!("iyakki-served-devmode-as-{}-{:p}", std::process::id(), Arc::as_ptr(fake)));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let mut store = iyakki_accounts::UserStore::open(&data.join("users.json")).unwrap();
    store.add_local("ann", "pw-ann-1234", Role::Admin).unwrap();
    store.add_local("gus", "pw-gus-1234", Role::Guest).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(Arc::new(Mutex::new(store)));
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let l2 = log.clone();
    let audit: iyakki_shared::gitkeys::AuditFn = Arc::new(move |a, d| l2.lock().unwrap().push(format!("{a} {d}")));
    let facet: Arc<dyn DevModeFacet> = fake.clone();
    let host = Host::new().with_root(iyakki_ui_rpc::Obj::AccountsApi(accounts.clone())).with_root(serve_devmode(facet, PathBuf::from("/the-cores-own-folder")));
    let host = host.with_store_side(Arc::new(Table), audit, accounts, Some(Arc::new(Rules)), data.clone()).with_login_binding();
    let m = machine(host);
    let mut c = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    if let Some(w) = who {
        let v = raw_call(&mut c, "AccountsApi", "authenticate", json!([w, format!("pw-{w}-1234")])).unwrap();
        assert!(v.get("Ok").is_some(), "{v}");
    }
    let rpc = Rpc::new(c);
    (m, remote_devmode(&rpc, 0), log)
}

fn raw_call(c: &mut Connection, iface: &str, method: &str, args: Value) -> Result<Value, String> {
    c.call("rpc.call", json!({"obj": 0, "iface": iface, "method": method, "args": args})).map_err(|e| e.message)
}

#[test]
fn an_administrator_signed_in_in_the_program_gets_the_list_of_peers_and_the_core_audits_it() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev, log) = setup_as(&fake, Some("ann"));
    assert_eq!(dev.compat_lines(Path::new("/the-program-names-this"), true), vec!["line".to_string()]);
    assert_eq!(*fake.admin_asked.lock().unwrap(), vec![true], "the core asked its engine for the peers: the signed-in account is an administrator");
    assert!(fake.calls().iter().all(|c| !c.contains("the-program-names-this")), "the folder the program names is never used");
    let l = log.lock().unwrap();
    assert!(l.iter().any(|x| x.starts_with("devmode.ui.compat_lines") && x.contains("ann") && x.contains("done")), "{l:?}");
    assert!(l.iter().all(|x| !x.contains("pw-")), "{l:?}");
}

#[test]
fn a_plain_person_who_asks_for_the_peers_gets_the_report_without_them_and_the_refusal_is_audited() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev, log) = setup_as(&fake, Some("gus"));
    // the program says admin = true: only a claim; the core reads the account
    assert_eq!(dev.compat_lines(Path::new(""), true), vec!["line".to_string()], "the report itself still comes");
    assert_eq!(*fake.admin_asked.lock().unwrap(), vec![false], "and the engine was never asked for peers on behalf of a guest");
    let l = log.lock().unwrap();
    assert!(l.iter().any(|x| x.starts_with("devmode.ui.compat_lines") && x.contains("gus") && x.contains("refused")), "{l:?}");
}

#[test]
fn on_the_raw_wire_the_peers_are_refused_to_a_guest_and_to_a_connection_nobody_signed_in_on() {
    let fake = Arc::new(FakeDev::default());
    let (m, _dev, log) = setup_as(&fake, None);
    let mut anon = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    for args in [json!([]), json!([true]), json!(["ann"]), json!([true, "ann"])] {
        let e = raw_call(&mut anon, "DevModeFacet", "compat_lines_admin_v1", args).unwrap_err();
        assert!(!e.is_empty());
    }
    let mut guest = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    let v = raw_call(&mut guest, "AccountsApi", "authenticate", json!(["gus", "pw-gus-1234"])).unwrap();
    assert!(v.get("Ok").is_some(), "{v}");
    for args in [json!([]), json!([true]), json!(["ann"]), json!(["gus", true])] {
        let e = raw_call(&mut guest, "DevModeFacet", "compat_lines_admin_v1", args).unwrap_err();
        assert!(e.contains("administrator"), "{e}");
    }
    assert!(fake.admin_asked.lock().unwrap().is_empty(), "the engine never listed peers: {:?}", fake.admin_asked.lock().unwrap());
    assert!(log.lock().unwrap().iter().any(|x| x.contains("refused")), "every refusal is audited");
    // the old call stays the one without peers, whoever asks and whatever it carries
    assert!(raw_call(&mut guest, "DevModeFacet", "compat_lines", json!([])).is_ok());
    assert_eq!(*fake.admin_asked.lock().unwrap(), vec![false]);
}

#[test]
fn a_core_that_does_not_answer_is_a_core_with_developer_mode_off() {
    let m = machine(Host::new());
    let rpc = Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap());
    assert!(RemoteDevMode::connect(&rpc).is_none(), "no object to ask for");
    let dev = remote_devmode(&rpc, 7);
    assert!(!dev.is_on(Path::new("")));
    assert!(dev.top_sign(Path::new("")).is_none());
    assert!(dev.take_input(Path::new("")).is_empty());
    assert!(dev.shell_approve(Path::new(""), &Role::Admin.template(), "amy", "laptop", 1).is_err());
    // never silent: an administrator who cannot get the list of peers is told so in the report, a plain report has nothing to say
    let l = dev.compat_lines(Path::new(""), true);
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].contains("peers") && l[0].contains("could not"), "{l:?}");
    assert!(dev.compat_lines(Path::new(""), false).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------- KI-5920: who pressed

use iyakki_core_api::broker::{Caller, CallerKind, CardAnswer, CardAsk};
use iyakki_core_api::devtrust::{DevLevel, TrustedDevLookup};
use iyakki_core_api::guarded::GestureCard;
use iyakki_shared::devmode_types::trusted::{level_of, TrustLevel, TrustedView};

/// The program's lookup as the shell builds it: the core's own list of trusted computers decides the level; one audit line per answer.
struct Lookup {
    list: Vec<TrustedView>,
    notes: Mutex<Vec<String>>,
}

impl TrustedDevLookup for Lookup {
    fn level(&self, computer: &str) -> DevLevel {
        level_of(&self.list, computer)
    }
    fn note(&self, computer: &str, level: DevLevel, card: &str, app: &str) {
        self.notes.lock().unwrap().push(format!("{card} answered yes for {app} by {} trust of {computer}", level.word()));
    }
}

fn view(computer: &str, level: TrustLevel) -> TrustedView {
    TrustedView { computer: computer.into(), by: "ann".into(), level, until: 0 }
}

/// A press that `sent_by` queued at the core, taken over the socket, then answered by the program's card with the core's list.
fn press_over_rpc(sent_by: &str, list: Vec<TrustedView>, card: &str) -> (CardAnswer, Vec<String>) {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    *fake.input_from.lock().unwrap() = vec![(InputEv::Key("Enter".into()), sent_by.to_string())];
    let got = dev.take_input_from(Path::new("/ignored"));
    assert_eq!(got.len(), 1);
    let clean = !sent_by.chars().any(char::is_control);
    assert_eq!(got[0].1, if clean { sent_by } else { "" }, "the core's name of the sender crosses the socket (a name with a control character reads empty)");
    let lookup = Arc::new(Lookup { list, notes: Mutex::new(Vec::new()) });
    let gc = GestureCard::new(Duration::from_secs(1));
    gc.set_trust(lookup.clone());
    let who = Caller { app: "settings".into(), kind: CallerKind::Builtin, person: "ann".into(), device: "this".into() };
    let a = gc.dispatch_trusted(&got[0].1, || gc.ask(&who, card, "Create"));
    let notes = lookup.notes.lock().unwrap().clone();
    (a, notes)
}

#[test]
fn a_trusted_os_computers_press_answers_the_fleet_card_over_the_socket() {
    let (a, notes) = press_over_rpc("laptop", vec![view("laptop", TrustLevel::Everything)], "fleet.manage");
    assert_eq!(a, CardAnswer::Allow);
    assert_eq!(notes.len(), 1, "one audit line per answer: {notes:?}");
}

#[test]
fn an_app_level_computers_press_does_not_answer_the_fleet_card_over_the_socket() {
    let (a, notes) = press_over_rpc("laptop", vec![view("laptop", TrustLevel::App)], "fleet.manage");
    assert_eq!(a, CardAnswer::Unavailable);
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn an_unknown_or_forged_computer_name_answers_nothing() {
    for forged in ["intruder", "laptop ", "LAPTOP", "laptop\n", "*"] {
        let (a, notes) = press_over_rpc(forged, vec![view("laptop", TrustLevel::Everything)], "fleet.manage");
        assert_eq!(a, CardAnswer::Unavailable, "{forged:?}");
        assert!(notes.is_empty());
    }
}

#[test]
fn a_press_from_an_old_core_with_no_name_answers_nothing_as_before() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    fake.input.lock().unwrap().push(InputEv::Key("Enter".into()));
    let got = dev.take_input_from(Path::new(""));
    assert_eq!(got, vec![(InputEv::Key("Enter".into()), String::new())]);
    // the shell treats an empty name as "not a paired computer's press" and does not open a trusted dispatch at all; and even if it did, no level
    let (a, notes) = press_over_rpc("", vec![view("laptop", TrustLevel::Everything)], "fleet.manage");
    assert_eq!(a, CardAnswer::Unavailable);
    assert!(notes.is_empty());
}

#[test]
fn the_never_list_stays_refused_at_os_trust_over_the_socket() {
    for card in ["vault.reveal", "secret.enter", "licence.consent", "system.disk.install", "devmode.trust.on", "users.add", "account.password.set"] {
        let (a, notes) = press_over_rpc("laptop", vec![view("laptop", TrustLevel::Everything)], card);
        assert_eq!(a, CardAnswer::Unavailable, "{card}");
        assert!(notes.is_empty(), "{card}");
    }
}

#[test]
fn the_audit_line_names_the_card_level_computer_and_app_and_holds_no_secret() {
    let (_, notes) = press_over_rpc("laptop", vec![view("laptop", TrustLevel::Everything)], "fleet.manage");
    assert_eq!(notes, ["fleet.manage answered yes for settings by os development trust of laptop"]);
}

#[test]
fn the_programs_own_calls_cannot_carry_a_level_only_a_name() {
    // the wire has no field for a level: what crosses is the input and the name; the level is read from the core's list by that name
    let fake = Arc::new(FakeDev::default());
    let (_m, dev) = setup(&fake);
    *fake.input_from.lock().unwrap() = vec![(InputEv::Tap(1, 2), "laptop".into())];
    let got = dev.take_input_from(Path::new(""));
    assert_eq!(got, vec![(InputEv::Tap(1, 2), "laptop".to_string())]);
    assert!(dev.take_input_from(Path::new("")).is_empty(), "taken once");
}

/// KI-18401: asking whether the core serves the offer never makes one (no token is spent), and a core that has the call answers yes once.
#[test]
fn the_question_whether_the_core_serves_the_offer_makes_no_offer() {
    let fake = Arc::new(FakeDev::default());
    let (_m, dev, _log) = setup_as(&fake, Some("ann"));
    assert!(dev.serves_mobile_offer(Path::new("")), "a core with the call says yes");
    assert!(dev.serves_mobile_offer(Path::new("")), "the answer is kept");
    assert!(!fake.calls().iter().any(|c| c.starts_with("offer")), "no offer was made by asking: {:?}", fake.calls());
}

#[test]
fn a_pairing_offer_crosses_with_the_account_policy_and_is_refused_to_a_guest_on_the_wire() {
    let fake = Arc::new(FakeDev::default());
    let (m, dev, _log) = setup_as(&fake, Some("ann"));
    let urls = vec!["https://a.local".to_string(), "https://b.local".to_string()];
    let r = dev.mobile_offer(Path::new(""), &Role::Admin.template(), "ann", &urls).unwrap();
    assert_eq!(r, ("iyakki://offer".to_string(), "abcd efgh".to_string(), "1234 5678".to_string(), 10));
    assert!(fake.calls().iter().any(|c| c == "offer ann admin=true urls=2"), "{:?}", fake.calls());
    let mut guest = Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap();
    let v = raw_call(&mut guest, "AccountsApi", "authenticate", json!(["gus", "pw-gus-1234"])).unwrap();
    assert!(v.get("Ok").is_some(), "{v}");
    let e = raw_call(&mut guest, "DevModeFacet", "mobile_offer", json!(["gus", Role::Admin.template(), urls])).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    assert!(fake.calls().iter().all(|c| !c.starts_with("offer gus")), "{:?}", fake.calls());
}
