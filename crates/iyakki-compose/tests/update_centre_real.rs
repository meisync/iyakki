//! The system update centre over the UI socket (F-SDK-7494, KI-3922): Settings > System update of the UI program reads the versions, installs and
//! rolls back through `host_probe().update_centre(..)`. Before this the answer was the trait's quiet default (no previous version, Install and Roll
//! back did nothing). The real accounts (`ann` an administrator, `bob` a plain person) run behind the real UI socket with a FAKE centre that has a
//! previous version and counts what reaches it.
//! WHAT/WHY/HOW TO REMOVE: this file tests `served_updatecentre.rs` (KI-3922); delete both together.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacets, AgentFacetsS6B, AuditApi, UpdateCentre, UpdateFound, UpdatePreview, UpdateTrust, UpdateVersions};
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

/// A centre that has a previous version and counts the changes that reach it.
#[derive(Default)]
struct Fake {
    installs: Mutex<Vec<String>>,
    rollbacks: Mutex<Vec<String>>,
}
impl UpdateCentre for Fake {
    fn data(&self) -> PathBuf {
        PathBuf::from("/var/lib/iyakki-test")
    }
    fn versions(&self) -> UpdateVersions {
        UpdateVersions { running: "0.2.0".into(), on_disk: "0.2.0".into(), variant: "lean".into(), previous: Some("0.1.9".into()), interrupted: None }
    }
    fn preview(&self, p: &UpdateFound) -> Result<UpdatePreview, String> {
        Ok(UpdatePreview { from: "0.2.0".into(), to: p.version.clone(), variant: p.variant.clone(), confirm: vec![], lines: vec!["a line".into()] })
    }
    fn install(&self, p: &UpdateFound, _confirmed: bool, who: &str) -> Result<String, String> {
        self.installs.lock().unwrap().push(format!("{who} {}", p.version));
        Ok("installed".into())
    }
    fn rollback(&self, who: &str) -> Result<String, String> {
        self.rollbacks.lock().unwrap().push(who.into());
        Ok("rolled back".into())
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

fn machine(tag: &str, centre: Arc<Fake>) -> Machine {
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
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_update_centre(centre);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does), as the facade.
fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

/// A connection that never signed in, as the facade.
fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

/// The centre as the page holds it.
fn centre_of(api: &RemoteAgentApi) -> Arc<dyn UpdateCentre> {
    api.host_probe().update_centre(Path::new("/ignored"))
}

fn pack() -> UpdateFound {
    UpdateFound { dir: PathBuf::from("/media/stick/u1"), version: "0.3.0".into(), variant: "lean".into(), trust: UpdateTrust::Signed }
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn versions_come_through_the_socket_with_the_previous_version() {
    let m = machine("versions", Arc::new(Fake::default()));
    // reading is for any signed-in person
    let bob = person(&m, "bob", "bobpass12345");
    let v = centre_of(&bob).versions();
    assert_eq!(v.previous.as_deref(), Some("0.1.9"), "{v:?}");
    assert_eq!(v.running, "0.2.0");
    assert_eq!(centre_of(&bob).data(), PathBuf::from("/var/lib/iyakki-test"));
    let p = centre_of(&bob).preview(&pack()).unwrap();
    assert_eq!(p.to, "0.3.0");
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_changes() {
    let fake = Arc::new(Fake::default());
    let m = machine("nobody", fake.clone());
    let c = centre_of(&nobody(&m));
    assert!(c.versions().interrupted.unwrap_or_default().contains("nobody is signed in"));
    assert!(c.rollback("x").unwrap_err().contains("nobody is signed in"));
    assert!(fake.rollbacks.lock().unwrap().is_empty());
}

#[test]
fn a_person_who_is_not_an_administrator_is_refused_install_and_rollback() {
    let fake = Arc::new(Fake::default());
    let m = machine("not-admin", fake.clone());
    let c = centre_of(&person(&m, "bob", "bobpass12345"));
    assert!(c.rollback("bob").unwrap_err().contains("administrator"));
    assert!(c.install(&pack(), true, "bob").unwrap_err().contains("administrator"));
    assert!(c.open_file(Path::new("/media/stick/u.tgz")).unwrap_err().contains("administrator"));
    assert!(c.fetch_file("https://example.org/u.tgz").unwrap_err().contains("administrator"));
    assert!(fake.rollbacks.lock().unwrap().is_empty() && fake.installs.lock().unwrap().is_empty(), "a change reached the centre");
    assert!(m.notes.lines().iter().any(|l| l.contains("update.install") && l.contains("bob") && l.contains("refused")));
}

#[test]
fn an_administrator_installs_and_rolls_back_as_the_account_of_the_connection() {
    let fake = Arc::new(Fake::default());
    let m = machine("admin", fake.clone());
    let c = centre_of(&person(&m, "ann", "annpass12345"));
    assert_eq!(c.rollback("someone-else").unwrap(), "rolled back");
    assert_eq!(c.install(&pack(), true, "someone-else").unwrap(), "installed");
    // the name the screen sends is not used: the core's account of the connection is
    assert_eq!(*fake.rollbacks.lock().unwrap(), vec!["ann".to_string()]);
    assert_eq!(*fake.installs.lock().unwrap(), vec!["ann 0.3.0".to_string()]);
    let text = m.notes.lines().join("\n");
    assert!(text.contains("update.rollback") && text.contains("update.install"), "{text}");
    assert!(!text.contains("/media/stick"), "a path reached the audit:\n{text}");
    // a folder that steps out of a drive with `..` is never taken
    let outside = UpdateFound { dir: PathBuf::from("/media/../etc"), ..pack() };
    assert!(c.install(&outside, true, "ann").is_err());
    assert_eq!(fake.installs.lock().unwrap().len(), 1);
}
