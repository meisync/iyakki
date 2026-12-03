//! The cluster registry of the clusters panel over the UI socket (KI-1097 `cluster_registry`). Real accounts, the real audit sink and the real UI
//! socket. Uncompiled when written.
//! Rules checked: the account and its role come from the connection (the name and role the screen sends are dropped), the screen's folders are
//! dropped, nobody signed in is refused or gets nothing, the summary and the look only cover clusters the account may see, and the audit holds the
//! account and the cluster id, never a path.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacetsB2, AuditApi};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::clusters::{ClusterEntry, Kind, Registry};
use iyakki_shared::wsexec::{FakeRunner, Runner};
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
    /// The core's own data folder, where the registries are kept.
    data: PathBuf,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn remote(id: &str, visible_to_users: bool) -> ClusterEntry {
    ClusterEntry { id: id.into(), name: id.into(), kind: Kind::Remote, kubeconfig: "/nonexistent/kubeconfig".into(), context: "ctx".into(), visible_to_users, ..ClusterEntry::default() }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-cr", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    // the same two remote clusters for both: one every user may see, one only an administrator may
    for who in ["ann", "bob"] {
        let mut r = Registry::default();
        r.clusters.push(remote(&format!("open-{tag}"), true));
        r.clusters.push(remote(&format!("hidden-{tag}"), false));
        r.save(&data, who).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, data, _on: on, dir: d }
}

fn person(m: &Machine, name: &str, pw: &str) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

fn quiet_runner() -> Arc<dyn Runner> {
    Arc::new(FakeRunner::new(&[]))
}

#[test]
fn an_administrator_switches_to_a_cluster_and_the_core_keeps_it() {
    let m = machine("admin");
    let ann = person(&m, "ann", "annpass12345");
    let e = ann.cluster_registry().switch(&m.dir, &m.dir, "ann", Role::Admin, "hidden-admin").unwrap();
    assert_eq!(e.id, "hidden-admin");
    assert_eq!(Registry::load(&m.data, "ann").active, "hidden-admin");
}

#[test]
fn the_role_the_screen_claims_is_not_used() {
    let m = machine("role");
    let bob = person(&m, "bob", "bobpass12345");
    // bob claims Admin for a cluster only an administrator may see
    let why = bob.cluster_registry().switch(&m.data, &m.data, "bob", Role::Admin, "hidden-role").unwrap_err();
    assert!(why.to_lowercase().contains("not available"), "{why}");
    assert_ne!(Registry::load(&m.data, "bob").active, "hidden-role");
    // the cluster bob may see works
    assert_eq!(bob.cluster_registry().switch(&m.data, &m.data, "bob", Role::Guest, "open-role").unwrap().id, "open-role");
}

#[test]
fn the_name_the_screen_sends_is_not_used() {
    let m = machine("name");
    let bob = person(&m, "bob", "bobpass12345");
    bob.cluster_registry().switch(&m.data, &m.data, "ann", Role::Admin, "open-name").unwrap();
    assert_eq!(Registry::load(&m.data, "bob").active, "open-name");
    assert_ne!(Registry::load(&m.data, "ann").active, "open-name", "the screen switched another account");
}

#[test]
fn the_folders_the_screen_sends_are_ignored() {
    let m = machine("folders");
    let fake = m.dir.join("screen-folder");
    std::fs::create_dir_all(&fake).unwrap();
    let ann = person(&m, "ann", "annpass12345");
    ann.cluster_registry().switch(&fake, &fake, "ann", Role::Admin, "open-folders").unwrap();
    assert_eq!(Registry::load(&m.data, "ann").active, "open-folders");
    assert!(!fake.read_dir().unwrap().any(|_| true), "something was written to the screen's folder");
}

#[test]
fn nobody_signed_in_cannot_switch() {
    let m = machine("nobody-switch");
    let why = nobody(&m).cluster_registry().switch(&m.data, &m.data, "ann", Role::Admin, "open-nobody-switch").unwrap_err();
    assert!(why.to_lowercase().contains("sign"), "{why}");
    assert_ne!(Registry::load(&m.data, "ann").active, "open-nobody-switch");
}

#[test]
fn the_audit_holds_the_account_and_the_cluster_id_only() {
    let m = machine("audit");
    let bob = person(&m, "bob", "bobpass12345");
    bob.cluster_registry().switch(&m.data, &m.data, "bob", Role::User, "open-audit").unwrap();
    let rows = m.notes.0.lock().unwrap();
    let row = rows.iter().find(|(_, e, _)| e.to_lowercase().contains("cluster")).expect("no audit line for the switch");
    let detail = row.2.to_lowercase();
    assert!(detail.contains("bob") && detail.contains("open-audit"), "{detail}");
    assert!(!detail.contains(&m.data.to_string_lossy().to_lowercase()), "a path is in the audit: {detail}");
}

#[test]
fn a_refused_switch_leaves_no_audit_line() {
    let m = machine("refused");
    let bob = person(&m, "bob", "bobpass12345");
    assert!(bob.cluster_registry().switch(&m.data, &m.data, "bob", Role::Admin, "hidden-refused").is_err());
    assert!(!m.notes.0.lock().unwrap().iter().any(|(_, e, _)| e.to_lowercase().contains("cluster")), "a refused switch was audited");
}

#[test]
fn the_summary_is_nothing_for_nobody_and_for_a_cluster_the_account_may_not_see() {
    let m = machine("summary");
    assert_eq!(nobody(&m).cluster_registry().gpu_summary("open-summary"), None);
    let bob = person(&m, "bob", "bobpass12345");
    assert_eq!(bob.cluster_registry().gpu_summary("hidden-summary"), None);
    assert_eq!(bob.cluster_registry().gpu_summary("no-such-cluster"), None);
    // nothing looked yet: a cluster bob may see has no summary either
    assert_eq!(bob.cluster_registry().gpu_summary("open-summary"), None);
}

#[test]
fn the_look_starts_nothing_for_nobody() {
    let m = machine("look-nobody");
    let entries = vec![remote("open-look-nobody", true)];
    assert_eq!(nobody(&m).cluster_registry().refresh_gpus(&quiet_runner(), &entries, false), 0);
}

#[test]
fn the_look_covers_only_clusters_the_account_may_see() {
    let m = machine("look-bob");
    let bob = person(&m, "bob", "bobpass12345");
    // the screen names a cluster bob may not see, and one the registry does not hold: neither is looked at
    let entries = vec![remote("hidden-look-bob", true), remote("not-in-the-registry", true)];
    assert_eq!(bob.cluster_registry().refresh_gpus(&quiet_runner(), &entries, false), 0);
}

#[test]
fn the_look_ignores_the_entries_the_screen_made_up() {
    let m = machine("look-made-up");
    let ann = person(&m, "ann", "annpass12345");
    // an entry of the screen's own with a kubeconfig the core never saw: only the registry's entry by that id may be looked at, and a made-up id none
    let made_up = ClusterEntry { id: "made-up-look".into(), kubeconfig: "/etc/shadow".into(), ..remote("made-up-look", true) };
    assert_eq!(ann.cluster_registry().refresh_gpus(&quiet_runner(), &[made_up], true), 0);
}

#[test]
fn the_look_for_an_account_that_may_see_the_cluster_starts_one_look() {
    let m = machine("look-ann");
    let ann = person(&m, "ann", "annpass12345");
    let entries = vec![remote("open-look-ann", true), ClusterEntry::local_primary()];
    // the local cluster is never asked; the remote one is looked at once
    assert_eq!(ann.cluster_registry().refresh_gpus(&quiet_runner(), &entries, false), 1);
}
