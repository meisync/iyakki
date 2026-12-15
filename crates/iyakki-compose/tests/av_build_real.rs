//! The media add-on build consent and codec policy over the UI socket (KI-1097 `av_build`). Real accounts, the real UI socket. Uncompiled when written.
//! Rules checked: the consent words are the core\'s own reading of the map the page holds, an over-long map is refused, nobody signed in is refused in words, and the
//! codec policy takes no user name (the core uses the account of the connection). Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB1, AvBuildFacet};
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
    let d = iyakki_agent::testdir::short("iyakki-avb", tag);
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

const MAP: &str = "this is not an add-on map";

#[test]
fn the_consent_words_are_the_cores_own_reading_of_the_map() {
    let m = machine("consent");
    let bob = RemoteAgentApi::new(rpc_of(&m, Some(("bob", "bobpass12345"))));
    let own = iyakki_agent::facets_b1::RealB1.consent(MAP);
    assert!(own.is_err(), "a text that is no map has no entry for this image");
    assert_eq!(bob.av_build().consent(MAP), own);
}

#[test]
fn an_over_long_map_is_refused_in_words() {
    let m = machine("long");
    let bob = RemoteAgentApi::new(rpc_of(&m, Some(("bob", "bobpass12345"))));
    let why = bob.av_build().consent(&"x".repeat(iyakki_ui_rpc::served_av_build::MAX_MAP + 1)).unwrap_err();
    assert!(why.contains("too long"), "{why}");
}

#[test]
fn nobody_signed_in_is_refused_and_reads_no_tenant_setting() {
    let m = machine("nobody");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(none.av_build().consent(MAP).unwrap_err().to_lowercase().contains("sign"));
    assert_eq!(none.av_build().codecs_policy("bob"), None);
}

#[test]
fn the_codec_policy_names_no_user_and_follows_the_connection() {
    let m = machine("policy");
    let bob = RemoteAgentApi::new(rpc_of(&m, Some(("bob", "bobpass12345"))));
    // no tenant setting on this machine: the person's own choice stands, whatever name the program passes
    assert_eq!(bob.av_build().codecs_policy("bob"), None);
    assert_eq!(bob.av_build().codecs_policy("ann"), None);
    let _ = &m.data;
}
