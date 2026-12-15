//! The Shared folders page over the real UI socket (F-SPLIT-10, KI-1089): the real shared-folder manager of the core (a real listener on loopback), the
//! real accounts (`ann` an administrator, `bob` a plain person, each on a connection of their own) and the real audit sink. A person makes, starts, reads
//! (with a plain HTTP request) and stops a share; the manager is built in the core from the account, so a plain person cannot share a folder outside
//! their home; a call naming another account is refused. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AuditApi, SharedFolderMgr};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::sharedfolder::Draft;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteShares, Rpc};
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
    ann: Person,
    bob: Person,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Person {
    rpc: Rpc,
    shares: Arc<RemoteShares>,
}

fn person(path: &std::path::Path, name: &str, pw: &str) -> Person {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let shares = RemoteShares::connect(&rpc, name).expect("the core serves shared folders");
    Person { rpc, shares }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-shares", tag);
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
    let ann = person(on.path(), "ann", "annpass12345");
    let bob = person(on.path(), "bob", "bobpass12345");
    Machine { notes, ann, bob, _on: on, dir: d }
}

fn draft(name: &str, folder: &str) -> Draft {
    Draft { name: name.into(), folder: folder.into(), bind: "127.0.0.1".into(), ..Default::default() }
}

/// A plain HTTP GET of an address like `http://127.0.0.1:4321/s/token/`.
fn get(url: &str) -> String {
    let rest = url.strip_prefix("http://").expect("an http address");
    let (host, path) = rest.split_once('/').map_or((rest, String::from("/")), |(h, p)| (h, format!("/{p}")));
    let mut c = std::net::TcpStream::connect(host).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(c, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = c.read_to_string(&mut out);
    out
}

#[test]
fn an_administrator_makes_starts_reads_and_stops_a_share_through_the_socket_and_the_core_audits_each_step() {
    let m = machine("admin");
    let folder = m.dir.join("pub");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "hello-share").unwrap();
    let id = m.ann.shares.create(&draft("pub", folder.to_str().unwrap())).unwrap();
    assert!(m.ann.shares.list().iter().any(|s| s.cfg.id == id && !s.running));
    m.ann.shares.start(&id).unwrap();
    let info = m.ann.shares.list().into_iter().find(|s| s.cfg.id == id).unwrap();
    assert!(info.running, "{info:?}");
    let url = info.urls.iter().find(|u| u.contains("127.0.0.1")).or(info.urls.first()).cloned().expect("a link");
    let page = get(&url);
    assert!(page.contains("a.txt"), "the share's page lists the file: {page}");
    assert!(get(&format!("{url}a.txt")).contains("hello-share"));
    m.ann.shares.stop(&id);
    assert!(m.ann.shares.list().iter().all(|s| !s.running));
    m.ann.shares.delete(&id).unwrap();
    let log = m.notes.everything();
    for call in ["create", "start", "stop", "delete"] {
        assert!(log.contains(&format!("shares.ui.{call} ann via the UI program")), "{call}: {log}");
    }
    assert!(!log.contains("hello-share"));
}

#[test]
fn a_plain_person_shares_only_their_own_home_and_cannot_act_for_another_account() {
    let m = machine("plain");
    let outside = m.dir.join("ann-private");
    std::fs::create_dir_all(&outside).unwrap();
    let e = m.bob.shares.create(&draft("loot", outside.to_str().unwrap())).unwrap_err();
    assert!(!e.is_empty(), "the manager's own refusal comes back in words");
    assert!(m.bob.shares.list().is_empty());
    assert!(m.notes.everything().contains("shares.ui.create bob via the UI program: new share \"loot\" refused"), "{}", m.notes.everything());
    // a call that names the administrator on the plain person's connection
    let e = m.bob.rpc.call::<Value>("ServicesHandle", 0, "core_shares", json!([])).and_then(|id| m.bob.rpc.call::<Value>("CoreShares", id.as_u64().unwrap(), "list", json!(["ann"]))).unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
}
