//! The facets of the `Core` handle that SDK apps use, over a real loopback socket with two real accounts (F-SDK-723, D-SPLIT-10-FACETS): app data,
//! desktop choices, screens, files, home files, app actions, app events and the terminal. For each: allowed for the signed-in person, refused
//! across accounts (also when a hostile program sends the call straight on the wire), refused when nobody is signed in, audited by names (never
//! a value), and a path that walks out refused. The last test is the golden guard: every method of the `Core` trait is either served or named
//! as quiet with its reason, and the handle of the program overrides exactly the served ones.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::AccountsApi;
use iyakki_core_api::appevents::{payload, AppEvents, Payload, Val};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::files::{FileChange, Files};
use iyakki_core_api::{AppData, Core, Desktop, HomeFiles, HostFacts, Monitors};
use iyakki_core_fake::{FakeAppActions, FakeAppEvents, FakeCore};
use iyakki_sec::policy::Role;
use iyakki_shared::store_catalog::Fetch;
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope as WireScope, Transport};
use iyakki_ui_rpc::{remote_app_actions, remote_app_data, remote_app_events, remote_app_tools, serve_core_app_tools, remote_core_terminal, remote_desktop, remote_files_facet, remote_home_files, remote_monitors, serve_core_app_actions, serve_core_app_data, serve_core_app_events, serve_core_desktop, serve_core_files, serve_core_home_files, serve_core_monitors, serve_core_port_files, remote_port_files, serve_core_terminal, Host, Obj, RemoteAny, Rpc};
use iyakki_core_api::appactions::AppActions;

struct Table;
impl Fetch for Table {
    fn get(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}
struct Rules;
impl iyakki_core_api::FileScope for Rules {}

/// The pure waiting list of the open-address facet over a fixed clock (the real core adds the audit; F-SDK-3904).
#[derive(Default)]
struct BookOpen(iyakki_core_api::openaddr::OpenBook);
impl iyakki_core_api::openaddr::OpenAddress for BookOpen {
    fn ask(&self, user: &str, app: &str, address: &str) -> Result<iyakki_core_api::openaddr::AddressCard, String> {
        self.0.ask(user, app, address, 1000)
    }
    fn answer(&self, user: &str, id: &str, allow: bool) -> Result<Option<String>, String> {
        self.0.answer(user, id, allow, 1001)
    }
}

/// The fake core with the two facets the fake itself does not carry.
struct TestCore {
    fake: Arc<FakeCore>,
    actions: Arc<FakeAppActions>,
    events: Arc<FakeAppEvents>,
    open: BookOpen,
    /// The post-quantum status facet (F-PQ-03): two endpoints; `ann` (the administrator of this machine) may switch.
    pq: iyakki_core_api::pqsec::FakePq,
}

impl Core for TestCore {
    fn pq_security(&self) -> &dyn iyakki_core_api::pqsec::PqSecurity {
        &self.pq
    }
    fn open_address(&self) -> &dyn iyakki_core_api::openaddr::OpenAddress {
        &self.open
    }
    fn mixer(&self) -> &dyn iyakki_core_api::Mixer {
        self.fake.mixer()
    }
    fn app_status(&self) -> &dyn iyakki_core_api::AppStatuses {
        self.fake.app_status()
    }
    fn app_data(&self) -> &dyn AppData {
        self.fake.app_data()
    }
    fn desktop(&self) -> &dyn Desktop {
        self.fake.desktop()
    }
    fn monitors(&self) -> &dyn Monitors {
        self.fake.monitors()
    }
    fn files(&self) -> &dyn Files {
        self.fake.files()
    }
    fn home_files(&self) -> &dyn HomeFiles {
        self.fake.home_files()
    }
    fn port_files(&self) -> &dyn iyakki_core_api::PortFiles {
        self.fake.port_files()
    }
    fn host_files(&self) -> &dyn iyakki_core_api::HostFilesCore {
        self.fake.host_files()
    }
    fn terminal(&self) -> &dyn iyakki_core_api::Terminal {
        self.fake.terminal()
    }
    fn host(&self) -> &dyn iyakki_core_api::HostFacts {
        self.fake.host()
    }
    fn cloud(&self) -> &dyn iyakki_core_api::CloudModes {
        self.fake.cloud()
    }
    fn braille(&self) -> &dyn iyakki_core_api::BrailleLink {
        self.fake.braille()
    }
    fn media(&self) -> &dyn iyakki_core_api::Media {
        self.fake.media()
    }
    fn browser(&self) -> &dyn iyakki_core_api::BrowserSessions {
        self.fake.browser()
    }
    fn startup(&self) -> &dyn iyakki_core_api::StartupFacts {
        self.fake.startup()
    }
    fn ui_socket(&self) -> &dyn iyakki_core_api::UiSocket {
        self.fake.ui_socket()
    }
    fn app_actions(&self) -> &dyn AppActions {
        self.actions.as_ref()
    }
    fn app_events(&self) -> &dyn AppEvents {
        self.events.as_ref()
    }
    fn app_tools(&self) -> &dyn iyakki_core_api::AppTools {
        self.fake.app_tools_fake()
    }
}

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The same host over a socket that is not the machine's own screen (a chat or remote connection, transport Relay).
    remote_addr: String,
    remote_thread: Option<std::thread::JoinHandle<()>>,
    data: std::path::PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
    core: Arc<TestCore>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(t) = self.remote_thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// Two accounts (`ann` administrator, `gus` guest), the real accounts object, the facets of a fake core, binding on.
fn machine(tag: &str) -> Machine {
    let data = std::env::temp_dir().join(format!("iyakki-served-facets-{}-{tag}", std::process::id()));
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
    let fake = Arc::new(FakeCore::new());
    let actions = Arc::new(FakeAppActions::default());
    let events = Arc::new(FakeAppEvents::new());
    let core = Arc::new(TestCore { fake, actions, events, open: BookOpen::default(), pq: iyakki_core_api::pqsec::FakePq::new(&["relay", "link"]).with_admins(&["ann"]) });
    let c: Arc<dyn Core> = core.clone();
    let term = Arc::new(Terminal(core.clone()));
    let host = Host::new()
        .with_root(Obj::AccountsApi(accounts.clone()))
        .with_root(serve_core_app_data(c.clone(), audit_fn.clone()))
        .with_root(serve_core_desktop(c.clone(), audit_fn.clone()))
        .with_root(serve_core_monitors(c.clone(), audit_fn.clone()))
        .with_root(serve_core_files(c.clone(), audit_fn.clone()))
        .with_root(serve_core_home_files(c.clone()))
        .with_root(serve_core_port_files(c.clone(), audit_fn.clone()))
        .with_root(serve_core_host_files(c.clone(), audit_fn.clone()))
        .with_root(serve_core_app_actions(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_open_address(c.clone()))
        .with_root(iyakki_ui_rpc::serve_core_pq_security(c.clone()))
        .with_root(serve_core_app_events(c.clone(), audit_fn.clone()))
        .with_root(serve_core_app_tools(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_host(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_cloud(c.clone()))
        .with_root(iyakki_ui_rpc::serve_core_braille(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_media(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_browser(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_ui_socket(c.clone(), audit_fn.clone()))
        .with_root(iyakki_ui_rpc::serve_core_startup(c.clone()))
        .with_root(serve_core_terminal(term));
    let host = Arc::new(host.with_store_side(Arc::new(Table), audit_fn, accounts, Some(Arc::new(Rules)), data.clone()).with_login_binding());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let l2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let remote_addr = l2.local_addr().unwrap().to_string();
    let served = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host.clone()), appevents: None, ctx: CallContext::remote("ui", Transport::LocalSocket, &[WireScope::SETTINGS_READ]) };
    let served2 = Served { hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: Some(host), appevents: None, ctx: CallContext::remote("chat", Transport::Relay, &[WireScope::SETTINGS_READ]) };
    let s2 = stop.clone();
    let thread = Some(std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap()));
    let s3 = stop.clone();
    let remote_thread = Some(std::thread::spawn(move || serve(l2, Arc::new(served2), s3).unwrap()));
    Machine { addr, stop, thread, remote_addr, remote_thread, data, audit, core }
}

/// The terminal facet of the test core as an owned object the root can hold.
struct Terminal(Arc<TestCore>);
impl iyakki_core_api::Terminal for Terminal {
    fn open(&self, u: &str, a: &str) -> Result<iyakki_core_api::terminal::TermOpen, String> {
        self.0.terminal().open(u, a)
    }
    fn run(&self, u: &str, s: &str, l: &str) -> Result<iyakki_core_api::terminal::TermReply, String> {
        self.0.terminal().run(u, s, l)
    }
    fn close(&self, u: &str, s: &str) {
        self.0.terminal().close(u, s)
    }
}

fn rpc(m: &Machine) -> Rpc {
    Rpc::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(10)).unwrap())
}

/// A connection with `who` signed in by password.
fn signed_in(m: &Machine, who: &str) -> Rpc {
    let r = rpc(m);
    let a = match r.root("AccountsApi") {
        Some(RemoteAny::AccountsApi(a)) => a,
        _ => panic!("the trait is generated"),
    };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

/// A connection over the remote (chat) socket with `who` signed in by password.
fn signed_in_remote(m: &Machine, who: &str) -> Rpc {
    let r = Rpc::new(Connection::tcp(m.remote_addr.as_str(), Duration::from_secs(10)).unwrap());
    let a = match r.root("AccountsApi") {
        Some(RemoteAny::AccountsApi(a)) => a,
        _ => panic!("the trait is generated"),
    };
    a.authenticate(who, &format!("pw-{who}-1234")).unwrap();
    r
}

fn lines(m: &Machine) -> Vec<String> {
    m.audit.lock().unwrap().clone()
}

fn refused(e: &str) -> bool {
    e.contains("not served over the UI socket")
}

// ---------------------------------------------------------------------------------------------------------------- app data

#[test]
fn app_data_is_the_signed_in_persons_own_and_survives_a_new_connection() {
    let m = machine("data");
    let ann = remote_app_data(&signed_in(&m, "ann"), 0);
    ann.set("ann", "calendar", "report", "line one\nline \"two\"").unwrap();
    assert_eq!(ann.get("ann", "calendar", "report").as_deref(), Some("line one\nline \"two\""));
    assert_eq!(ann.keys("ann", "calendar"), ["report"]);
    // the program restarted: a new connection, signed in again, finds it (the core keeps it)
    let again = remote_app_data(&signed_in(&m, "ann"), 0);
    assert_eq!(again.get("ann", "calendar", "report").as_deref(), Some("line one\nline \"two\""));
    again.remove("ann", "calendar", "report").unwrap();
    assert_eq!(again.get("ann", "calendar", "report"), None);
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("appdata.set ann calendar report 19 bytes via the UI program: done")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("appdata.remove ann calendar report")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("line one")), "a value is never in the log: {a:?}");
}

#[test]
fn app_data_of_another_account_is_refused_also_on_the_raw_wire() {
    let m = machine("data-x");
    remote_app_data(&signed_in(&m, "ann"), 0).set("ann", "calendar", "k", "secret").unwrap();
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_app_data(&gus_rpc, 0);
    assert_eq!(gus.get("ann", "calendar", "k"), None, "gus cannot read ann's data");
    let e = gus.set("ann", "calendar", "k", "x").unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(gus.remove("ann", "calendar", "k").is_err() && gus.keys("ann", "calendar").is_empty());
    let e = gus_rpc.call::<Value>("CoreAppData", 0, "get", serde_json::json!(["ann", "calendar", "k"])).unwrap_err();
    assert!(refused(&e), "{e}");
    assert_eq!(remote_app_data(&signed_in(&m, "ann"), 0).get("ann", "calendar", "k").as_deref(), Some("secret"), "nothing changed");
    assert!(!lines(&m).iter().any(|l| l.contains("appdata.set ann calendar k 1 bytes")), "the refused write never ran: {:?}", lines(&m));
}

#[test]
fn nobody_signed_in_means_nothing_is_stored_or_read() {
    let m = machine("data-none");
    let r = remote_app_data(&rpc(&m), 0);
    assert!(refused(&r.set("ann", "calendar", "k", "v").unwrap_err()));
    assert_eq!(r.get("ann", "calendar", "k"), None);
    assert!(lines(&m).is_empty());
}

use serde_json::Value;

// ---------------------------------------------------------------------------------------------------------------- desktop and screens

#[test]
fn desktop_choices_are_per_person_and_audited() {
    let m = machine("desktop");
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_desktop(&ann_rpc, 0);
    ann.set_dock("ann", &["calendar".to_string(), "chat".to_string()]).unwrap();
    ann.set_wallpaper("ann", "dusk").unwrap();
    ann.set_screen_dock("ann", 1, "left").unwrap();
    assert_eq!(ann.dock("ann"), Some(vec!["calendar".to_string(), "chat".to_string()]));
    assert_eq!(ann.wallpaper("ann").as_deref(), Some("dusk"));
    assert_eq!(ann.screen_dock("ann", 1).as_deref(), Some("left"));
    let gus = remote_desktop(&signed_in(&m, "gus"), 0);
    assert!(refused(&gus.set_dock("ann", &["x".to_string()]).unwrap_err()));
    assert_eq!(gus.wallpaper("ann"), None);
    assert_eq!(gus.dock("gus"), None, "gus has chosen nothing");
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("desktop.dock ann 2 apps via the UI program: done")) && a.iter().any(|l| l.starts_with("desktop.wallpaper ann dusk")), "{a:?}");
}

