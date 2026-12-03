//! The plain calls of `AgentSettings` over the UI socket (KI-1097): real accounts, the real UI socket, the real core functions.
//! Rules checked: nobody signed in is refused in words, the time server rules are the core's own, a home folder is asked for the account of the connection
//! only (an administrator may name another), the data folder the screen passes is dropped, a file may be resolved and its folder made only where the account
//! may write, and an error is explained without looking at a path the account may not read.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentSettings};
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
    sock: PathBuf,
    data: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

static HOME_ONCE: Once = Once::new(); // flaky-ok: set once with one constant before any test of this file reads it

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    HOME_ONCE.call_once(|| std::env::set_var("HOME", "/")); // flaky-ok: set once, before any test of this file reads it
    let d = iyakki_agent::testdir::short("iyakki-set", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    svc.on_login("ann", "annpass12345", false);
    svc.on_login("bob", "bobpass12345", false);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), data, _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

fn ann(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some(("ann", "annpass12345"))))
}

fn bob(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some(("bob", "bobpass12345"))))
}

fn direct(m: &Machine, who: Option<(&str, &str)>) -> (Rpc, u64) {
    let rpc = rpc_of(m, who);
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_settings", json!([])).unwrap();
    (rpc, obj)
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_the_program_keeps_the_defaults() {
    let m = machine("nobody");
    let (rpc, obj) = direct(&m, None);
    for (call, args) in [("ntp_valid_server", json!(["pool.ntp.org"])), ("ntp_servers_for", json!([""])), ("scope_home_root", json!(["bob"])), ("profilepolicy_timer_reset", json!(["bob"]))] {
        let r = rpc.call::<Value>("CoreSettings", obj, call, args);
        assert!(r.as_ref().is_err_and(|e| e.contains("sign in")), "{call}: {r:?}");
    }
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(!none.ntp_valid_server("pool.ntp.org"));
    assert!(none.ntp_servers_for("").is_empty());
    assert_eq!(none.scope_home_root("bob", &m.data), PathBuf::new());
    let made = std::env::temp_dir().join(format!("iyakki-set-nobody-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&made);
    assert!(none.scope_ensure_parent(&made.join("a/b")).is_err());
    assert!(none.scope_resolve_for_write(Path::new("/"), "/tmp/x").is_err());
    assert!(!made.exists());
}

#[test]
fn the_time_server_rules_are_the_cores_own() {
    let m = machine("ntp");
    let b = bob(&m);
    for s in ["pool.ntp.org", "time.example.org", "10.0.0.1", "[bad]", "has space", "", "a;b"] {
        assert_eq!(b.ntp_valid_server(s), iyakki_agent::ntp::valid_server(s), "{s:?}");
    }
    assert!(b.ntp_valid_server("pool.ntp.org") && !b.ntp_valid_server("has space"));
    assert_eq!(b.ntp_servers_for("time.example.org"), vec!["time.example.org".to_string()]);
    assert_eq!(b.ntp_servers_for("not valid!"), iyakki_agent::ntp::servers_for("not valid!"));
    assert!(!b.ntp_servers_for("").is_empty());
    // an over-long name is refused in words by the core, and the program says it is no server
    assert!(!b.ntp_valid_server(&"a".repeat(300)));
}

#[test]
fn a_home_folder_is_asked_for_the_account_of_the_connection_and_the_screens_data_folder_is_dropped() {
    let m = machine("home");
    let (a, b) = (ann(&m), bob(&m));
    let own = b.scope_home_root("bob", Path::new("/nonexistent/elsewhere"));
    assert_eq!(own, iyakki_agent::scope::home_root("bob", &m.data));
    assert!(own.starts_with(&m.data), "{}", own.display());
    // bob may not ask for ann's: the program gets the empty path, and a direct call shows the core's words
    assert_eq!(b.scope_home_root("ann", &m.data), PathBuf::new());
    let (rpc, obj) = direct(&m, Some(("bob", "bobpass12345")));
    let r = rpc.call::<PathBuf>("CoreSettings", obj, "scope_home_root", json!(["ann"]));
    assert!(r.as_ref().is_err_and(|e| e.contains("administrator")), "{r:?}");
    let r = rpc.call::<PathBuf>("CoreSettings", obj, "scope_home_root", json!(["../etc"]));
    assert!(r.as_ref().is_err_and(|e| e.contains("valid")), "{r:?}");
    // ann is an administrator and may name bob
    assert_eq!(a.scope_home_root("bob", &m.data), own);
}

#[test]
fn the_timer_reset_is_for_the_account_of_the_connection_or_an_administrator() {
    let m = machine("timer");
    let (rpc, obj) = direct(&m, Some(("bob", "bobpass12345")));
    assert_eq!(rpc.call::<bool>("CoreSettings", obj, "profilepolicy_timer_reset", json!(["bob"])), Ok(true));
    let r = rpc.call::<bool>("CoreSettings", obj, "profilepolicy_timer_reset", json!(["ann"]));
    assert!(r.as_ref().is_err_and(|e| e.contains("administrator")), "{r:?}");
    let (rpc, obj) = direct(&m, Some(("ann", "annpass12345")));
    assert_eq!(rpc.call::<bool>("CoreSettings", obj, "profilepolicy_timer_reset", json!(["bob"])), Ok(true));
}

#[test]
fn a_file_is_resolved_and_its_folder_made_only_where_the_account_may_write() {
    // the plain user may write under /home/<name> only (the core's role rule); an administrator may write anywhere the rule gives "/"
    let m = machine("write");
    let (a, b) = (ann(&m), bob(&m));
    let home = a.scope_home_root("ann", &m.data);
    let out = home.join("exports/deep/out.csv");
    // the administrator: resolved as the core resolves it, and the folder is made by the core
    let got = a.scope_resolve_for_write(Path::new("/"), &out.to_string_lossy()).expect("ann may write in her home");
    assert_eq!(got, iyakki_agent::scope::resolve_for_write(Path::new("/"), &out.to_string_lossy()).unwrap());
    assert!(a.scope_ensure_parent(&got).is_ok());
    assert!(got.parent().unwrap().is_dir());
    // the plain user: the same folder (outside /home/bob) is refused in words, and nothing is made
    let theirs = home.join("bob-made/deep/f.txt");
    let r = b.scope_ensure_parent(&theirs);
    assert!(r.as_ref().is_err_and(|e| e.contains("permission denied")), "{r:?}");
    assert!(!home.join("bob-made").exists());
    let r = b.scope_resolve_for_write(Path::new("/"), &theirs.to_string_lossy());
    assert!(r.as_ref().is_err_and(|e| e.contains("permission denied")), "{r:?}");
    assert!(b.scope_resolve_for_write(Path::new("/"), "/etc/shadow").is_err());
    // a path that is not full, or has .., is refused by the core before it looks
    let r = b.scope_ensure_parent(Path::new("relative/x"));
    assert!(r.as_ref().is_err_and(|e| e.contains("full path")), "{r:?}");
    let r = a.scope_ensure_parent(&home.join("a/../../b/x"));
    assert!(r.as_ref().is_err_and(|e| e.contains("full path")), "{r:?}");
    assert!(!home.parent().unwrap().join("b").exists());
}

#[test]
fn an_error_is_explained_by_the_core_and_a_path_the_account_may_not_read_is_not_looked_at() {
    let m = machine("explain");
    let (a, b) = (ann(&m), bob(&m));
    let home = a.scope_home_root("ann", &m.data);
    let e = std::io::Error::from_raw_os_error(2);
    let inside = home.join("nothing/here.txt");
    // the administrator may read there: the core's own explanation (it looks at the disk)
    assert_eq!(a.scope_explain_io(&e, &inside, "read"), iyakki_agent::scope::explain_io(&e, &inside, "read"));
    // the plain user may not read ann's home: the plain sentence only
    assert!(b.scope_explain_io(&e, &inside, "read").ends_with("(os error 2)"));
    // outside: the plain sentence, no look at the disk
    let secret = Path::new("/etc/iyakki-set-secret/x");
    let s = b.scope_explain_io(&e, secret, "read");
    assert!(s.starts_with("cannot read /etc/iyakki-set-secret/x: "), "{s}");
    assert_ne!(s, iyakki_agent::scope::explain_io(&e, secret, "read"));
    // a verb with a control character is refused by the core; the program still says something
    let s = b.scope_explain_io(&e, &inside, "read\nnow");
    assert!(s.starts_with("cannot read\nnow "), "{s}");
}

// ---------------------------------------------------------------------------------------------------------------- lane CA2 (2026-12-02, D-1202-9)

#[test]
fn the_install_row_of_the_start_up_page_is_worked_out_by_the_core_from_the_accounts_own_jobs() {
    use iyakki_shared::startup::{Registry as Startup, StartupState};
    // the program's row id and the agent's row id are one word
    assert_eq!(iyakki_ui_rpc::INSTALL_ROW, iyakki_agent::installstartup::ID);
    let m = machine("install-row");
    let b = bob(&m);
    use iyakki_agent::installstartup::ID;
    // no install was started: the core answers the quiet row and the program's own registry takes it over what it showed before
    let mine = Startup::new(|| 0);
    mine.report(ID, StartupState::Failed("an old failure".into()));
    assert!(b.installstartup_report(&mine, &[]), "the row changed");
    assert_eq!(mine.state(ID), Some(StartupState::Disabled));
    // the jobs the screen passes are dropped: a screen that claims a running install gets the core's word, not its own
    let lie = iyakki_shared::jobs::Job { id: "j1".into(), label: String::new(), command: "iyakki quick-install k3s".into(), cwd: String::new(), owner: "bob".into(), workspace: iyakki_agent::quickinstall::WORKSPACE.into(), pid: 0, state: iyakki_shared::jobs::State::Running, started_ms: 1, ended_ms: 0, progress: None, last_line: String::new(), last_active_ms: 0, dismissed: false };
    let again = Startup::new(|| 0);
    again.report(ID, StartupState::Starting { step: "old".into() });
    b.installstartup_report(&again, &[lie]);
    assert_eq!(again.state(ID), Some(StartupState::Disabled));
    // nobody signed in: refused, the row stays as it was
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let untouched = Startup::new(|| 0);
    untouched.report(ID, StartupState::Failed("kept".into()));
    assert!(!none.installstartup_report(&untouched, &[]));
    assert_eq!(untouched.state(ID), Some(StartupState::Failed("kept".into())));
}

#[test]
fn the_last_three_methods_are_served_the_site_name_the_readers_data_file_and_the_holder_name() {
    // F-SDK-7415 (lane K4): the three that no page called yet; each acts for the account of the connection and uses the core's own data folder
    let m = machine("last-three");
    let b = bob(&m);
    assert_eq!(b.profilepolicy_clean_site("https://Example.org/path"), iyakki_agent::profilepolicy::clean_site("https://Example.org/path"));
    assert!(b.profilepolicy_clean_site("not a site\n").is_err());
    // the readers data file: the screen's own data folder is dropped, the file is the core's under its data folder
    let got = b.profilepolicy_reader_data_path(Path::new("/nonexistent/elsewhere"), "bob", "bob");
    assert_eq!(got, iyakki_agent::profilepolicy::reader_data_path(&m.data, "bob", "bob"));
    assert!(got.as_ref().is_some_and(|p| p.starts_with(&m.data)), "{got:?}");
    // another person's file: refused for a plain user (the program gets None), allowed for an administrator
    assert!(b.profilepolicy_reader_data_path(&m.data, "ann", "ann").is_none());
    assert!(ann(&m).profilepolicy_reader_data_path(&m.data, "bob", "bob").is_some());
    // a file name that is a path is refused in words
    let (rpc, obj) = direct(&m, Some(("bob", "bobpass12345")));
    let r = rpc.call::<Option<PathBuf>>("CoreSettings", obj, "profilepolicy_reader_data_path", json!(["bob", "../../etc/passwd"]));
    assert!(r.as_ref().is_err_and(|e| e.contains("valid")), "{r:?}");
    // the holder name is the core's own, whatever data folder the screen names
    assert_eq!(b.profilestore_holder_id(Path::new("/nonexistent/elsewhere")), iyakki_agent::profilestore::holder_id(&m.data));
    assert!(!b.profilestore_holder_id(&m.data).is_empty());
    // nobody signed in gets the quiet answers and the core's sentence on a direct call
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(none.profilepolicy_clean_site("example.org").is_err());
    assert!(none.profilepolicy_reader_data_path(&m.data, "bob", "bob").is_none());
    assert_eq!(none.profilestore_holder_id(&m.data), "");
}
