//! The AI hardware profile over the UI socket (KI-1097 `ai_profile`). Real accounts, the real UI socket. Uncompiled when written.
//! Rules checked: nobody signed in is refused in words (the summary line says why), the profile the program reads equals the core's own,
//! the folder the screen passes is dropped, and a bad item id is refused.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB1, AiMachine, AiProfileFacet};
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
    let d = iyakki_agent::testdir::short("iyakki-ap", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
    }
    svc.on_login("bob", "bobpass12345", false);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

#[test]
fn a_person_reads_the_profile_the_core_holds() {
    let m = machine("read");
    let bob = RemoteAgentApi::new(rpc_of(&m, Some(("bob", "bobpass12345"))));
    let seen = bob.ai_profile().this_machine();
    let own = iyakki_agent::facets_b1::RealB1.this_machine();
    assert_eq!(seen.summary(), own.summary());
    assert_eq!(seen.capable(), own.capable());
    assert_eq!(seen.unknown(), own.unknown());
    assert_eq!(bob.ai_profile().local_capable(), iyakki_agent::facets_b1::RealB1.local_capable());
}

#[test]
fn the_folder_the_screen_passes_is_dropped() {
    let m = machine("folder");
    let bob = RemoteAgentApi::new(rpc_of(&m, Some(("bob", "bobpass12345"))));
    let a = bob.ai_profile().machine(std::path::Path::new("/nonexistent/elsewhere"));
    let b = bob.ai_profile().machine(std::path::Path::new("/"));
    assert_eq!(a.summary(), b.summary());
}

#[test]
fn nobody_signed_in_is_refused_in_words() {
    let m = machine("nobody");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let seen = none.ai_profile().this_machine();
    assert!(!seen.summary().is_empty(), "the reason is the summary line, never an empty page");
    assert!(seen.unknown(), "nothing is claimed about the hardware");
    assert!(!none.ai_profile().local_capable());
}

#[test]
fn a_bad_item_id_is_refused_by_the_core() {
    let m = machine("badid");
    let rpc = rpc_of(&m, Some(("bob", "bobpass12345")));
    let obj: u64 = rpc.call("ServicesHandle", 0, "core_ai_profile", json!([])).unwrap();
    let r: Result<Value, String> = rpc.call("CoreAiProfile", obj, "visibility", json!(["../etc", false]));
    assert!(r.is_err(), "{r:?}");
    let ok: Result<Value, String> = rpc.call("CoreAiProfile", obj, "visibility", json!(["ollama", false]));
    assert!(ok.is_ok(), "{ok:?}");
}