#[test]
fn screen_brightness_needs_somebody_signed_in_and_every_change_names_who() {
    let m = machine("monitors");
    m.core.fake.monitors_fake().set_screens(&[("scr-1", "Desk screen", 40)]);
    assert!(refused(&remote_monitors(&rpc(&m), 0).choose(Some("scr-1")).unwrap_err()), "nobody is signed in");
    assert!(remote_monitors(&rpc(&m), 0).list().is_empty());
    let mon = remote_monitors(&signed_in(&m, "gus"), 0);
    let l = mon.list();
    assert_eq!((l.len(), l[0].percent.clone(), l[0].chosen), (1, Ok(40), false));
    mon.choose(Some("scr-1")).unwrap();
    assert_eq!(mon.set_brightness(70), Ok(70));
    assert_eq!(m.core.fake.monitors_fake().percent_of("scr-1"), Some(70));
    assert!(mon.choose(Some("nope")).is_err());
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("monitors.choose gus scr-1")) && a.iter().any(|l| l.starts_with("monitors.brightness gus 70 percent via the UI program: done")), "{a:?}");
}

/// F-SDK-7498 (lane W4-W2, D-1202-9): the UI program can ask whether the core serves the monitors. Nobody signed in is a core that does not answer (false, not
/// "no screens"); signed in, a served facet says true even when no screen is there.
#[test]
fn the_ui_program_can_tell_a_core_that_did_not_serve_the_monitors_from_one_with_no_screen() {
    let m = machine("monitors-served");
    assert!(!remote_monitors(&rpc(&m), 0).served(), "nobody is signed in: the core did not answer");
    let mon = remote_monitors(&signed_in(&m, "gus"), 0);
    assert!(mon.list().is_empty(), "no screen");
    assert!(mon.served(), "but the facet is served");
}

// ---------------------------------------------------------------------------------------------------------------- files

#[test]
fn files_list_read_and_ask_to_change_inside_the_persons_home_only() {
    let m = machine("files");
    let tree = m.core.fake.file_tree_fake();
    tree.put_dir("ann", "docs");
    tree.put_file("ann", "docs/a.txt", "hello from ann");
    tree.put_file("gus", "mine.txt", "gus text");
    let ann = remote_files_facet(&signed_in(&m, "ann"), 0);
    let l = ann.list("ann", "").unwrap();
    assert_eq!(l.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["docs"]);
    assert_eq!(ann.list("ann", "docs").unwrap().entries[0].name, "a.txt");
    assert_eq!(ann.read_text("ann", "docs/a.txt", 1000).unwrap(), "hello from ann");
    assert_eq!(ann.read_bytes("ann", "docs/a.txt", 1000).unwrap(), b"hello from ann");
    // a path that walks out never reaches the facet
    for bad in ["..", "../gus/mine.txt", "docs/../../gus", "/etc/passwd", "docs//a.txt", "./docs"] {
        assert!(ann.list("ann", bad).is_err(), "{bad}");
        assert!(ann.read_text("ann", bad, 100).is_err(), "{bad}");
        assert!(ann.read_bytes("ann", bad, 100).is_err(), "{bad}");
    }
    // another account's home is another account's
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_files_facet(&gus_rpc, 0);
    assert!(refused(&gus.list("ann", "").unwrap_err()));
    assert!(refused(&gus.read_text("ann", "docs/a.txt", 100).unwrap_err()));
    assert_eq!(gus.read_text("gus", "mine.txt", 100).unwrap(), "gus text");
    assert!(gus.read_text("gus", "docs/a.txt", 100).is_err(), "gus sees no file of ann under his own name");
    // a change only asks; nothing is done until the person answers, and each step is audited by names
    let ask = ann.change("ann", &FileChange::Save { path: "docs/new.txt".into(), text: "the private text".into() }).unwrap();
    assert_eq!(tree.text_of("ann", "docs/new.txt"), None, "asking changes nothing");
    assert!(refused(&gus.decide("ann", &ask.call, true).unwrap_err()), "gus cannot answer ann's question");
    assert!(gus.decide("gus", &ask.call, true).is_err(), "nor under his own name");
    assert!(ann.change("ann", &FileChange::Trash { path: "../gus".into() }).is_err());
    ann.decide("ann", &ask.call, true).unwrap();
    assert_eq!(tree.text_of("ann", "docs/new.txt").as_deref(), Some("the private text"));
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("files.change.asked ann") && l.contains("docs/new.txt") && l.contains("waiting")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("files.change.answered ann") && l.contains("yes") && l.contains("done")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("the private text")), "the text of a save is never in the log: {a:?}");
}

#[test]
fn the_cloud_drive_door_crosses_the_wire_for_the_signed_in_person_and_the_files_app_only() {
    use iyakki_core_api::clouddrive::{DriveReply, DriveReq, GOOGLE};
    let m = machine("cloud-drive");
    m.core.fake.file_tree_fake().cloud.register();
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_files_facet(&ann_rpc, 0);
    let st = DriveReq::Status { provider: GOOGLE.into() };
    let DriveReply::Status(s) = ann.cloud_drive("ann", "files", &st).unwrap() else { panic!() };
    assert!(s.configured && !s.connected);
    // the core's own rule: only the Files app
    assert_eq!(ann.cloud_drive("ann", "chat", &st).unwrap_err(), "Only the Files app can use Google Drive.");
    // another account's name is refused on the wire, also with a raw call
    assert!(refused(&ann.cloud_drive("gus", "files", &st).unwrap_err()));
    let e = ann_rpc.call::<Value>("CoreFiles", 0, "cloud_drive", serde_json::json!(["gus", "files", st])).unwrap_err();
    assert!(refused(&e), "{e}");
    // a bad path never leaves the UI program
    assert!(ann.cloud_drive("ann", "files", &DriveReq::List { provider: GOOGLE.into(), dir: "../x".into() }).is_err());
    // nobody signed in: nothing is served
    let none = remote_files_facet(&rpc(&m), 0);
    assert!(refused(&none.cloud_drive("ann", "files", &st).unwrap_err()));
}

#[test]
fn the_object_storage_door_crosses_the_wire_for_the_signed_in_person_and_the_files_app_only() {
    use iyakki_core_api::objectdoor::{b64_encode, ObjectReply, ObjectReq, SecretText};
    let m = machine("object-store");
    m.core.fake.file_tree_fake().objects.add_store("nas", "backup");
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_files_facet(&ann_rpc, 0);
    let put = ObjectReq::Put { label: "nas".into(), key: "a.txt".into(), bytes_b64: b64_encode(b"hello") };
    ann.object_store("ann", "files", &put).unwrap();
    let ObjectReply::Entries { bucket, entries, .. } = ann.object_store("ann", "files", &ObjectReq::List { label: "nas".into(), prefix: String::new() }).unwrap() else { panic!() };
    assert_eq!((bucket.as_str(), entries.len(), entries[0].size), ("backup", 1, 5));
    // a key of the person crosses once, in a save, and is in no reply
    let save = ObjectReq::Save { label: "box".into(), address: "https://h/b".into(), access_key: SecretText("AKIAWIRE".into()), secret_key: SecretText("SECRETWIRE".into()), region: String::new() };
    let said = format!("{:?}", ann.object_store("ann", "files", &save).unwrap());
    assert!(!said.contains("SECRETWIRE") && !said.contains("AKIAWIRE"), "{said}");
    // the core's own rule: only the Files app
    assert!(ann.object_store("ann", "chat", &ObjectReq::Places).unwrap_err().contains("only the Files app"));
    // another account's name is refused on the wire, also with a raw call
    assert!(refused(&ann.object_store("gus", "files", &ObjectReq::Places).unwrap_err()));
    let e = ann_rpc.call::<Value>("CoreFiles", 0, "object_store", serde_json::json!(["gus", "files", ObjectReq::Places])).unwrap_err();
    assert!(refused(&e), "{e}");
    // a bad key never leaves the UI program
    assert!(ann.object_store("ann", "files", &ObjectReq::Get { label: "nas".into(), key: "../x".into() }).is_err());
    // nobody signed in: nothing is served
    let none = remote_files_facet(&rpc(&m), 0);
    assert!(refused(&none.object_store("ann", "files", &ObjectReq::Places).unwrap_err()));
}

