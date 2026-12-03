//! Shared folders marked "keep running" start again at sign-in over the real UI socket (F-SDK-7493). The shell calls
//! `services.b0().shares_restore(admin, policy, user, audit)` at every sign-in; the program's proxy used to answer the trait default (nothing happens), so a
//! share kept running did not start again after the program restarted. A closure and a policy cannot cross the socket, so the proxy sends NO argument and the
//! core takes the account, the right and the audit sink from the connection itself. Real manager (a real listener on loopback), real accounts, real audit
//! sink. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AuditApi, ServicesHandle, SharedFolderMgr};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::sharedfolder::Draft;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteServicesHandle, RemoteShares, Rpc};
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
    fn path_buf(&self) -> std::path::PathBuf {
        std::path::PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<std::path::PathBuf, String> {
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

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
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
    sock: std::path::PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn signed_in(path: &std::path::Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-shrest", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

fn draft(name: &str, folder: &str, keep: bool) -> Draft {
    Draft { name: name.into(), folder: folder.into(), bind: "127.0.0.1".into(), keep_running: keep, ..Default::default() }
}

/// The program's call of the shell at sign-in: the proxy carries it, the arguments are the shell's and none of them reaches the core.
fn shell_restore(rpc: &Rpc, user: &str) {
    let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
    RemoteServicesHandle::new(rpc.clone()).b0().shares_restore(true, Role::Admin.template(), user, audit);
}

/// A share marked keep running that is not running runs after the shell's restore; one not marked stays stopped.
#[test]
fn a_share_marked_keep_running_starts_again_at_sign_in_and_one_not_marked_stays_stopped() {
    let m = machine("keep");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let shares = RemoteShares::connect(&ann, "ann").expect("the core serves shared folders");
    let folder = m.dir.join("pub");
    std::fs::create_dir_all(&folder).unwrap();
    let keep = shares.create(&draft("kept", folder.to_str().unwrap(), true)).unwrap();
    let plain = shares.create(&draft("plain", folder.to_str().unwrap(), false)).unwrap();
    assert!(shares.list().iter().all(|s| !s.running), "nothing runs after create");
    shell_restore(&ann, "ann");
    let now = shares.list();
    assert!(now.iter().any(|s| s.cfg.id == keep && s.running), "the kept share runs again: {now:?}");
    assert!(now.iter().any(|s| s.cfg.id == plain && !s.running), "the share not marked stays stopped: {now:?}");
    shares.stop(&keep);
    let log = m.notes.everything();
    assert!(log.contains("shares.restore ann via the UI program"), "no audit line of the restore:\n{log}");
    assert!(!log.contains("/pub"), "a folder reached the audit:\n{log}");
}

/// The account is the connection's, never the shell's word: another person's name in the call restores the connection's own shares only.
#[test]
fn the_account_is_the_connections_not_the_name_the_shell_sends() {
    let m = machine("who");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let ann_shares = RemoteShares::connect(&ann, "ann").unwrap();
    let folder = m.dir.join("pub");
    std::fs::create_dir_all(&folder).unwrap();
    let id = ann_shares.create(&draft("kept", folder.to_str().unwrap(), true)).unwrap();
    // bob's connection names ann: ann's share must not start
    shell_restore(&bob, "ann");
    assert!(ann_shares.list().iter().all(|s| !s.running), "bob started ann's share");
    shell_restore(&ann, "ann");
    assert!(ann_shares.list().iter().any(|s| s.cfg.id == id && s.running));
    ann_shares.stop(&id);
}

/// Nobody signed in: refused in words on the wire (the shell only calls it for a signed-in person).
#[test]
fn nobody_signed_in_is_refused_in_words() {
    let m = machine("nobody");
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let id = rpc.call::<u64>("ServicesHandle", 0, "b0", json!([])).unwrap();
    let e = rpc.call::<Value>("B0Services", id, "shares_restore", json!([])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
}
