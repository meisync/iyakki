//! The board runner over the UI socket (F-SDK-6201, D-1202-5 strict form): a board with no AI IDE runs the project's `test` and `coverage` command through
//! the core's object `CoreRunner` (root call `core_runner`). Real accounts (`ann` an administrator with the full terminal, `bob` a plain person), the real UI socket,
//! the real audit sink, the core's real runner and real programs (`/bin/echo`, `/bin/sh`). Nothing runs in the program itself.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteBoardRunner, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The core's audit sink: every record as (user, event, detail).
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
    data: PathBuf,
    sock: PathBuf,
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
    let d = iyakki_agent::testdir::short("iyakki-rn", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    svc.on_login("ann", "annpass12345", false);
    svc.on_login("bob", "bobpass12345", false);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { notes, data, sock: on.path().to_path_buf(), _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

/// A workspace folder with the given `.iyakki/project.json`, registered for `user` in the core's list (the file the AI IDE keeps). Returns the id.
fn workspace(m: &Machine, user: &str, name: &str, config: &str) -> (PathBuf, String) {
    let folder = m.dir.join(format!("ws-{user}-{name}"));
    std::fs::create_dir_all(folder.join(".iyakki")).unwrap();
    std::fs::write(folder.join(".iyakki/project.json"), config).unwrap();
    let mut reg = iyakki_shared::workspace::Registry::load(&m.data, user);
    let w = reg.add(name, &folder).unwrap();
    (std::fs::canonicalize(&folder).unwrap(), w.id)
}

const ECHO_CONFIG: &str = r#"{"commands":{"test":"/bin/echo all tests passed","coverage":"/bin/echo 91 percent","deploy":"/bin/echo never"}}"#;

fn ann(m: &Machine) -> RemoteBoardRunner {
    RemoteBoardRunner::connect(&rpc_of(m, Some(("ann", "annpass12345")))).unwrap()
}

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_runs() {
    let m = machine("nobody");
    let (folder, id) = workspace(&m, "ann", "Shop", r#"{"commands":{"test":"/bin/sh"}}"#);
    let r = RemoteBoardRunner::connect(&rpc_of(&m, None)).unwrap();
    for e in [r.commands(&id).err(), r.plan(&id, "test").err()] {
        assert!(e.is_some_and(|e| e.contains("signed in")));
    }
    assert!(!folder.join("marker").exists());
}

#[test]
fn a_person_below_the_full_terminal_is_refused() {
    let m = machine("below");
    let (_, id) = workspace(&m, "bob", "Shop", ECHO_CONFIG);
    let r = RemoteBoardRunner::connect(&rpc_of(&m, Some(("bob", "bobpass12345")))).unwrap();
    let e = r.plan(&id, "test").unwrap_err();
    assert!(e.contains("full terminal"), "{e}");
}

#[test]
fn only_the_two_named_commands_are_offered_and_a_command_from_the_screen_is_no_kind() {
    let m = machine("offered");
    let (_, id) = workspace(&m, "ann", "Shop", ECHO_CONFIG);
    let r = ann(&m);
    let list = r.commands(&id).unwrap();
    assert_eq!(list, vec![("test".to_string(), "/bin/echo all tests passed".to_string()), ("coverage".to_string(), "/bin/echo 91 percent".to_string())], "deploy is never offered");
    for bad in ["deploy", "/bin/sh -c id", "Test", "test ", ""] {
        assert!(r.plan(&id, bad).is_err(), "{bad:?} must not be a kind");
    }
}

#[test]
fn a_run_needs_the_yes_with_the_exact_line_and_is_audited_by_name_only() {
    let m = machine("yes");
    let (_, id) = workspace(&m, "ann", "Shop", ECHO_CONFIG);
    let r = ann(&m);
    let plan = r.plan(&id, "test").unwrap();
    assert_eq!(plan.line, "/bin/echo all tests passed");
    let out = r.run(&id, "test", &plan).unwrap();
    assert_eq!((out.code, out.text.trim()), (0, "all tests passed"));
    let lines = m.notes.lines().join("\n");
    assert!(lines.contains("runner.test") && lines.contains("Shop passed") && lines.contains("via the UI program"), "{lines}");
    assert!(!lines.contains("all tests passed") && !lines.contains("/bin/echo"), "the audit holds neither the line nor the output: {lines}");
    // the token is spent: the same answer cannot run it again
    assert!(r.run(&id, "test", &plan).unwrap_err().contains("already answered"));
}

#[test]
fn a_no_starts_nothing_and_a_wrong_token_or_line_or_kind_starts_nothing() {
    let m = machine("no");
    let (folder, id) = workspace(&m, "ann", "Shop", r#"{"commands":{"test":"/usr/bin/touch marker","coverage":"/usr/bin/touch marker2"}}"#);
    let r = ann(&m);
    let plan = r.plan(&id, "test").unwrap();
    r.deny(&id, "test", &plan).unwrap();
    assert!(!folder.join("marker").exists(), "a no started the program");
    assert!(m.notes.lines().iter().any(|l| l.contains("runner.denied")));
    assert!(r.run(&id, "test", &plan).is_err(), "a spent token runs nothing");
    let p2 = r.plan(&id, "test").unwrap();
    let forged = iyakki_ui_rpc::WirePlan { line: "/usr/bin/touch other".into(), token: p2.token.clone() };
    assert!(r.run(&id, "test", &forged).unwrap_err().contains("changed"), "a line that was not shown");
    assert!(r.run(&id, "coverage", &iyakki_ui_rpc::WirePlan { line: p2.line.clone(), token: p2.token.clone() }).is_err(), "a token of another kind");
    assert!(!folder.join("marker").exists() && !folder.join("marker2").exists());
}

#[test]
fn a_config_with_a_shell_character_or_another_persons_workspace_runs_nothing() {
    let m = machine("refused");
    let (folder, id) = workspace(&m, "ann", "Piped", r#"{"commands":{"test":"touch marker; echo hi"}}"#);
    let r = ann(&m);
    let e = r.plan(&id, "test").unwrap_err();
    assert!(e.contains("plain program"), "{e}");
    assert!(!folder.join("marker").exists());
    // bob's workspace is not in ann's list
    let (_, bob_id) = workspace(&m, "bob", "Mine", ECHO_CONFIG);
    assert!(r.plan(&bob_id, "test").unwrap_err().contains("not in your list"));
}

#[test]
fn a_config_that_is_a_link_is_not_followed() {
    let m = machine("link");
    let (folder, id) = workspace(&m, "ann", "Linked", ECHO_CONFIG);
    std::fs::remove_file(folder.join(".iyakki/project.json")).unwrap();
    let outside = m.dir.join("outside.json");
    std::fs::write(&outside, ECHO_CONFIG).unwrap();
    std::os::unix::fs::symlink(&outside, folder.join(".iyakki/project.json")).unwrap();
    let e = ann(&m).plan(&id, "test").unwrap_err();
    assert!(e.contains("no .iyakki/project.json"), "{e}");
}