/// A made-up folder of the window's computer with one file (the connector side of the host door).
struct OneFile;
impl iyakki_core_api::hostdoor::DoorConnector for OneFile {
    fn list(&self, _dir: &str) -> Result<Vec<iyakki_core_api::hostdoor::DoorEntry>, String> {
        Ok(vec![iyakki_core_api::hostdoor::DoorEntry { name: "a.txt".into(), is_dir: false, size: 2 }])
    }
    fn read(&self, _path: &str, _max: usize) -> Result<Vec<u8>, String> {
        Ok(b"hi".to_vec())
    }
    fn exists(&self, _path: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn write(&self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), String> {
        Ok(())
    }
    fn mkdir(&self, _path: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn the_host_door_crosses_the_wire_for_the_signed_in_person_and_the_files_app_only() {
    use iyakki_core_api::hostdoor::{Direction, DoorReply, DoorReq, Exists};
    let m = machine("host-door");
    let card = m.core.fake.file_tree_fake().door.offer("ann", "Ann's laptop", "Photos", "one-time-handle-00000001", Arc::new(OneFile)).unwrap();
    let DoorReply::Card { call, .. } = card else { panic!() };
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_files_facet(&ann_rpc, 0);
    let DoorReply::Done { .. } = ann.host_door("ann", "files", &DoorReq::OfferAnswer { call, approve: true }).unwrap() else { panic!() };
    let DoorReply::Listing { entries, .. } = ann.host_door("ann", "files", &DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    assert_eq!(entries[0].name, "a.txt");
    let ask = DoorReq::CopyAsk { direction: Direction::In, paths: vec!["a.txt".into()], dest: "Uploads".into(), exists: Exists::Fail };
    let DoorReply::Card { call, words } = ann.host_door("ann", "files", &ask).unwrap() else { panic!() };
    assert!(words.contains("Ann's laptop"), "{words}");
    ann.host_door("ann", "files", &DoorReq::CopyAnswer { call, approve: true }).unwrap();
    let DoorReply::Queue { jobs } = ann.host_door("ann", "files", &DoorReq::Step).unwrap() else { panic!() };
    assert_eq!(jobs.len(), 1);
    // the core's own rule: only the Files app
    assert_eq!(ann.host_door("ann", "chat", &DoorReq::Status).unwrap_err(), "Only the Files app can use the computer's folder.");
    // another account's name is refused on the wire, also with a raw call
    assert!(refused(&ann.host_door("gus", "files", &DoorReq::Status).unwrap_err()));
    let e = ann_rpc.call::<Value>("CoreFiles", 0, "host_door", serde_json::json!(["gus", "files", DoorReq::Status])).unwrap_err();
    assert!(refused(&e), "{e}");
    // a bad path never leaves the UI program
    assert!(ann.host_door("ann", "files", &DoorReq::List { dir: "../x".into() }).is_err());
    // nobody signed in: nothing is served
    let none = remote_files_facet(&rpc(&m), 0);
    assert!(refused(&none.host_door("ann", "files", &DoorReq::Status).unwrap_err()));
}

/// F-SDK-9571 (test first): the usage and the gathered views of the apps' folders cross the wire for the signed-in person only, by the app's own path; a wrong word and a wrong count are refused on the way
/// out and again in the core; the rows are the person's own and nobody signed in is served nothing.
#[test]
fn the_app_data_rows_cross_the_wire_for_the_signed_in_person_only() {
    let m = machine("app-data-rows");
    let tree = m.core.fake.file_tree_fake();
    tree.put_app_usage("ann", "notes", 100, None);
    tree.put_app_usage("ann", "mail", 3000, Some(64 << 20));
    tree.put_app_usage("gus", "chat", 7, None);
    tree.put_app_row("ann", "pictures", "photos", "/photo/a.jpg", 10);
    tree.put_app_row("ann", "pictures", "camera", "/photo/b.jpg", 2048);
    tree.put_app_row("ann", "documents", "notes", "/document/n.txt", 5);
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_files_facet(&ann_rpc, 0);
    let u = ann.app_data_usage("ann").unwrap();
    assert_eq!(u.iter().map(|r| (r.app.as_str(), r.used, r.limit)).collect::<Vec<_>>(), [("mail", 3000, Some(64 << 20)), ("notes", 100, None)], "biggest first, and only ann's apps");
    let (rows, left) = ann.app_data_view("ann", "pictures", 10).unwrap();
    assert_eq!((rows.len(), left), (2, 0));
    assert_eq!(rows[0].path, "/photo/a.jpg", "the app's own path");
    assert_eq!(ann.app_data_view("ann", "pictures", 1).unwrap().1, 1, "the rest is counted");
    assert!(ann.app_data_view("ann", "videos", 5).unwrap().0.is_empty());
    // a wrong word or count never leaves the UI program, and a raw call is refused by the core
    assert!(ann.app_data_view("ann", "../etc", 5).is_err());
    assert!(ann.app_data_view("ann", "pictures", 0).is_err());
    let v = ann_rpc.call::<Value>("CoreFiles", 0, "app_data_view", serde_json::json!(["ann", "../etc", 5])).unwrap();
    assert!(v["Err"].as_str().is_some_and(|e| e.contains("pictures, videos, audio or documents")), "{v}");
    // another account's name is refused on the wire
    assert!(refused(&ann.app_data_usage("gus").unwrap_err()));
    let e = ann_rpc.call::<Value>("CoreFiles", 0, "app_data_usage", serde_json::json!(["gus"])).unwrap_err();
    assert!(refused(&e), "{e}");
    // nobody signed in: nothing is served
    let none = remote_files_facet(&rpc(&m), 0);
    assert!(refused(&none.app_data_usage("ann").unwrap_err()));
    assert!(refused(&none.app_data_view("ann", "pictures", 5).unwrap_err()));
}

#[test]
fn home_files_name_only_the_persons_markdown() {
    let m = machine("home");
    let fake = &m.core.fake;
    fake.files_fake().put("ann", "notes.md", "# notes");
    let ann = remote_home_files(&signed_in(&m, "ann"), 0);
    assert_eq!(ann.list_markdown("ann"), ["notes.md"]);
    assert_eq!(ann.read_markdown("ann", "notes.md").unwrap(), "# notes");
    assert!(ann.read_markdown("ann", "../gus/x.md").is_err());
    assert!(ann.read_markdown("ann", "/etc/passwd").is_err());
    let gus = remote_home_files(&signed_in(&m, "gus"), 0);
    assert!(gus.list_markdown("ann").is_empty());
    assert!(gus.read_markdown("ann", "notes.md").is_err());
}

// ---------------------------------------------------------------------------------------------------------------- the ports' files (F-SDK-1300)

use iyakki_core_api::PortFiles;

fn port_world(m: &Machine) {
    let f = m.core.fake.port_files_fake();
    f.allow_read("ann", "/home/ann");
    f.allow_read("gus", "/home/gus");
    f.make_admin("ann");
    f.put("/home/ann/Downloads/a.PDF", b"%PDF-ann");
    f.put("/home/ann/Downloads/b.txt", b"text");
    f.put("/home/ann/media/STICK/x.bin", b"x");
    f.put("/home/gus/mine.txt", b"gus");
}

#[test]
fn files_for_the_ports_are_read_by_the_core_under_the_persons_rules_and_audited_by_names() {
    let m = machine("port-files");
    port_world(&m);
    let ann = remote_port_files(&signed_in(&m, "ann"), 0);
    let st = ann.stat("ann", "/home/ann/Downloads/a.PDF").unwrap();
    assert_eq!((st.len, st.is_file, st.is_dir), (8, true, false));
    assert_eq!(ann.read("ann", "/home/ann/Downloads/a.PDF", 100).unwrap(), b"%PDF-ann");
    assert!(ann.read("ann", "/home/ann/Downloads/a.PDF", 3).unwrap_err().contains("bigger"), "the caller's limit holds");
    assert_eq!(ann.list_ext("ann", "/home/ann/Downloads", "pdf", 10).unwrap(), [("a.PDF".to_string(), "/home/ann/Downloads/a.PDF".to_string())]);
    assert_eq!(ann.list_dirs("ann", "/home/ann/media", 10).unwrap(), [("STICK".to_string(), "/home/ann/media/STICK".to_string())]);
    // the person's file rules are the core's: a path outside is refused in words, and the refusal is a line of the audit log by names
    let e = ann.read("ann", "/etc/shadow", 100).unwrap_err();
    assert!(e.contains("permission denied") && e.contains("/etc/shadow"), "{e}");
    assert!(ann.read("ann", "/home/ann/../gus/mine.txt", 100).is_err(), "no walking out");
    assert_eq!(ann.write_copy_beside("ann", "/home/ann/Downloads/a.PDF", "filled", b"%PDF-copy").unwrap(), "a (filled).PDF");
    assert_eq!(ann.write_copy_beside("ann", "/home/ann/Downloads/a.PDF", "filled", b"%PDF-copy2").unwrap(), "a (filled 2).PDF", "never over a copy that is there");
    assert_eq!(m.core.fake.port_files_fake().bytes("/home/ann/Downloads/a (filled).PDF").unwrap(), b"%PDF-copy");
    assert!(ann.write_copy_beside("ann", "/etc/x.pdf", "filled", b"x").is_err() && ann.write_copy_beside("ann", "/home/ann/Downloads/a.PDF", "../x", b"x").is_err(), "outside the rules, and a tag that is not a word");
    ann.remove_inside("ann", "/home/ann/Downloads", "b.txt").unwrap();
    assert!(!m.core.fake.port_files_fake().has("/home/ann/Downloads/b.txt"));
    assert!(ann.remove_inside("ann", "/home/ann/Downloads", "../a.PDF").is_err());
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("files.port.refused ann read shadow via the UI program")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("%PDF") || l.contains("secret")), "what is in a file is never in the log: {a:?}");
    let core_log = m.core.fake.port_files_fake().log();
    assert!(core_log.iter().any(|l| l == "files.port.read a.PDF 8 bytes") && core_log.iter().any(|l| l == "files.port.remove b.txt"), "{core_log:?}");
}

#[test]
fn files_for_the_ports_of_another_account_are_refused_also_on_the_raw_wire() {
    let m = machine("port-files-x");
    port_world(&m);
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_port_files(&gus_rpc, 0);
    assert_eq!(gus.read("gus", "/home/gus/mine.txt", 100).unwrap(), b"gus");
    for e in [
        gus.read("ann", "/home/ann/Downloads/a.PDF", 100).unwrap_err(),
        gus.stat("ann", "/home/ann/Downloads/a.PDF").map(|_| ()).unwrap_err(),
        gus.list_ext("ann", "/home/ann/Downloads", "pdf", 5).map(|_| ()).unwrap_err(),
        gus.list_dirs("ann", "/home/ann/media", 5).map(|_| ()).unwrap_err(),
        gus.remove_inside("ann", "/home/ann/Downloads", "a.PDF").unwrap_err(),
        gus.write_copy_beside("ann", "/home/ann/Downloads/a.PDF", "filled", b"x").unwrap_err(),
        gus.config_get("ann", "mesh").unwrap_err(),
        gus.config_set("ann", "mesh", "{}").unwrap_err(),
    ] {
        assert!(refused(&e), "{e}");
    }
    let e = gus_rpc.call::<Value>("CorePortFiles", 0, "read", serde_json::json!(["ann", "/home/ann/Downloads/a.PDF", 100])).unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(m.core.fake.port_files_fake().has("/home/ann/Downloads/a.PDF"), "nothing was removed");
    // gus under his own name still has no right to ann's folder
    assert!(gus.read("gus", "/home/ann/Downloads/a.PDF", 100).unwrap_err().contains("permission denied"));
}

#[test]
fn nobody_signed_in_reads_no_file_for_a_port() {
    let m = machine("port-files-none");
    port_world(&m);
    let r = remote_port_files(&rpc(&m), 0);
    assert!(refused(&r.read("ann", "/home/ann/Downloads/a.PDF", 100).unwrap_err()));
    assert!(refused(&r.config_get("ann", "mesh").unwrap_err()));
    assert!(m.core.fake.port_files_fake().log().is_empty());
}

#[test]
fn the_machines_mesh_config_is_read_by_any_signed_in_person_and_written_by_an_administrator_only() {
    let m = machine("port-config");
    port_world(&m);
    m.core.fake.port_files_fake().make_admin("ann");
    let ann = remote_port_files(&signed_in(&m, "ann"), 0);
    let gus = remote_port_files(&signed_in(&m, "gus"), 0);
    assert_eq!(gus.config_get("gus", "mesh").unwrap(), "", "never written: empty");
    ann.config_set("ann", "mesh", "{\"address\":\"http://consul:8500\"}").unwrap();
    assert_eq!(gus.config_get("gus", "mesh").unwrap(), "{\"address\":\"http://consul:8500\"}");
    let e = gus.config_set("gus", "mesh", "{}").unwrap_err();
    assert!(e.contains("only an administrator"), "{e}");
    assert!(ann.config_get("ann", "../passwd").is_err() && ann.config_set("ann", "passwd", "x").is_err(), "only the named config files");
    assert_eq!(ann.config_get("ann", "mesh").unwrap(), "{\"address\":\"http://consul:8500\"}", "a refused write changed nothing");
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("files.port.refused gus config write mesh")), "{a:?}");
}

#[test]
fn the_pages_ask_the_core_for_the_release_the_bridge_map_the_use_of_their_programs_and_the_hidden_microphone() {
    let m = machine("host-ports");
    let h = m.core.fake.host_fake();
    h.set_release("VERSION=0.1.0-alpha.11\nVARIANT=desktop\n");
    h.set_av_map("ffmpeg 7.1\n");
    h.set_family_usage(3, 2048, 900);
    h.set_t2_mic_hidden(true);
    let nobody = iyakki_ui_rpc::remote_host_facts(&rpc(&m), 0);
    assert_eq!((nobody.release_text(), nobody.family_usage(7), nobody.t2_mic_hidden()), (String::new(), (0, 0, 0), false), "nobody signed in: the quiet answers");
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    assert_eq!(gus.release_text(), "VERSION=0.1.0-alpha.11\nVARIANT=desktop\n");
    assert_eq!((gus.av_bridge_map(), gus.t2_mic_hidden()), ("ffmpeg 7.1\n".to_string(), true));
    // the use of the programs of a Linux window is for a person who may use Linux windows
    assert_eq!(gus.family_usage(7), (0, 0, 0), "a guest has no Linux windows");
    let e = gus_rpc.call::<Value>("CoreHost", 0, "family_usage", serde_json::json!([7])).unwrap_err();
    assert!(refused(&e) && e.contains("may not use Linux windows"), "{e}");
    let ann = iyakki_ui_rpc::remote_host_facts(&signed_in(&m, "ann"), 0);
    assert_eq!(ann.family_usage(7), (3, 2048, 900));
}

// ---------------------------------------------------------------------------------------------------------------- actions and events

