//! The workspace lock over the UI socket (KI-1097 `workspace_locks`): the AI IDE takes the lock of a folder through the facade's
//! `workspace_locks()`. With the quiet default every window believes it holds the lock. The program's end is `RemoteAgentApi`; the core's
//! object does the work. Real accounts (`ann` an administrator whose write scope is narrowed to two folders, `bob` a plain person), the real
//! audit sink and the real lock files run behind the real UI socket.
//! Written BEFORE the fix: they fail until the core serves the accessor.
//! Rules checked: the lock is of the account of the connection (a name the screen sends is not trusted), the folder must be inside what the
//! account may write, nobody signed in is refused, the audit has names only.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacets, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{PolicyOverride, Role};
use iyakki_shared::workspace::{lock_path, LockState};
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
    /// A folder `ann` may write in.
    work: PathBuf,
    /// A second folder of `ann`'s scope (another workspace).
    work2: PathBuf,
    /// The core's own data folder: outside every account's write scope.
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

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-wl", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let work = d.join("work");
    let work2 = d.join("work2");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&work2).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        let me = u.authenticate("ann", "annpass12345").unwrap();
        let ov = PolicyOverride { fs_write: Some(vec![work.display().to_string(), work2.display().to_string()]), ..Default::default() };
        u.set_overrides(&me, "ann", ov).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, work, work2, data, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does), as the facade. Each call is one window of the IDE.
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

const NOW: u64 = 1_000_000;

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn a_second_window_is_told_the_workspace_is_held_by_the_first() {
    let m = machine("held");
    let w1 = person(&m, "ann", "annpass12345");
    let w2 = person(&m, "ann", "annpass12345");
    assert_eq!(w1.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine);
    // with the quiet default this is Mine too: two windows edit one folder unaware
    match w2.workspace_locks().acquire(&m.work, "ann", "s2", NOW + 5) {
        LockState::Held(l) => assert_eq!(l.session, "s1"),
        s => panic!("the second window was not told the folder is held: {s:?}"),
    }
    let live = w2.workspace_locks().live(&m.work, NOW + 6).expect("a live lock");
    assert_eq!(live.session, "s1");
    assert!(lock_path(&m.work).exists(), "the core wrote no lock file");
}

#[test]
fn refresh_follows_the_holder_and_take_over_moves_the_lock() {
    let m = machine("takeover");
    let w1 = person(&m, "ann", "annpass12345");
    let w2 = person(&m, "ann", "annpass12345");
    assert_eq!(w1.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine);
    assert!(w1.workspace_locks().refresh(&m.work, "ann", "s1", NOW + 1));
    assert!(!w2.workspace_locks().refresh(&m.work, "ann", "s2", NOW + 2), "s1 holds it");
    w2.workspace_locks().take_over(&m.work, "ann", "s2", NOW + 3);
    assert!(w2.workspace_locks().refresh(&m.work, "ann", "s2", NOW + 4));
    assert!(!w1.workspace_locks().refresh(&m.work, "ann", "s1", NOW + 5), "s2 took it over");
}

#[test]
fn two_workspaces_do_not_lock_each_other() {
    let m = machine("two");
    let w1 = person(&m, "ann", "annpass12345");
    let w2 = person(&m, "ann", "annpass12345");
    assert_eq!(w1.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine);
    assert_eq!(w2.workspace_locks().acquire(&m.work2, "ann", "s2", NOW), LockState::Mine);
    assert_eq!(w2.workspace_locks().live(&m.work, NOW + 1).expect("lock of work").session, "s1");
}

#[test]
fn the_lock_belongs_to_the_account_of_the_connection_not_to_a_name_the_screen_sends() {
    let m = machine("spoof");
    let w1 = person(&m, "ann", "annpass12345");
    assert_eq!(w1.workspace_locks().acquire(&m.work, "mallory", "s1", NOW), LockState::Mine);
    let live = w1.workspace_locks().live(&m.work, NOW + 1).expect("a live lock");
    assert_eq!(live.user, "ann", "the core took the user from the screen");
}

#[test]
fn nobody_signed_in_takes_no_lock() {
    let m = machine("nobody");
    let w = nobody(&m);
    assert_ne!(w.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine, "a lock was given to nobody");
    assert!(!lock_path(&m.work).exists(), "a lock file was written for nobody");
}

#[test]
fn a_folder_outside_the_write_scope_takes_no_lock() {
    let m = machine("scope");
    let ann = person(&m, "ann", "annpass12345");
    let bob = person(&m, "bob", "bobpass12345");
    assert_ne!(ann.workspace_locks().acquire(&m.data, "ann", "s1", NOW), LockState::Mine, "ann locked the core's data folder");
    assert!(!lock_path(&m.data).exists(), "a lock file was written in the core's data folder");
    assert_ne!(bob.workspace_locks().acquire(&m.work, "bob", "s2", NOW), LockState::Mine, "bob locked a folder he may not write");
    assert!(!lock_path(&m.work).exists(), "a lock file was written in a folder outside bob's scope");
}

#[test]
fn the_audit_names_the_account_and_never_a_folder_or_a_session() {
    let m = machine("audit");
    let ann = person(&m, "ann", "annpass12345");
    assert_eq!(ann.workspace_locks().acquire(&m.work, "ann", "session-secret-77", NOW), LockState::Mine);
    let lines = m.notes.lines();
    let text = lines.join("\n");
    assert!(lines.iter().any(|l| l.contains("workspace.lock") && l.contains("ann")), "no lock line for ann:\n{text}");
    assert!(!text.contains(&m.work.display().to_string()), "a folder reached the audit:\n{text}");
    assert!(!text.contains("session-secret-77"), "a session id reached the audit:\n{text}");
}

#[test]
fn a_lock_given_back_by_its_window_can_be_taken_by_another_window_at_once() {
    let m = machine("release");
    let w1 = person(&m, "ann", "annpass12345");
    let w2 = person(&m, "ann", "annpass12345");
    assert_eq!(w1.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine);
    assert!(matches!(w2.workspace_locks().acquire(&m.work, "ann", "s2", NOW + 1), LockState::Held(_)));
    // the window closes: the core removes the lock file it wrote (the screen program could not remove it)
    w1.workspace_locks().release(&m.work, "s1");
    assert!(!lock_path(&m.work).exists(), "the lock file of s1 is gone");
    assert_eq!(w2.workspace_locks().acquire(&m.work, "ann", "s2", NOW + 2), LockState::Mine);
    // a window gives back only its own lock
    w1.workspace_locks().release(&m.work, "s1");
    assert!(lock_path(&m.work).exists(), "s1 does not remove the lock of s2");
}

#[test]
fn the_locks_of_a_connection_that_ends_are_given_back_so_a_restart_does_not_leave_the_folder_held() {
    let m = machine("endconn");
    {
        let w1 = person(&m, "ann", "annpass12345");
        assert_eq!(w1.workspace_locks().acquire(&m.work, "ann", "s1", NOW), LockState::Mine);
        assert!(lock_path(&m.work).exists());
    } // the screen program goes away: its connection ends
    let w2 = person(&m, "ann", "annpass12345");
    let t0 = std::time::Instant::now();
    loop {
        if w2.workspace_locks().acquire(&m.work, "ann", "s2", NOW + 1) == LockState::Mine {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(5), "the lock of the ended connection was never given back"); // flaky-ok: a generous 5 s upper bound on a release that takes milliseconds
        std::thread::sleep(Duration::from_millis(50));
    }
}
