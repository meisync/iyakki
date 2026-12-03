//! "My processes" over the UI socket (KI-1097 `proc_owner`): the System tile lists the programs started for the person and may stop one.
//! With the quiet default the list is always empty and a stop is unavailable. The program's end is `RemoteAgentApi`; the core's object
//! does the work. Real accounts (`ann` the first administrator, `bob` a plain person), the real audit sink and real child processes
//! run behind the real UI socket. The claims are made in this test process, which is the core here.
//! Rules checked: whose list is the account of the connection (the name and the admin flag the screen sends are not trusted), nobody
//! signed in gets nothing, a process that is not the account's own cannot be stopped, process 1 cannot be stopped, command lines are
//! redacted before they cross the socket, the audit has the account and the number and no command line.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::procowner::{claim, ClaimGuard};
use iyakki_agent_api::AgentFacetsB2;
use iyakki_agent_api::{AccountsApi, AgentFacets, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::sysinfo::SysRoots;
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

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-po", tag);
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
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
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

/// A real child process claimed for `user`; killed when dropped.
struct Prog {
    child: Child,
    _claim: ClaimGuard,
}
impl Prog {
    fn pid(&self) -> u32 {
        self.child.id()
    }
}
impl Drop for Prog {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(user: &str, what: &str, script: &str) -> Prog {
    let child = Command::new("sh").arg("-c").arg(script).spawn().expect("sh starts");
    let c = claim(child.id(), user, what);
    Prog { child, _claim: c }
}

fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists() && std::fs::read_to_string(format!("/proc/{pid}/stat")).map(|s| !s.contains(") Z ")).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn the_list_holds_the_programs_claimed_for_the_account_of_the_connection() {
    let m = machine("mine");
    let p = start("ann", "po-test-ann-list", "sleep 60");
    let ann = person(&m, "ann", "annpass12345");
    // with the quiet default the list is empty
    let rows = ann.proc_owner().mine(&SysRoots::real(), "ann", true);
    let row = rows.iter().find(|o| o.proc.pid == p.pid()).expect("ann's program is not in her list");
    assert_eq!(row.owner, "ann");
    assert_eq!(row.what, "po-test-ann-list");
}

#[test]
fn a_plain_person_does_not_see_anothers_program_even_if_the_screen_says_admin() {
    let m = machine("bobsees");
    let p = start("ann", "po-test-ann-hidden", "sleep 60");
    let bob = person(&m, "bob", "bobpass12345");
    let rows = bob.proc_owner().mine(&SysRoots::real(), "ann", true); // the screen's name and flag are dropped
    assert!(rows.iter().all(|o| o.proc.pid != p.pid()), "bob saw ann's program");
}

#[test]
fn nobody_signed_in_gets_an_empty_list_and_no_stop() {
    let m = machine("nobody");
    let p = start("ann", "po-test-ann-nobody", "sleep 60");
    let w = nobody(&m);
    assert!(w.proc_owner().mine(&SysRoots::real(), "ann", true).is_empty(), "a list was given to nobody");
    assert!(w.proc_owner().stop(&SysRoots::real(), "ann", true, p.pid(), true).is_err(), "a stop was done for nobody");
    std::thread::sleep(Duration::from_millis(200)); // flaky-ok: waits for a child process the test started; the loop below it is bounded by a count, not by this pause
    assert!(alive(p.pid()), "the program was stopped for nobody");
}

#[test]
fn a_person_cannot_stop_a_program_that_is_not_theirs() {
    let m = machine("bobstop");
    let p = start("ann", "po-test-ann-safe", "sleep 60");
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.proc_owner().stop(&SysRoots::real(), "ann", true, p.pid(), true).is_err(), "bob stopped ann's program");
    assert!(bob.proc_owner().stop(&SysRoots::real(), "bob", false, std::process::id(), true).is_err(), "bob stopped the core");
    std::thread::sleep(Duration::from_millis(200)); // flaky-ok: waits for a child process the test started; the loop below it is bounded by a count, not by this pause
    assert!(alive(p.pid()), "ann's program is gone");
}

#[test]
fn process_one_is_never_stopped_not_even_by_an_administrator() {
    let m = machine("pid1");
    let ann = person(&m, "ann", "annpass12345");
    assert!(ann.proc_owner().stop(&SysRoots::real(), "ann", true, 1, true).is_err());
    assert!(ann.proc_owner().stop(&SysRoots::real(), "ann", true, std::process::id(), true).is_err(), "the core stopped itself");
}

#[test]
fn the_owner_can_stop_their_own_program_and_the_audit_has_no_command_line() {
    let m = machine("stop");
    let p = start("ann", "po-test-ann-stop", "sleep 61");
    let ann = person(&m, "ann", "annpass12345");
    ann.proc_owner().stop(&SysRoots::real(), "mallory", false, p.pid(), true).expect("ann could not stop her own program");
    let mut p = p;
    for _ in 0..50 { // flaky-ok: bounded poll (50 x 100 ms) for a child process to appear
        if p.child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100)); // flaky-ok: waits for a child process the test started; the loop below it is bounded by a count, not by this pause
    }
    assert!(p.child.try_wait().unwrap().is_some(), "the program is still running");
    let lines = m.notes.lines();
    let text = lines.join("\n");
    let pid = p.pid().to_string();
    // the first column is the screen program's account; the person is in the detail
    assert!(lines.iter().any(|l| l.to_lowercase().contains("system.kill") && l.contains(&pid) && l.to_lowercase().contains("ann")), "no kill line with ann and the number:\n{text}");
    assert!(!text.contains("sleep 61"), "a command line reached the audit:\n{text}");
    assert!(!text.to_lowercase().contains("mallory"), "a name from the screen reached the audit:\n{text}");
}

#[test]
fn a_secret_in_a_command_line_never_reaches_the_program() {
    let m = machine("redact");
    let secret = "hunter2hunter2xyz";
    let p = start("ann", &format!("job with token={secret}"), &format!("sleep 60; : --password={secret}"));
    let ann = person(&m, "ann", "annpass12345");
    let rows = ann.proc_owner().mine(&SysRoots::real(), "ann", true);
    let row = rows.iter().find(|o| o.proc.pid == p.pid()).expect("ann's program is not in her list");
    assert!(!row.proc.cmd.contains(secret), "the command line crossed the socket raw: {}", row.proc.cmd);
    assert!(!row.what.contains(secret), "the claim text crossed the socket raw: {}", row.what);
}

#[test]
fn as_user_still_runs_the_closure_in_the_program() {
    let m = machine("asuser");
    let ann = person(&m, "ann", "annpass12345");
    let mut ran = false;
    ann.proc_owner().as_user("ann", &mut || ran = true);
    assert!(ran);
}