#[test]
fn app_actions_ask_never_run_and_are_the_persons_own() {
    let m = machine("actions");
    m.core.actions.grant("calendar", "notify");
    m.core.actions.grant("calendar", "tools.request");
    let ann = remote_app_actions(&signed_in(&m, "ann"), 0);
    ann.notify("ann", "calendar", "meeting at ten").unwrap();
    assert_eq!(m.core.actions.notes(), [("ann".to_string(), "calendar".to_string(), "meeting at ten".to_string())]);
    let id = ann.request_tool("ann", "calendar", "files_list", "{}").unwrap();
    assert_eq!(ann.pending("ann").len(), 1);
    let gus = remote_app_actions(&signed_in(&m, "gus"), 0);
    assert!(gus.pending("ann").is_empty());
    assert!(refused(&gus.notify("ann", "calendar", "x").unwrap_err()));
    assert!(gus.take("ann", &id).is_none());
    assert_eq!(m.core.actions.notes().len(), 1);
    assert!(ann.take("ann", &id).is_some());
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("appactions.notify ann calendar 14 characters")) && a.iter().any(|l| l.starts_with("appactions.request_tool ann calendar files_list")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("meeting at ten")), "{a:?}");
}

/// F-SDK-3904 over a real socket: the card comes back as data, the address only after a yes, once, and only for the signed-in person; a bad scheme never
/// reaches a card; a connection cannot ask or answer for another account.
#[test]
fn open_address_asks_on_a_card_answers_once_and_is_the_signed_in_persons_own() {
    use iyakki_core_api::openaddr::OpenAddress;
    let m = machine("openaddr");
    let ann = iyakki_ui_rpc::remote_open_address(&signed_in(&m, "ann"), 0);
    let card = ann.ask("ann", "widgets", "https://example.org/guide").unwrap();
    assert!(card.words.contains("widgets") && card.words.contains("https://example.org/guide"), "{}", card.words);
    assert!(ann.ask("ann", "widgets", "javascript:alert(1)").is_err());
    assert!(ann.ask("ann", "widgets", "file:///etc/passwd").is_err());
    let gus = iyakki_ui_rpc::remote_open_address(&signed_in(&m, "gus"), 0);
    assert!(refused(&gus.ask("ann", "widgets", "https://example.org/").unwrap_err()), "another account is unreachable");
    assert!(refused(&gus.answer("ann", &card.id, true).unwrap_err()));
    assert_eq!(ann.answer("ann", &card.id, true).unwrap().as_deref(), Some("https://example.org/guide"));
    assert!(ann.answer("ann", &card.id, true).is_err(), "one use");
}

/// F-PQ-03 over a real socket: the status is names and counters, the switch is the signed-in administrator's own, a guest is refused by the core and a
/// connection cannot ask for another account.
#[test]
fn pq_status_is_read_by_anyone_signed_in_and_the_switch_is_the_administrators_own() {
    use iyakki_core_api::pqsec::PqSecurity;
    let m = machine("pq");
    let ann = iyakki_ui_rpc::remote_pq_security(&signed_in(&m, "ann"), 0);
    let st = ann.status("ann").unwrap();
    assert_eq!(st.iter().map(|e| e.endpoint.as_str()).collect::<Vec<_>>(), ["link", "relay"]);
    assert!(st.iter().all(|e| e.hybrid_offer), "on by default");
    let gus = iyakki_ui_rpc::remote_pq_security(&signed_in(&m, "gus"), 0);
    assert!(gus.status("gus").is_ok(), "a guest may read the status");
    assert!(gus.set("gus", "relay", false).unwrap_err().contains("administrator"), "the core refuses a guest");
    assert!(refused(&gus.status("ann").unwrap_err()), "another account is unreachable");
    assert!(refused(&gus.set("ann", "relay", false).unwrap_err()));
    ann.set("ann", "relay", false).unwrap();
    assert!(!ann.status("ann").unwrap().iter().find(|e| e.endpoint == "relay").unwrap().hybrid_offer);
    assert!(ann.set("ann", "nothing", true).unwrap_err().contains("no endpoint"));
}

#[test]
fn app_events_register_deliver_and_a_program_cannot_claim_a_right_or_report_for_everybody() {
    let m = machine("events");
    m.core.events.grant("calendar", "events.session");
    let ann_rpc = signed_in(&m, "ann");
    let ann = remote_app_events(&ann_rpc, 0);
    assert!(!ann.catalogue().is_empty());
    ann.register("ann", "calendar", "session.changed", "").unwrap();
    assert_eq!(ann.list("ann", "calendar").len(), 1);
    let sent = ann.emit("session.changed", Some("ann"), state()).unwrap();
    assert_eq!(sent, 1);
    assert_eq!(ann.poll("ann", "calendar", 10).iter().filter(|e| e.name == "session.changed").count(), 1);
    // everybody, or somebody else, is the core's to say
    assert!(refused(&ann.emit("session.changed", None, state()).unwrap_err()));
    assert!(refused(&ann.emit("session.changed", Some("gus"), state()).unwrap_err()));
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_app_events(&gus_rpc, 0);
    assert!(refused(&gus.register("ann", "calendar", "session.changed", "").unwrap_err()));
    assert!(gus.poll("ann", "calendar", 10).is_empty() && gus.list("ann", "calendar").is_empty());
    assert!(refused(&gus.set_permission("ann", "calendar", "settings.read", false, "administrator").unwrap_err()));
    // a person who is not an administrator may not change another person's permissions; an administrator may, and `by` is the core's reading
    assert!(gus.permissions_changed("ann", "calendar", &[], &["settings.read".into()], "administrator", false).is_err());
    assert!(ann.permissions_changed("gus", "calendar", &[], &["settings.read".into()], "person", false).is_ok());
    ann.unregister("ann", "calendar", "session.changed", "").unwrap();
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("appevents.register ann calendar session.changed")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("appevents.permissions_changed ann for gus calendar by administrator")), "the core wrote `administrator`, not the program: {a:?}");
}

// ---------------------------------------------------------------------------------------------------------------- terminal

#[test]
fn the_terminal_runs_a_line_for_the_signed_in_person_only() {
    let m = machine("terminal");
    let ann = remote_core_terminal(&signed_in(&m, "ann"), 0);
    let open = iyakki_core_api::Terminal::open(ann.as_ref(), "ann", "terminal").unwrap();
    let reply = iyakki_core_api::Terminal::run(ann.as_ref(), "ann", &open.id, "echo hi").unwrap();
    assert!(!format!("{reply:?}").is_empty());
    let gus = remote_core_terminal(&signed_in(&m, "gus"), 0);
    assert!(refused(&iyakki_core_api::Terminal::open(gus.as_ref(), "ann", "terminal").unwrap_err()));
    assert!(refused(&iyakki_core_api::Terminal::run(gus.as_ref(), "ann", &open.id, "gus-line-xyz").unwrap_err()));
    assert!(m.core.fake.terminal_fake().log().iter().all(|l| !l.contains("gus-line-xyz")), "gus's line never reached the terminal: {:?}", m.core.fake.terminal_fake().log());
}

// ---------------------------------------------------------------------------------------------------------------- the golden guard

/// The names of the `fn`s of the block that starts at the line containing `start`, up to its closing line (`}` at the block's indent).
// ---------------------------------------------------------------------------------------------------------------- host, cloud, braille (part 2)

#[test]
fn host_facts_are_the_cores_own_and_need_somebody_signed_in() {
    let m = machine("host");
    let h = m.core.fake.host_fake();
    h.set_cmdline("quiet iyakki.mode=desktop");
    h.set_product("Test machine");
    h.set_uptime(4242);
    h.set_memory(iyakki_core_api::sysinfo::Memory { total: 8 << 30, available: 3 << 30, swap_total: 0, swap_free: 0 });
    let nobody = iyakki_ui_rpc::remote_host_facts(&rpc(&m), 0);
    assert_eq!((nobody.cmdline(), nobody.product_name(), nobody.uptime_secs()), (String::new(), String::new(), 0), "nobody signed in: the quiet answers");
    let e = rpc(&m).call::<Value>("CoreHost", 0, "cmdline", serde_json::json!([])).unwrap_err();
    assert!(refused(&e) && e.contains("nobody is signed in"), "{e}");
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    assert_eq!(gus.cmdline(), "quiet iyakki.mode=desktop");
    assert_eq!((gus.product_name(), gus.uptime_secs(), gus.mem_total_kb()), ("Test machine".to_string(), 4242, 8 << 20));
    assert_eq!(gus.memory().used(), 5 << 30);
    // the roots a page names are never read: the core answers from its own, so a made-up tree does not reach the wire at all
    let r = iyakki_core_api::sysinfo::SysRoots { proc: "/nonexistent-proc".into(), sys: "/nonexistent-sys".into(), passwd: "/nonexistent-passwd".into() };
    assert_eq!(gus.cpu_count(&r), 1);
}

#[test]
fn the_list_of_programs_and_the_signal_are_for_a_person_who_may_use_the_system_app() {
    let m = machine("host-sys");
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    let r = iyakki_core_api::sysinfo::SysRoots::real();
    assert!(gus.processes(&r).is_empty());
    let e = gus.signal(99, true).unwrap_err();
    assert!(refused(&e) && e.contains("may not use the System app"), "{e}");
    let e = gus_rpc.call::<Value>("CoreHost", 0, "signal", serde_json::json!([99, true])).unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(!lines(&m).iter().any(|l| l.starts_with("host.signal")), "a refused signal never reached the core: {:?}", lines(&m));
    let ann = iyakki_ui_rpc::remote_host_facts(&signed_in(&m, "ann"), 0);
    // the fake core cannot signal: the core's own sentence comes back, and the attempt is a line of the audit log with the person
    let e = ann.signal(99, false).unwrap_err();
    assert!(e.contains("cannot signal"), "{e}");
    assert!(lines(&m).iter().any(|l| l.starts_with("host.signal ann asked to stop process 99 via the UI program: refused")), "{:?}", lines(&m));
}

#[test]
fn cloud_mode_is_the_cores_decision_and_crosses_whole() {
    let m = machine("cloud");
    let mode = iyakki_cloudmode::cloud_mode(iyakki_cloudmode::Setting::On, &iyakki_cloudmode::Facts::bare());
    assert!(mode.on && !mode.hidden_apps.is_empty() && !mode.hidden_settings_pages.is_empty(), "the test mode hides things");
    m.core.fake.cloud_for_test().set_for_test(mode.clone());
    use iyakki_core_api::CloudModes;
    // the mode shapes the sign-in screen too: answered with nobody signed in, read only
    let remote = iyakki_ui_rpc::remote_cloud(&rpc(&m), 0);
    assert_eq!(remote.detect(), mode);
    assert_eq!(iyakki_ui_rpc::remote_cloud(&signed_in(&m, "gus"), 0).detect(), mode);
}

#[test]
fn a_braille_display_is_opened_by_the_core_for_the_signed_in_person_and_keys_and_cells_cross() {
    use iyakki_core_api::{BrailleKey, BrailleLink};
    let m = machine("braille");
    let b = m.core.fake.braille_fake();
    b.connect(12);
    let nobody = iyakki_ui_rpc::remote_braille(&rpc(&m), 0);
    assert!(nobody.open().is_none(), "nobody signed in: no display");
    assert!(lines(&m).is_empty());
    let ann_rpc = signed_in(&m, "ann");
    let ann = iyakki_ui_rpc::remote_braille(&ann_rpc, 0);
    assert!(!ann.status().is_empty());
    let mut cells = ann.open().expect("a display is connected");
    assert_eq!(cells.width(), 12);
    cells.put("\u{2801}\u{2803}").unwrap();
    assert_eq!(b.shown(), ["\u{2801}\u{2803}"]);
    b.press(BrailleKey::PanRight);
    b.press(BrailleKey::Route(3));
    assert_eq!(cells.keys(), [BrailleKey::PanRight, BrailleKey::Route(3)]);
    assert!(cells.keys().is_empty(), "keys are taken once");
    assert!(lines(&m).iter().any(|l| l.starts_with("braille.open ann via the UI program: a display opened")), "{:?}", lines(&m));
    b.disconnect();
    assert!(ann.open().is_none());
    assert!(lines(&m).iter().any(|l| l.starts_with("braille.open ann via the UI program: no display")), "{:?}", lines(&m));
}

// ---------------------------------------------------------------------------------------------------------------- media and browser (part 2)

