//! The Browser graphics, the client devices and the wake word's browser-session flag over the real UI socket (KI-1097). These three accessors of the
//! UI program's agent facade answered the quiet default before: the graphics page showed "automatic" and a change did nothing, the device page
//! changed nothing, and the wake word never asked the core. Here the real accounts (`ann` an administrator, `bob` a plain person), the real audit
//! sink and the core's real stores (in a temporary data folder) run behind the real socket, and the program's end is `RemoteAgentApi`, the object
//! the pages and the shell call through `agent()`. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AgentFacetsB2, AgentFacetsB3, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::clientmedia::DEVICE_PERMISSIONS;
use iyakki_shared::webgraphics::Mode;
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

struct Machine {
    notes: Arc<Notes>,
    sock: PathBuf,
    dir: PathBuf,
    /// The socket server: it lives as long as the machine.
    _on: iyakki_agent::contract_local::uiserve::UiServer,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A connection signed in as `name` (the sign-in the page does).
fn signed_in(path: &std::path::Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-media", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, dir: d, _on: on }
}

// ---------------------------------------------------------------------------------------------------------------- the tests

/// The wake word asks the core about the person of the connection. With nobody signed in the program listens on nothing (fail closed), and a
/// name that is not the signed-in account is answered no.
#[test]
fn a_wake_word_asks_the_core_about_the_signed_in_person_and_nobody_signed_in_listens_on_nothing() {
    let m = machine("wake");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let agent = RemoteAgentApi::new(ann);
    // no browser session is open in this test: the core answers no for the signed-in person
    assert!(!agent.browser_source().browser_session_active("ann"), "the core said a session is open");
    // another name is never answered yes for ann's connection
    assert!(!agent.browser_source().browser_session_active("bob"));

    // a connection that never signed in: the core refuses, and the program answers yes (the wake word does not listen)
    let nobody = RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()));
    assert!(nobody.browser_source().browser_session_active("ann"), "nobody signed in, yet the wake word may listen");
}

/// The Browser graphics: the reads are the core's, an administrator changes the mode, and a plain person's change is refused in words and changes
/// nothing. The audit names the change and the person, never a folder.
#[test]
fn the_browser_graphics_mode_is_the_cores_and_only_an_administrator_changes_it() {
    let m = machine("graphics");
    let ann = RemoteAgentApi::new(signed_in(&m.sock, "ann", "annpass12345"));
    let bob = RemoteAgentApi::new(signed_in(&m.sock, "bob", "bobpass12345"));
    let folder = std::path::Path::new("/nowhere/the-screen-chose");
    // the screen's folder is ignored: the core answers for its own data folder
    assert!(!ann.web_graphics().status(folder).line.starts_with("unavailable"), "the core did not answer the status");
    // an administrator sets software; the core now reports it
    ann.web_graphics().set_mode(folder, Mode::Software).expect("an administrator sets the mode");
    assert_eq!(ann.web_graphics().load_mode(folder).0, Mode::Software);
    // a plain person is refused in words and the mode stays
    let e = bob.web_graphics().set_mode(folder, Mode::Hardware).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    assert_eq!(bob.web_graphics().load_mode(folder).0, Mode::Software, "a plain person changed the mode");
    // the audit names the change and the person, never a folder
    let log = m.notes.everything();
    assert!(log.contains("graphics.ui.set_mode"), "no audit line: {log}");
    assert!(!log.contains("nowhere"), "the audit carries a folder: {log}");
}

/// The client devices: an administrator switches a permission, a plain person cannot, and the device id is a word (no path).
#[test]
fn a_client_device_permission_is_changed_by_an_administrator_only_and_the_device_id_is_a_word() {
    let m = machine("device");
    let ann = RemoteAgentApi::new(signed_in(&m.sock, "ann", "annpass12345"));
    let bob = RemoteAgentApi::new(signed_in(&m.sock, "bob", "bobpass12345"));
    let folder = std::path::Path::new("/nowhere/the-screen-chose");
    let (name, cap, _) = DEVICE_PERMISSIONS[0];
    // the administrator grants it: the core answers with the capability it changed, which is the table's own entry
    let changed = ann.client_media().set_permission(folder, "dev-1", name, true, "ann", 0).expect("an administrator grants a permission");
    assert_eq!(changed, cap);
    assert!(ann.client_media().device_holds(folder, "dev-1").iter().any(|c| c == cap), "the grant is not held");
    // a plain person cannot take it away
    let e = bob.client_media().set_permission(folder, "dev-1", name, false, "bob", 0).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    assert!(ann.client_media().device_holds(folder, "dev-1").iter().any(|c| c == cap), "a plain person revoked it");
    // a device id that is a path is refused in words
    let e = ann.client_media().set_permission(folder, "../dev-1", name, true, "ann", 0).unwrap_err();
    assert!(e.contains("device of this computer"), "{e}");
    // the audit names the device and the permission, never a folder
    let log = m.notes.everything();
    assert!(log.contains("clientmedia.ui.set_permission"), "no audit line: {log}");
}

/// F-MOB-53: the Mobile view's scopes of a client device over the split UI's wire: an administrator sets them, a plain person cannot,
/// the core's table judges the words, and the audit names the device and the scope words only.
#[test]
fn the_mobile_view_scopes_of_a_device_are_read_and_set_over_the_wire_by_an_administrator_only() {
    let m = machine("mobile-scopes");
    let ann = RemoteAgentApi::new(signed_in(&m.sock, "ann", "annpass12345"));
    let bob = RemoteAgentApi::new(signed_in(&m.sock, "bob", "bobpass12345"));
    let folder = std::path::Path::new("/nowhere/the-screen-chose");
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<String>>();
    assert!(ann.client_media().mobile_scopes(folder, "dev-1").is_empty(), "off until switched on");
    ann.client_media().set_mobile_scopes(folder, "dev-1", &s(&["work.read", "work.answer"]), "ann", 0).expect("an administrator switches the Mobile view on");
    assert_eq!(ann.client_media().mobile_scopes(folder, "dev-1"), s(&["work.read", "work.answer"]));
    assert!(ann.client_media().mobile_scopes(folder, "dev-2").is_empty(), "another device is another entry");
    // a plain person changes nothing; a word that is not a scope and a device id that is a path are refused in words
    let e = bob.client_media().set_mobile_scopes(folder, "dev-1", &[], "bob", 0).unwrap_err();
    assert!(e.contains("administrator"), "{e}");
    assert!(ann.client_media().set_mobile_scopes(folder, "dev-1", &s(&["work.everything"]), "ann", 0).unwrap_err().contains("not a scope"));
    assert!(ann.client_media().set_mobile_scopes(folder, "../dev-1", &s(&["work.read"]), "ann", 0).unwrap_err().contains("device of this computer"));
    assert_eq!(ann.client_media().mobile_scopes(folder, "dev-1"), s(&["work.read", "work.answer"]));
    // the device's permissions and role are not touched by it
    assert!(ann.client_media().device_holds(folder, "dev-1").is_empty());
    // off
    ann.client_media().set_mobile_scopes(folder, "dev-1", &[], "ann", 0).unwrap();
    assert!(ann.client_media().mobile_scopes(folder, "dev-1").is_empty());
    let log = m.notes.everything();
    assert!(log.contains("clientmedia.ui.set_mobile_scopes") && log.contains("work.read,work.answer") && log.contains("Mobile view off"), "{log}");
    // never a folder; a word the core refused is only in the core's own refusal sentence, not among the scopes that were set
    assert!(!log.contains("nowhere") && !log.contains("Mobile view work.everything"), "the audit carries a folder, or a refused word as if it were set: {log}");
}