#[test]
fn media_is_the_signed_in_persons_own_asks_in_the_core_and_never_logs_a_name_or_an_address() {
    use iyakki_core_api::media::{MediaEvent, MediaSource, MediaSpec, MediaState};
    use iyakki_core_api::Media;
    let m = machine("media");
    m.core.fake.media_fake().add_file("ann", "tune.mp3", 60_000, false);
    m.core.fake.media_fake().add_stream("https://radio.example/live", None);
    let ann_rpc = signed_in(&m, "ann");
    let ann = iyakki_ui_rpc::remote_media(&ann_rpc, 0);
    assert_eq!(ann.list_home("ann").len(), 1);
    let s = ann.open("ann", "sample", &MediaSpec::new(MediaSource::Home { name: "tune.mp3".into() })).unwrap();
    assert!(!s.needs_approval, "the person's own file plays without a question");
    assert!(ann.poll("ann", &s.id).iter().any(|e| matches!(e, MediaEvent::State { state: MediaState::Playing })));
    ann.pause("ann", &s.id).unwrap();
    ann.seek("ann", &s.id, 5_000).unwrap();
    assert_eq!(m.core.fake.media_fake().position_of(&s.id), Some(5_000));
    // a stream waits for the person's answer, which the core takes
    let st = ann.open("ann", "sample", &MediaSpec::new(MediaSource::Stream { url: "https://radio.example/live".into() })).unwrap();
    assert!(st.needs_approval);
    ann.decide("ann", &st.id, true).unwrap();
    // a rule of the contract is checked before the wire: a bad speed and a path that walks out
    assert!(ann.set_rate("ann", &s.id, 9000).is_err());
    assert!(ann.open("ann", "sample", &MediaSpec::new(MediaSource::Home { name: "../x.mp3".into() })).is_err());
    // another account, also on the raw wire
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_media(&gus_rpc, 0);
    assert!(refused(&gus.open("ann", "sample", &MediaSpec::new(MediaSource::Home { name: "tune.mp3".into() })).unwrap_err()));
    assert!(refused(&gus.play("ann", &s.id).unwrap_err()));
    assert!(gus.list_home("ann").is_empty() && !gus.enabled("ann"), "gus reads nothing of ann's");
    let e = gus_rpc.call::<Value>("CoreMedia", 0, "poll", serde_json::json!(["ann", s.id])).unwrap_err();
    assert!(refused(&e), "{e}");
    // gus's own call with ann's session id: the core's own rule (a session belongs to one person)
    assert!(gus.play("gus", &s.id).is_err());
    // nobody signed in
    assert!(refused(&iyakki_ui_rpc::remote_media(&rpc(&m), 0).open("ann", "sample", &MediaSpec::new(MediaSource::Home { name: "tune.mp3".into() })).unwrap_err()));
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("media.open ann sample home via the UI program: done")) && a.iter().any(|l| l.starts_with("media.open ann sample stream")) && a.iter().any(|l| l.starts_with("media.decide ann")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("tune.mp3") || l.contains("radio.example")), "a name or an address is never in the log: {a:?}");
}

#[test]
fn an_embedded_browser_is_the_persons_own_the_core_judges_the_address_and_the_log_names_the_kind_only() {
    use iyakki_core_api::browsersession::{Navigate, OpenSpec, Refusal};
    use iyakki_core_api::{BrowserError, BrowserSessions};
    use iyakki_core_fake::FakePage;
    let m = machine("browser");
    let fb = m.core.fake.browser_fake();
    fb.add_page("https://a.example/", FakePage::new("A page", &["hello"]));
    fb.add_bad_host("bad.example", "phishing");
    let ann_rpc = signed_in(&m, "ann");
    let ann = iyakki_ui_rpc::remote_browser(&ann_rpc, 0);
    let id = ann.open("ann", "sample", &OpenSpec::new(320.0, 200.0)).unwrap();
    ann.navigate("ann", "sample", id, &Navigate::Url("https://a.example/".into())).unwrap();
    assert_eq!(ann.state("ann", "sample", id).unwrap().title, "A page");
    assert!(ann.frame("ann", "sample", id, 0).unwrap().is_some_and(|f| f.list.contains("hello")));
    // the core's refusal keeps its type over the wire, the words are the core's
    match ann.navigate("ann", "sample", id, &Navigate::Url("https://bad.example/x".into())) {
        Err(BrowserError::Refused(Refusal::KnownBad { host, reason })) => assert_eq!((host.as_str(), reason.as_str()), ("bad.example", "phishing")),
        other => panic!("{other:?}"),
    }
    assert!(matches!(ann.navigate("ann", "sample", id, &Navigate::Url("file:///etc/passwd".into())), Err(BrowserError::Refused(Refusal::BadAddress(_)))));
    assert_eq!(ann.open_views("ann"), 1);
    // another account, also on the raw wire; nobody signed in
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_browser(&gus_rpc, 0);
    match gus.open("ann", "sample", &OpenSpec::new(320.0, 200.0)) {
        Err(BrowserError::Unavailable(w)) => assert!(refused(&w), "{w}"),
        other => panic!("{other:?}"),
    }
    assert!(gus.state("ann", "sample", id).is_err());
    let e = gus_rpc.call::<Value>("CoreBrowser", 0, "navigate", serde_json::json!(["ann", "sample", id, {"Url": "https://a.example/"}])).unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(gus.state("gus", "sample", id).is_err(), "gus has no such view of his own");
    assert!(iyakki_ui_rpc::remote_browser(&rpc(&m), 0).open("ann", "sample", &OpenSpec::new(1.0, 1.0)).is_err());
    ann.close("ann", "sample", id);
    assert_eq!(ann.open_views("ann"), 0);
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("browser.open ann sample via the UI program: done")) && a.iter().any(|l| l.starts_with("browser.navigate ann sample address via the UI program: done")) && a.iter().any(|l| l.starts_with("browser.navigate ann sample address via the UI program: refused")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("a.example") || l.contains("bad.example") || l.contains("passwd")), "an address is never in the log: {a:?}");
}

#[test]
fn the_ui_socket_status_and_switch_are_read_for_the_signed_in_person_and_the_page_sees_the_truth() {
    use iyakki_core_api::UiSocket;
    let m = machine("uisock-read");
    // the program is connected over the socket, so on the core's side it is on; the fake says what the core says
    m.core.fake.ui_socket().set_enabled(true).unwrap();
    // nobody signed in: the quiet answers, and a raw call is refused in words
    let nobody = iyakki_ui_rpc::remote_ui_socket(&rpc(&m), 0);
    assert!(!nobody.enabled(), "nobody signed in: the quiet answer");
    let e = rpc(&m).call::<Value>("CoreUiSocket", 0, "enabled", serde_json::json!([])).unwrap_err();
    assert!(refused(&e) && e.contains("nobody is signed in"), "{e}");
    // a guest reads whether it is on; the status (scopes, account) is for administrators
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_ui_socket(&gus_rpc, 0);
    assert!(gus.enabled());
    let e = gus_rpc.call::<Value>("CoreUiSocket", 0, "status", serde_json::json!([])).unwrap_err();
    assert!(refused(&e) && e.contains("administrator"), "{e}");
    assert!(!gus.status().contains("The UI socket is on"), "a refused status shows nothing of the core: {}", gus.status());
    // an administrator reads the core's own sentence
    let ann = iyakki_ui_rpc::remote_ui_socket(&signed_in(&m, "ann"), 0);
    assert!(ann.enabled());
    assert_eq!(ann.status(), m.core.fake.ui_socket().status());
    // the page cannot switch it here, and says so before anybody taps
    assert!(!ann.switchable_here());
    assert!(m.core.fake.ui_socket().switchable_here(), "the core's own seat can");
    // a read is not logged
    assert!(!lines(&m).iter().any(|l| l.starts_with("uisocket")), "{:?}", lines(&m));
}

#[test]
fn switching_the_ui_socket_from_the_program_is_refused_in_words_audited_and_changes_nothing_also_on_the_raw_wire() {
    use iyakki_core_api::UiSocket;
    let m = machine("uisock-set");
    m.core.fake.ui_socket().set_enabled(true).unwrap();
    for who in ["ann", "gus"] {
        let rpc = signed_in(&m, who);
        let r = iyakki_ui_rpc::remote_ui_socket(&rpc, 0);
        let e = r.set_enabled(false).unwrap_err();
        assert!(e.contains("switch it on the machine itself, or with a chat tool"), "{e}");
        assert!(m.core.fake.ui_socket().enabled(), "{who}: a refusal changes nothing");
        // a hostile program sends the call straight on the wire: the same words
        let e = rpc.call::<Value>("CoreUiSocket", 0, "set_enabled", serde_json::json!([false])).unwrap_err();
        assert!(e.contains("switch it on the machine itself, or with a chat tool"), "{e}");
        let e = rpc.call::<Value>("CoreUiSocket", 0, "set_enabled", serde_json::json!([true, who, "ui"])).unwrap_err();
        assert!(!e.is_empty() && m.core.fake.ui_socket().enabled());
        assert!(lines(&m).iter().any(|l| l.starts_with(&format!("uisocket.switch {who} asked to switch it off via the UI program: refused"))), "{:?}", lines(&m));
    }
    // nobody signed in: refused as well
    let e = rpc(&m).call::<Value>("CoreUiSocket", 0, "set_enabled", serde_json::json!([false])).unwrap_err();
    assert!(refused(&e) && e.contains("nobody is signed in"), "{e}");
    assert!(m.core.fake.ui_socket().enabled());
    // switching it ON is refused the same way: one rule, no half-way (the person uses the machine's seat or the chat tool)
    let e = iyakki_ui_rpc::remote_ui_socket(&signed_in(&m, "ann"), 0).set_enabled(true).unwrap_err();
    assert!(e.contains("switch it on the machine itself"), "{e}");
    assert!(lines(&m).iter().all(|l| !l.ends_with("done")), "no line says a switch was done: {:?}", lines(&m));
}

#[test]
fn the_ui_socket_is_no_longer_quiet() {
    assert!(iyakki_ui_rpc::SERVED_FACETS.contains(&"ui_socket"));
    assert!(!iyakki_ui_rpc::QUIET_FACETS.iter().any(|q| q.0 == "ui_socket"), "the owner decided 2026-11-29: option 1");
}

fn fns_of(text: &str, start: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for l in text.lines() {
        if !inside {
            inside = l.contains(start);
            continue;
        }
        if l == "}" {
            break;
        }
        let t = l.trim_start();
        let indent = l.len() - t.len();
        if indent == 4 && (t.starts_with("fn ") || t.starts_with("#[cfg") && false) {
            out.push(t[3..].split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap().to_string());
        }
    }
    out.sort();
    out
}

#[test]
fn every_method_of_the_core_trait_is_served_or_named_quiet_with_its_reason() {
    let trait_text = include_str!("../../iyakki-core-api/src/uicore.rs");
    let socket_text = include_str!("../../iyakki-ui-client/src/socketcore.rs");
    let in_trait = fns_of(trait_text, "pub trait Core: Send + Sync {");
    assert!(in_trait.len() >= 27, "the trait was read wrongly: {in_trait:?}");
    let mut known: Vec<String> = iyakki_ui_rpc::SERVED_FACETS.iter().map(|s| s.to_string()).chain(iyakki_ui_rpc::QUIET_FACETS.iter().map(|q| q.0.to_string())).collect();
    known.sort();
    assert_eq!(in_trait, known, "a method of `Core` is neither served nor named quiet (or a name is stale): serve it or add it to QUIET with a reason");
    let mut overridden = fns_of(socket_text, "impl Core for SocketCore {");
    overridden.sort();
    let mut served: Vec<String> = iyakki_ui_rpc::SERVED_FACETS.iter().map(|s| s.to_string()).collect();
    served.sort();
    assert_eq!(overridden, served, "the handle of the program overrides exactly the served facets, no more, no less");
}

fn state() -> Payload {
    payload(&[("state", Val::Text("locked".into()))])
}

// ---------------------------------------------------------------------------------------------------------------- the host files (F-SDK-1460)

use iyakki_core_api::{HfCopy, HfOnExists, HostFilesCore};
use iyakki_ui_rpc::{remote_host_files, serve_core_host_files};

fn host_world(m: &Machine) {
    let f = m.core.fake.host_files_fake();
    f.set_up("/host", &["ann", "gus"]);
    f.put("/host/Documents/a.csv", b"id\n1\n");
    f.put("/host/Music/Album/t1.mp3", b"mp3");
    f.put("/host/.ssh/id_rsa", b"secret");
    f.put("/etc/passwd", b"root");
    f.put("/home/ann/Uploads/a.csv", b"id\n1\n");
}

#[test]
fn a_host_files_import_can_go_into_a_folder_of_the_persons_own_files_and_the_wire_carries_the_folder() {
    let m = machine("host-files-into");
    host_world(&m);
    let ann = remote_host_files(&signed_in(&m, "ann"), 0);
    ann.consent("ann").unwrap();
    assert_eq!(ann.plan_into("ann", &["/host/Documents".into()], "Music/Album").files, 1);
    for bad in ["../x", "/etc", ".hidden/x", "a//b"] {
        assert!(!ann.plan_into("ann", &["/host/Documents".into()], bad).refused.is_empty(), "{bad}");
        assert!(ann.copy_start_into("ann", &["/host/Documents".into()], bad, HfOnExists::Fail, None).is_err(), "{bad}");
    }
    ann.copy_start_into("ann", &["/host/Documents".into()], "Music/Album", HfOnExists::Fail, None).unwrap();
    assert_eq!(ann.copy_poll("ann"), HfCopy::Done(Ok((1, None))));
    assert_eq!(m.core.fake.host_files_fake().imported_into("ann"), vec![("Music/Album".to_string(), "a.csv".to_string())]);
    assert!(m.core.fake.host_files_fake().imported("ann").iter().all(|n| n != "a.csv") || m.core.fake.host_files_fake().imported("ann").is_empty(), "nothing went to Uploads");
    // an empty folder is the older call: Uploads
    ann.copy_start_into("ann", &["/host/Documents".into()], "", HfOnExists::Fail, None).unwrap();
    assert_eq!(ann.copy_poll("ann"), HfCopy::Done(Ok((1, None))));
    assert_eq!(m.core.fake.host_files_fake().imported("ann"), vec!["a.csv".to_string()]);
    // another account is refused on the wire
    assert!(ann.copy_start_into("gus", &["/host/Documents".into()], "Music", HfOnExists::Fail, None).is_err());
}

#[test]
fn host_files_are_listed_shared_imported_and_saved_by_the_core_inside_the_host_home_and_audited() {
    let m = machine("host-files");
    host_world(&m);
    let ann = remote_host_files(&signed_in(&m, "ann"), 0);
    assert!(ann.availability("ann").is_ok() && ann.home("ann").as_deref() == Some("/host"));
    assert!(!ann.consented("ann"));
    ann.consent("ann").unwrap();
    assert!(ann.consented("ann"));
    let l = ann.listing("ann", "/host").unwrap();
    assert_eq!(l.dirs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Documents", "Music"], "no hidden folder");
    // a folder outside the host home gives the home, never the folder
    assert_eq!(ann.listing("ann", "/etc").unwrap().dir, "/host");
    let mount = ann.link("ann", "/host/Music/Album").unwrap();
    assert_eq!((mount.name.as_str(), mount.write), ("Album", false));
    assert!(ann.link("ann", "/etc").is_err() && ann.link("ann", "/host/.ssh").is_err());
    ann.set_write("ann", "Album", true).unwrap();
    assert!(ann.mounts("ann")[0].write);
    // an import: sources only inside the home, the destination is the core's
    let p = ann.plan("ann", &["/host/Documents".into()]);
    assert_eq!((p.files, p.conflicts.len()), (1, 0));
    assert!(ann.plan("ann", &["/etc/passwd".into()]).refused[0].contains("outside"), "a source outside the host home is refused in words");
    assert!(ann.copy_start("ann", &["/etc/passwd".into()], HfOnExists::Fail, None).unwrap_err().contains("outside"));
    ann.copy_start("ann", &["/host/Documents".into()], HfOnExists::Fail, Some("Album".into())).unwrap();
    assert_eq!(ann.copy_poll("ann"), HfCopy::Done(Ok((1, Some("Album".into())))));
    assert_eq!(ann.copy_poll("ann"), HfCopy::Idle);
    // a save never replaces
    let out = ann.export("ann", "/host/Documents", "copy.csv", "/host/Documents/a.csv").unwrap();
    assert_eq!(out, "/host/Documents/copy.csv");
    assert!(ann.export("ann", "/host/Documents", "copy.csv", "/host/Documents/a.csv").unwrap_err().contains("nothing was replaced"));
    assert!(ann.export("ann", "/host/Documents", "../x", "/host/Documents/a.csv").unwrap_err().contains("plain file name"));
    assert!(ann.export("ann", "/etc", "x", "/host/Documents/a.csv").is_err(), "no saving outside the host home");
    let staged = ann.stage_bytes("ann", "../../evil.txt", b"hi").unwrap();
    assert!(staged.ends_with("/ann/evil.txt"), "{staged}");
    assert_eq!(m.core.fake.host_files_fake().staged("ann", "evil.txt").unwrap(), b"hi");
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("host.refused ann share .ssh via the UI program")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("host.refused ann copy passwd")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("secret") || l.contains("id,1")), "what is in a file is never in the log: {a:?}");
    let core_log = m.core.fake.host_files_fake().log();
    assert!(core_log.iter().any(|l| l == "ann host.mount.add host:Album read-only") && core_log.iter().any(|l| l == "ann host.export copy.csv"), "{core_log:?}");
}

#[test]
fn host_files_of_another_account_are_refused_also_on_the_raw_wire() {
    let m = machine("host-files-x");
    host_world(&m);
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_host_files(&gus_rpc, 0);
    assert!(gus.listing("gus", "/host").is_ok());
    for e in [
        gus.listing("ann", "/host").map(|_| ()).unwrap_err(),
        gus.consent("ann").unwrap_err(),
        gus.link("ann", "/host/Documents").map(|_| ()).unwrap_err(),
        gus.set_write("ann", "Album", true).unwrap_err(),
        gus.unlink("ann", "Album").unwrap_err(),
        gus.copy_start("ann", &["/host/Documents".into()], HfOnExists::Fail, None).unwrap_err(),
        gus.export("ann", "/host/Documents", "x.csv", "/host/Documents/a.csv").unwrap_err(),
        gus.stage_bytes("ann", "x", b"x").unwrap_err(),
        gus.availability("ann").unwrap_err(),
        gus.stats_start("ann", "/host").unwrap_err(),
    ] {
        assert!(refused(&e), "{e}");
    }
    // what answers quietly for another account answers nothing, not ann's data
    assert!(gus.mounts("ann").is_empty() && gus.home("ann").is_none() && !gus.consented("ann"));
    assert!(gus.plan("ann", &["/host/Documents".into()]).refused[0].contains("not served over the UI socket"));
    assert_eq!(gus.copy_poll("ann"), HfCopy::Idle);
    let e = gus_rpc.call::<Value>("CoreHostFiles", 0, "export", serde_json::json!(["ann", "/host/Documents", "x.csv", "/host/Documents/a.csv"])).unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(m.core.fake.host_files_fake().saved("/host/Documents/x.csv").is_none() && m.core.fake.host_files_fake().imported("ann").is_empty());
    // a share is read-only until writing is turned on, and it is the person's own
    let ann = remote_host_files(&signed_in(&m, "ann"), 0);
    ann.link("ann", "/host/Documents").unwrap();
    assert!(ann.export("ann", "/host/Documents", "y.csv", "/host/Documents/a.csv").unwrap_err().contains("read-only"));
    assert!(gus.mounts("gus").is_empty(), "gus sees no share of ann");
}

#[test]
fn nobody_signed_in_reaches_no_host_file() {
    let m = machine("host-files-none");
    host_world(&m);
    let r = remote_host_files(&rpc(&m), 0);
    assert!(refused(&r.listing("ann", "/host").map(|_| ()).unwrap_err()));
    assert!(refused(&r.consent("ann").unwrap_err()));
    assert!(refused(&r.export("ann", "/host/Documents", "x", "/host/Documents/a.csv").unwrap_err()));
    assert!(m.core.fake.host_files_fake().log().is_empty());
}

#[test]
fn the_store_asks_the_core_whether_the_camera_and_a_firmware_pack_are_there_and_is_handed_no_folder() {
    let m = machine("store-facts");
    let h = m.core.fake.host_fake();
    let ann_rpc = signed_in(&m, "ann");
    let host = iyakki_ui_rpc::remote_host_facts(&ann_rpc, 0);
    use iyakki_core_api::HostFacts;
    assert!(!host.camera_firmware_hardware() && !host.firmware_pack_present("camera-facetime"));
    h.set_camera_firmware_hardware(true);
    h.set_firmware_pack_present("camera-facetime");
    assert!(host.camera_firmware_hardware() && host.firmware_pack_present("camera-facetime"));
    assert!(!host.firmware_pack_present("../etc"), "an unknown pack is not there");
    // the answers are the core's: a program on the wire cannot name a folder to look in
    let e = ann_rpc.call::<Value>("CoreHost", 0, "firmware_pack_present", serde_json::json!(["camera-facetime", "/tmp/made-up-sys"]));
    assert!(e.is_err(), "an extra argument is refused: {e:?}");
}

// ---------------------------------------------------------------------------------------------------------------- the machine's own devices (F-SDK-1820)

fn devices_world(m: &Machine) {
    let h = m.core.fake.host_fake();
    h.set_panel_light("intel_backlight", 400, 800);
    h.set_keyboard_light("smc::kbd_backlight", 0, 255);
    h.set_apple_keyboard(iyakki_core_api::AppleKeyboard { driver: true, fnmode: Some(1), ..Default::default() });
    h.set_touch_screens(&["Acme touch 1"]);
    h.set_microphones(vec![iyakki_core_api::MicInfo { id: "plughw:1,0".into(), label: "USB mic".into(), usb: true }]);
    h.set_cameras(vec![iyakki_core_api::CamInfo { id: "FaceTime HD".into(), label: "FaceTime HD".into() }]);
    h.set_t2_microphone_state(iyakki_core_api::T2MicState::Off);
}

#[test]
fn the_keyboard_the_backlights_the_microphones_and_the_cameras_are_asked_of_the_core_and_changed_by_an_administrator_only() {
    use iyakki_core_api::{LightKind, LightOp, T2MicState};
    let m = machine("devices");
    devices_world(&m);
    let ann_rpc = signed_in(&m, "ann");
    let ann = iyakki_ui_rpc::remote_host_facts(&ann_rpc, 0);
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    // anybody signed in reads
    for who in [&ann, &gus] {
        assert_eq!(who.backlights(LightKind::Panel)[0].name, "intel_backlight");
        assert_eq!(who.backlights(LightKind::All).len(), 2);
        assert!(who.apple_keyboard().driver);
        assert_eq!(who.touch_screens(), ["Acme touch 1"]);
        assert_eq!(who.microphones()[0].id, "plughw:1,0");
        assert_eq!(who.cameras()[0].label, "FaceTime HD");
        assert_eq!(who.t2_microphone(), T2MicState::Off);
    }
    // the administrator changes; the core does the writing and says it in the audit log by names
    let up = ann.backlight_step(LightKind::Panel, LightOp::Up).unwrap();
    assert_eq!((up.value, up.at_end), (480, false));
    assert_eq!(ann.backlights(LightKind::Panel)[0].value, 480);
    assert!(ann.backlight_step(LightKind::Panel, LightOp::Toggle).is_err(), "the screen has no toggle");
    assert_eq!(ann.backlight_step(LightKind::Keyboard, LightOp::Toggle).unwrap().value, 127);
    assert!(ann.backlight_test(LightKind::Panel).is_ok());
    assert_eq!(ann.apple_keyboard_apply("{\"fn_mode\":\"fkeys\"}").unwrap(), ["hid_apple fnmode = 2"]);
    assert!(ann.apple_keyboard_apply("nonsense").is_err(), "not keyboard settings");
    assert!(ann.touch_probe(2).unwrap().contains("step 2"));
    ann.set_t2_microphone(true).unwrap();
    assert_eq!(gus.t2_microphone(), T2MicState::On);
    let a = lines(&m);
    for want in ["host.backlight ann stepped the Panel light Up", "host.backlight ann tested the Panel light", "host.keyboard ann applied the saved keyboard choices", "host.touch ann probed the touch screen at step 2", "host.t2mic ann switched the T2 microphone on"] {
        assert!(a.iter().any(|l| l.starts_with(want)), "{want}: {a:?}");
    }
    assert!(!a.iter().any(|l| l.contains("fkeys")), "a setting's value is never in the audit log: {a:?}");
}

#[test]
fn a_guest_and_nobody_change_no_device_also_on_the_raw_wire_and_a_program_names_no_path() {
    use iyakki_core_api::{LightKind, T2MicState};
    let m = machine("devices-x");
    devices_world(&m);
    let h = m.core.fake.host_fake();
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    let nobody_rpc = rpc(&m);
    let nobody = iyakki_ui_rpc::remote_host_facts(&nobody_rpc, 0);
    for who in [&gus, &nobody] {
        for e in [
            who.backlight_test(LightKind::Keyboard).map(|_| ()).unwrap_err(),
            who.apple_keyboard_apply("{}").map(|_| ()).unwrap_err(),
            who.touch_probe(1).map(|_| ()).unwrap_err(),
            who.set_t2_microphone(true).unwrap_err(),
        ] {
            assert!(refused(&e), "{e}");
        }
    }
    let e = gus_rpc.call::<Value>("CoreHost", 0, "backlight_test", serde_json::json!(["Panel"])).unwrap_err();
    assert!(refused(&e) && e.contains("only an administrator"), "{e}");
    // nobody signed in reads nothing: the quiet answers
    assert!(nobody.backlights(LightKind::All).is_empty() && nobody.microphones().is_empty() && nobody.cameras().is_empty() && !nobody.apple_keyboard().driver);
    assert_eq!(nobody.t2_microphone(), T2MicState::Absent);
    // nothing changed, and a path on the wire is refused as an extra argument
    assert!(h.device_log().is_empty(), "{:?}", h.device_log());
    assert_eq!(h.backlights(LightKind::Panel)[0].value, 400);
    let ann_rpc = signed_in(&m, "ann");
    for call in [("microphones", serde_json::json!(["/proc"])), ("backlights", serde_json::json!(["Panel", "/sys"])), ("cameras", serde_json::json!(["/sys"]))] {
        assert!(ann_rpc.call::<Value>("CoreHost", 0, call.0, call.1).is_err(), "{}: a path is not an argument", call.0);
    }
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("host.refused gus asked to test a backlight")), "{a:?}");
}

#[test]
fn the_radio_keys_the_touch_bar_sliders_and_the_panel_hold_are_the_cores_with_the_administrator_rule_and_the_hold_for_the_screen_itself() {
    use iyakki_core_api::{LightKind, PanelOp, RadioKind};
    let m = machine("fnkeys");
    devices_world(&m);
    let h = m.core.fake.host_fake();
    h.set_radios(&[("rfkill0", "wlan", false, false), ("rfkill1", "bluetooth", false, false)]);
    let ann_rpc = signed_in(&m, "ann");
    let ann = iyakki_ui_rpc::remote_host_facts(&ann_rpc, 0);
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    let nobody_rpc = rpc(&m);
    let nobody = iyakki_ui_rpc::remote_host_facts(&nobody_rpc, 0);
    // the switches are read by anybody signed in; the toggle and the slider are an administrator's
    assert_eq!(ann.radio_switches().len(), 2);
    assert_eq!(gus.radio_switches().len(), 2);
    assert!(nobody.radio_switches().is_empty(), "nobody signed in reads nothing");
    assert_eq!(ann.radio_toggle(RadioKind::Wifi).unwrap(), "WiFi off");
    assert!(ann.radio_switches().iter().any(|r| r.id == "rfkill0" && r.soft));
    assert_eq!(ann.radio_toggle(RadioKind::All).unwrap(), "Airplane mode on", "bluetooth was still on");
    assert_eq!(ann.backlight_set(LightKind::Panel, 50).unwrap().value, 400);
    assert!(ann.backlight_set(LightKind::Panel, 0).unwrap().value >= 1, "never fully dark");
    // D-DEVICEKEYS-01: on the screen at the machine the keys work for a guest too, and the brightness also at the sign-in screen; the radio keys not there
    assert!(gus.radio_toggle(RadioKind::Wifi).is_ok());
    assert!(gus.backlight_set(LightKind::Panel, 10).is_ok());
    assert!(nobody.backlight_set(LightKind::Keyboard, 10).is_ok(), "the sign-in screen has brightness keys");
    assert!(nobody.backlight_step(LightKind::Panel, iyakki_core_api::LightOp::Up).is_ok());
    let e = nobody.radio_toggle(RadioKind::Wifi).unwrap_err();
    assert!(refused(&e), "{e}");
    // the panel hold is the screen program's own (also at the sign-in screen, nobody signed in): a percent of what it was, off, back
    h.set_panel_light("intel_backlight", 800, 800);
    for who in [&nobody, &gus, &ann] {
        let s = who.panel_hold(PanelOp::Dim(25)).unwrap();
        assert!(s.has_backlight && s.held && s.acted, "{s:?}");
        assert_eq!(h.panel_value(), Some(200));
        assert!(who.panel_hold(PanelOp::Off).unwrap().acted);
        assert_eq!(h.panel_value(), Some(0));
        let back = who.panel_hold(PanelOp::Restore).unwrap();
        assert!(back.acted && !back.held, "{back:?}");
        assert_eq!(h.panel_value(), Some(800), "exactly what it was");
    }
    // the program cannot name a value of its own for the hold: the wire has only the four words
    let e = nobody_rpc.call::<Value>("CoreHost", 0, "panel_hold", serde_json::json!([{"Set": 3}])).unwrap_err();
    assert!(e.contains("arguments") || e.contains("wrong"), "{e}");
    let a = lines(&m);
    for want in ["host.radio ann pressed the Wifi radio key", "host.backlight ann set the Panel light", "host.panel nobody signed in Dim(25)", "host.panel gus Off", "host.radio gus pressed the Wifi radio key", "host.backlight nobody signed in set the Keyboard light", "host.refused nobody signed in asked to switch a radio"] {
        assert!(a.iter().any(|l| l.starts_with(want)), "{want}: {a:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------- the start-up state (the sign-in strip in the split)

fn core_registry() -> iyakki_shared::startup::Registry {
    let r = iyakki_shared::startup::Registry::new(|| 40);
    r.ready("network");
    r.starting("clock", "waiting for a time server");
    r.ready("firewall");
    r
}

#[test]
fn the_program_mirrors_the_core_s_start_up_state_over_the_socket_before_anybody_is_signed_in() {
    use iyakki_shared::startup::{mirror_once, Registry, StartupState};
    let m = machine("startup");
    let core = core_registry();
    m.core.fake.startup_fake().set(core.export_rows());
    // nobody is signed in: the sign-in screen needs these rows
    let remote = iyakki_ui_rpc::remote_startup(&rpc(&m), 0);
    // the program's own registry knows nothing yet: "0 ready", the bug as the Raspberry Pi 5 showed it
    let ui = Registry::new(|| 40);
    assert_eq!(ui.summary().ready, 0);
    assert!(mirror_once(remote.as_ref(), &ui));
    let (a, b) = (core.summary(), ui.summary());
    assert_eq!((a.ready, a.tracked), (b.ready, b.tracked));
    assert_eq!(a.strip(true), b.strip(true));
    assert!(b.strip(true).contains("Clock: waiting for a time server"), "{}", b.strip(true));
    // a change in the core reaches the program on the next look
    core.ready("clock");
    m.core.fake.startup_fake().set(core.export_rows());
    mirror_once(remote.as_ref(), &ui);
    assert_eq!(ui.state("clock"), Some(StartupState::Ready));
    assert_eq!(core.summary().strip(true), ui.summary().strip(true));
    // a failure arrives once with its reason and the program queues no second audit line for it
    core.failed("sound", "no sound card");
    m.core.fake.startup_fake().set(core.export_rows());
    mirror_once(remote.as_ref(), &ui);
    assert_eq!(ui.state("sound"), Some(StartupState::Failed("no sound card".into())));
    assert!(ui.take_failures().is_empty());
}

#[test]
fn a_core_that_has_gone_leaves_the_program_s_last_start_up_state() {
    use iyakki_shared::startup::{mirror_once, Registry, StartupState};
    let m = machine("startup-dead");
    let core = core_registry();
    m.core.fake.startup_fake().set(core.export_rows());
    let remote = iyakki_ui_rpc::remote_startup(&rpc(&m), 0);
    let ui = Registry::new(|| 40);
    mirror_once(remote.as_ref(), &ui);
    let before = ui.snapshot();
    assert_eq!(ui.state("network"), Some(StartupState::Ready));
    drop(m);
    // the socket is gone: no rows, no panic, nothing changed
    assert!(mirror_once(remote.as_ref(), &ui));
    assert_eq!(ui.snapshot(), before);
}

#[test]
fn the_start_up_facet_is_served_and_not_quiet() {
    assert!(iyakki_ui_rpc::SERVED_FACETS.contains(&"startup"));
    assert!(!iyakki_ui_rpc::QUIET_FACETS.iter().any(|q| q.0 == "startup"));
}

// ---------------------------------------------------------------------------------------------------------------- the tools of the open apps (F-SDK-2480)

use iyakki_core_api::apptools::{AppTools as _, OfferedTools, ProgramTool};

fn pdf_tool(name: &str, ask: bool) -> ProgramTool {
    ProgramTool { app: "pdf".into(), name: name.into(), description: "a PDF tool".into(), schema: r#"{"type":"object"}"#.into(), ask }
}

#[test]
fn the_program_publishes_the_tools_of_its_open_apps_and_answers_the_calls_the_core_hands_it_audited_by_names() {
    let m = machine("apptools");
    let ann = remote_app_tools(&signed_in(&m, "ann"), 0);
    assert_eq!(ann.publish("ann", &[pdf_tool("pdf_view_status", false), pdf_tool("pdf_view_open", true), pdf_tool("bad name!", false)]).unwrap(), 2);
    let broker = m.core.fake.app_tools_fake();
    let listed: Vec<String> = broker.listed("ann").into_iter().map(|t| t.name).collect();
    assert_eq!(listed, ["pdf__pdf_view_status", "pdf__pdf_view_open"]);
    assert!(broker.listed("gus").is_empty(), "gus has nothing open");
    // the core makes a call (as its run engine does); the program polls for it and answers
    let core = m.core.clone();
    let call = std::thread::spawn(move || core.fake.app_tools_fake().call("ann", "pdf__pdf_view_status", r#"{"secret":"never in a log"}"#));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let got = loop {
        if let Some(c) = ann.next_call("ann") {
            break c;
        }
        assert!(std::time::Instant::now() < deadline, "no call came");
        std::thread::yield_now();
    };
    assert_eq!((got.app.as_str(), got.tool.as_str()), ("pdf", "pdf_view_status"));
    assert!(got.args.contains("never in a log"), "the program is given the arguments");
    ann.answer("ann", &got.id, Ok("Page 1 of 3.".into())).unwrap();
    assert_eq!(call.join().unwrap().unwrap(), "Page 1 of 3.");
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("apptools.publish ann 2 of 3 tools taken, the rest do not fit (left out: pdf__bad name!)")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with(&format!("apptools.answer ann {} via the UI program: done", got.id))), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("never in a log") || l.contains("Page 1")), "an argument and an answer are never in the log: {a:?}");
}

#[test]
fn the_tools_of_another_account_are_refused_also_on_the_raw_wire_and_nobody_signed_in_reaches_none() {
    let m = machine("apptools-x");
    remote_app_tools(&signed_in(&m, "ann"), 0).publish("ann", &[pdf_tool("pdf_view_status", false)]).unwrap();
    let gus_rpc = signed_in(&m, "gus");
    let gus = remote_app_tools(&gus_rpc, 0);
    // gus can neither replace ann's list, take her calls, nor answer one
    let e = gus.publish("ann", &[pdf_tool("evil", true)]).unwrap_err();
    assert!(refused(&e), "{e}");
    assert!(gus.next_call("ann").is_none());
    assert!(refused(&gus.answer("ann", "tc1", Ok("forged".into())).unwrap_err()));
    let e = gus_rpc.call::<Value>("CoreAppTools", 0, "publish", serde_json::json!(["ann", [pdf_tool("evil", true)]])).unwrap_err();
    assert!(refused(&e), "{e}");
    let names: Vec<String> = m.core.fake.app_tools_fake().listed("ann").into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["pdf__pdf_view_status"], "ann's list did not change");
    // gus's own list is his: he gets his own and none of ann's
    assert_eq!(gus.publish("gus", &[pdf_tool("pdf_view_status", false)]).unwrap(), 1);
    assert_eq!(m.core.fake.app_tools_fake().listed("gus").len(), 1);
    assert_eq!(m.core.fake.app_tools_fake().listed("ann").len(), 1);
    // nobody signed in
    let nobody = remote_app_tools(&rpc(&m), 0);
    assert!(refused(&nobody.publish("ann", &[pdf_tool("x", false)]).unwrap_err()));
    assert!(nobody.next_call("ann").is_none());
}

#[test]
fn over_a_chat_or_remote_connection_the_device_keys_keep_the_administrator_rule_and_the_screen_does_not() {
    use iyakki_core_api::{LightKind, LightOp, PanelOp, RadioKind};
    let m = machine("keys-remote");
    devices_world(&m);
    let h = m.core.fake.host_fake();
    h.set_radios(&[("rfkill0", "wlan", false, false), ("rfkill1", "bluetooth", false, false)]);
    h.set_panel_light("intel_backlight", 800, 800);
    // a guest at the screen: the keys, the slider and the dim work
    let gus_rpc = signed_in(&m, "gus");
    let gus = iyakki_ui_rpc::remote_host_facts(&gus_rpc, 0);
    assert!(gus.backlight_step(LightKind::Panel, LightOp::Up).is_ok());
    assert!(gus.radio_toggle(RadioKind::Bluetooth).is_ok());
    assert!(gus.panel_hold(PanelOp::Dim(50)).unwrap().acted);
    assert!(gus.panel_hold(PanelOp::Restore).unwrap().acted);
    // the same guest over the chat or remote connection: refused, by names
    let far_gus_rpc = signed_in_remote(&m, "gus");
    let far_gus = iyakki_ui_rpc::remote_host_facts(&far_gus_rpc, 0);
    for e in [
        far_gus.backlight_step(LightKind::Panel, LightOp::Up).map(|_| ()).unwrap_err(),
        far_gus.backlight_set(LightKind::Panel, 10).map(|_| ()).unwrap_err(),
        far_gus.radio_toggle(RadioKind::Wifi).map(|_| ()).unwrap_err(),
        far_gus.panel_hold(PanelOp::Dim(50)).map(|_| ()).unwrap_err(),
    ] {
        assert!(refused(&e) && e.contains("only an administrator"), "{e}");
    }
    // nobody signed in over the remote connection: refused too
    let far_nobody_rpc = Rpc::new(Connection::tcp(m.remote_addr.as_str(), Duration::from_secs(10)).unwrap());
    let far_nobody = iyakki_ui_rpc::remote_host_facts(&far_nobody_rpc, 0);
    assert!(far_nobody.backlight_set(LightKind::Keyboard, 10).is_err());
    assert!(far_nobody.panel_hold(PanelOp::Off).is_err());
    // an administrator over the remote connection keeps the rule's old allowance
    let far_ann_rpc = signed_in_remote(&m, "ann");
    let far_ann = iyakki_ui_rpc::remote_host_facts(&far_ann_rpc, 0);
    assert!(far_ann.backlight_step(LightKind::Panel, LightOp::Up).is_ok());
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("host.refused gus asked to switch a radio and is not an administrator")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("host.backlight gus stepped the Panel light Up")), "{a:?}");
}

/// F-SDK-9965 and F-SDK-9966 (test first): the picked-file door and the folder share over the socket. The account is held to the one signed in (another account cannot grant, take, ask, answer or stop for
/// ann); a picked file reads once and its path never comes back; a share card is answered once and only by the person asked.
#[test]
fn the_picked_file_door_and_the_folder_share_hold_the_person_over_the_socket() {
    let m = machine("pick-share");
    let tree = m.core.fake.file_tree_fake();
    tree.put_file("ann", "Documents/story.txt", "once upon a time");
    tree.put_file("ann", "Music/song.mp3", "la");
    let ann = remote_files_facet(&signed_in(&m, "ann"), 0);
    let gus = remote_files_facet(&signed_in(&m, "gus"), 0);
    // picked file: grant, look, take once
    assert!(refused(&gus.pick_grant("ann", "voice", "Documents/story.txt").unwrap_err()));
    let info = ann.pick_grant("ann", "voice", "Documents/story.txt").unwrap();
    assert_eq!((info.name.as_str(), info.size), ("story.txt", 16));
    assert!(refused(&gus.pick_info("ann", "voice").unwrap_err()) && refused(&gus.pick_take_text("ann", "voice", 100).unwrap_err()));
    assert!(ann.pick_grant("ann", "voice", "../gus/secret").is_err() && ann.pick_grant("ann", "voice", "Documents").is_err());
    assert_eq!(ann.pick_info("ann", "voice").unwrap(), Some(info));
    assert_eq!(ann.pick_take_text("ann", "voice", 100).unwrap().text, "once upon a time");
    assert!(ann.pick_take_text("ann", "voice", 100).is_err(), "once");
    ann.pick_grant("ann", "voice", "Music/song.mp3").unwrap();
    assert_eq!(ann.pick_take_bytes("ann", "voice", 100).unwrap().bytes, b"la");
    // share: the card, the answer once, the list, stop
    let a = ann.app_home_ask("ann", "files", "").unwrap();
    ann.app_decide("ann", "files", &a.call, true).unwrap();
    let req = iyakki_core_api::files::NetShareRequest { protocol: "sftp".into(), folder: "Music".into(), writable: false };
    assert!(refused(&gus.net_share_ask("ann", "files", &req).unwrap_err()));
    let ask = ann.net_share_ask("ann", "files", &req).unwrap();
    assert!(ask.card.contains("Music") && ask.card.contains("read only"), "{}", ask.card);
    assert!(refused(&gus.net_share_answer("ann", &ask.call, true).unwrap_err()));
    let running = ann.net_share_answer("ann", &ask.call, true).unwrap().unwrap();
    assert!(ann.net_share_answer("ann", &ask.call, true).is_err(), "answered once");
    assert!(refused(&gus.net_share_list("ann").unwrap_err()) && refused(&gus.net_share_stop("ann", &running.id).unwrap_err()));
    assert_eq!(ann.net_share_list("ann").unwrap().len(), 1);
    ann.net_share_stop("ann", &running.id).unwrap();
    assert!(ann.net_share_list("ann").unwrap().is_empty());
    assert!(ann.net_share_ask("ann", "files", &iyakki_core_api::files::NetShareRequest { protocol: "sftp".into(), folder: "../gus".into(), writable: false }).is_err());
}

/// F-SDK-9904 (test first): an SDK app's files over the socket. The app is NAMED in each call; the account is held to the one signed in; its own folder is all it sees until the person says yes to a card;
/// the question and the answer are audit lines by names; the whole home asked by a file app and by another app are different cards; a path that walks out never reaches the facet.
#[test]
fn an_sdk_apps_files_name_the_app_hold_the_person_and_ask_before_the_home() {
    use iyakki_core_api::files::AppFilesState;
    let m = machine("app-files");
    let tree = m.core.fake.file_tree_fake();
    tree.put_file("ann", "Documents/a.txt", "hello from ann");
    tree.put_file("ann", "todo.txt", "buy bread");
    let ann = remote_files_facet(&signed_in(&m, "ann"), 0);
    assert_eq!(ann.app_files_state("ann", "notes").unwrap(), AppFilesState { folders: vec![], built_in: false });
    let top: Vec<String> = ann.app_list("ann", "notes", "").unwrap().entries.iter().map(|e| e.name.clone()).collect();
    assert!(!top.contains(&"todo.txt".to_string()) && !top.contains(&"Documents".to_string()), "its own folder only: {top:?}");
    let e = ann.app_read_text("ann", "notes", "Home/Documents/a.txt", 100).unwrap_err();
    assert!(e.contains("notes"), "{e}");
    for bad in ["..", "../gus", "/etc/passwd", "Home/../x"] {
        assert!(ann.app_list("ann", "notes", bad).is_err(), "{bad}");
        assert!(ann.app_read_text("ann", "notes", bad, 100).is_err(), "{bad}");
    }
    let ask = ann.app_home_ask("ann", "notes", "Documents").unwrap();
    assert!(ask.summary.contains("notes") && ask.summary.contains("Documents"), "{}", ask.summary);
    assert!(ann.app_files_state("ann", "notes").unwrap().folders.is_empty(), "asking grants nothing");
    // another account cannot ask for ann, nor answer her question
    let gus = remote_files_facet(&signed_in(&m, "gus"), 0);
    assert!(refused(&gus.app_home_ask("ann", "notes", "").unwrap_err()));
    assert!(refused(&gus.app_decide("ann", "notes", &ask.call, true).unwrap_err()));
    assert!(refused(&gus.app_files_state("ann", "notes").unwrap_err()));
    ann.app_decide("ann", "notes", &ask.call, true).unwrap();
    assert_eq!(ann.app_files_state("ann", "notes").unwrap().folders, vec!["Documents".to_string()]);
    assert_eq!(ann.app_read_text("ann", "notes", "Home/Documents/a.txt", 100).unwrap(), "hello from ann");
    assert!(ann.app_read_text("ann", "notes", "Home/todo.txt", 100).is_err(), "a neighbour stays closed");
    // a built-in file app asks for all of it once and then has the home as its root; a change only asks
    let all = ann.app_home_ask("ann", "edit", "").unwrap();
    assert!(all.summary.contains("ALL your files"), "{}", all.summary);
    ann.app_decide("ann", "edit", &all.call, true).unwrap();
    assert_eq!(ann.app_read_text("ann", "edit", "todo.txt", 100).unwrap(), "buy bread");
    let ch = ann.app_change("ann", "edit", &FileChange::Save { path: "Documents/new.txt".into(), text: "the private text".into() }).unwrap();
    assert_eq!(tree.text_of("ann", "Documents/new.txt"), None, "asking changes nothing");
    assert!(ann.app_change("ann", "edit", &FileChange::Trash { path: "../gus".into() }).is_err());
    ann.app_decide("ann", "edit", &ch.call, true).unwrap();
    assert_eq!(tree.text_of("ann", "Documents/new.txt").as_deref(), Some("the private text"));
    let a = lines(&m);
    assert!(a.iter().any(|l| l.starts_with("app.files.asked ann") && l.contains("notes") && l.contains("Documents")), "{a:?}");
    assert!(a.iter().any(|l| l.starts_with("app.files.answered ann") && l.contains("edit") && l.contains("yes") && l.contains("done")), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("the private text")), "the text of a save is never in the log: {a:?}");
}

// F-PERF-06: the program publishes the tools of its open apps every few seconds. Every call wrote an audit line (a hash-chained append: a disk write on an idle machine, 256 tools,
// about 570 bytes every 5 s, seen on the QEMU image 2026-12-20). The audit now says the list when it CHANGES; the call itself still counts as "the program is there".
#[test]
fn publishing_the_same_tools_again_is_audited_once_and_a_changed_list_again() {
    let m = machine("apptools-same");
    let ann = remote_app_tools(&signed_in(&m, "ann"), 0);
    let one = [pdf_tool("pdf_view_status", false), pdf_tool("pdf_view_open", true)];
    for _ in 0..5 {
        assert_eq!(ann.publish("ann", &one).unwrap(), 2);
    }
    let count = |m: &Machine| lines(m).iter().filter(|l| l.starts_with("apptools.publish ann")).count();
    assert_eq!(count(&m), 1, "five identical publishes make one audit line: {:?}", lines(&m));
    assert_eq!(ann.publish("ann", &[pdf_tool("pdf_view_status", false)]).unwrap(), 1);
    assert_eq!(count(&m), 2, "a different list is audited");
    assert_eq!(ann.publish("ann", &one).unwrap(), 2);
    assert_eq!(count(&m), 3, "going back to the first list is a change too");
    // another person's identical list is her own change, not the first one's
    let gus = remote_app_tools(&signed_in(&m, "gus"), 0);
    gus.publish("gus", &one).unwrap();
    assert_eq!(lines(&m).iter().filter(|l| l.starts_with("apptools.publish gus")).count(), 1);
}
