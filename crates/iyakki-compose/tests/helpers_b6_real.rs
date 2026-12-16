//! The plain helpers of the access, download-list, add-on plan and router pages over the UI socket (KI-1097 `helpers_b6`). Real accounts, the real UI
//! socket. Uncompiled when written.
//! Rules checked: administrators only for the access calls and the check start, a plain account and nobody signed in refused, the folders the screen passes
//! are dropped, bad words are refused, the plan is the core's own and the zone is the core's reading.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB6, HelpersB6};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::providers::ProviderCfg;
use iyakki_shared::router_registry::Zone;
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
    let d = iyakki_agent::testdir::short("iyakki-hb6", tag);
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

fn cfg(v: Value) -> ProviderCfg {
    serde_json::from_value(v).unwrap()
}

#[test]
fn an_administrator_reaches_the_cores_own_access_book() {
    let m = machine("admin");
    let a = ann(&m);
    // the core has no such installation: its own sentence comes back, not a refusal of the person
    let r = a.helpers_b6().access_revoke(Path::new("/nonexistent/elsewhere"), "no.such.app", "net");
    assert_eq!(r, iyakki_agent::facets_b6::RealHelpersB6.access_revoke(&m.data, "no.such.app", "net"));
    let l = a.helpers_b6().access_limit(Path::new("/nonexistent/elsewhere"), "no.such.app", "net", Some(2));
    assert_eq!(l, iyakki_agent::facets_b6::RealHelpersB6.access_limit(&m.data, "no.such.app", "net", Some(2)));
}

#[test]
fn a_plain_account_is_refused_the_access_calls() {
    let m = machine("plain");
    let b = bob(&m);
    let r = b.helpers_b6().access_revoke(&m.data, "no.such.app", "net");
    assert!(r.as_ref().is_err_and(|e| e != "no such installation"), "{r:?}");
    let l = b.helpers_b6().access_limit(&m.data, "no.such.app", "net", None);
    assert!(l.as_ref().is_err_and(|e| e != "no such installation"), "{l:?}");
}

#[test]
fn nobody_signed_in_is_refused_and_the_quiet_answers_are_given() {
    let m = machine("nobody");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    assert!(none.helpers_b6().access_revoke(&m.data, "a", "b").is_err());
    assert!(!none.helpers_b6().dl_fetch_start(&m.data, true));
    assert!(none.helpers_b6().dl_fetch_take_audit().is_empty());
    assert!(!none.helpers_b6().avaddon_plan(&m.data).has_source);
    assert_eq!(none.helpers_b6().router_zone(&cfg(json!({"id": "p", "kind": "ollama"}))), Zone::Internet);
}

#[test]
fn a_bad_word_is_refused_in_words() {
    let m = machine("words");
    let a = ann(&m);
    for (inst, cap) in [("../etc", "net"), ("app", "a b"), ("", "net"), ("app", "")] {
        let r = a.helpers_b6().access_revoke(&m.data, inst, cap);
        assert!(r.as_ref().is_err_and(|e| e.contains("not a name")), "{inst:?} {cap:?}: {r:?}");
    }
    let l = a.helpers_b6().access_limit(&m.data, "app", "net", Some(0));
    assert!(l.is_err(), "{l:?}");
}

#[test]
fn the_plan_is_the_cores_own() {
    let m = machine("plan");
    let own = iyakki_agent::facets_b6::RealHelpersB6.avaddon_plan(&m.data);
    let got = bob(&m).helpers_b6().avaddon_plan(Path::new("/nonexistent/elsewhere"));
    assert_eq!(got.has_source, own.has_source);
    assert_eq!(got.review, own.review);
}

#[test]
fn the_check_status_is_the_cores_and_the_folder_is_dropped() {
    let m = machine("status");
    let got = bob(&m).helpers_b6().dl_fetch_status(Path::new("/nonexistent/elsewhere"));
    // a fresh core has made no check; the screen's folder, which does not exist, did not matter
    assert!(!got.running && got.at.is_none(), "{got:?}");
}

#[test]
fn a_plain_account_does_not_empty_the_audit_lines_nor_start_the_check() {
    let m = machine("audit");
    let b = bob(&m);
    assert!(!b.helpers_b6().dl_fetch_start(&m.data, true));
    assert!(b.helpers_b6().dl_fetch_take_audit().is_empty());
}

#[test]
fn the_zone_is_the_cores_reading_of_the_address() {
    let m = machine("zone");
    let b = bob(&m);
    let h = b.helpers_b6();
    assert_eq!(h.router_zone(&cfg(json!({"id": "here", "kind": "ollama"}))), Zone::Computer);
    assert_eq!(h.router_zone(&cfg(json!({"id": "lan", "kind": "compat", "base_url": "http://192.168.1.20:8080/v1"}))), Zone::Network);
    assert_eq!(h.router_zone(&cfg(json!({"id": "far", "kind": "compat", "base_url": "https://models.example.org/v1"}))), Zone::Internet);
    // the key reference is not sent
    let with_key = cfg(json!({"id": "here", "kind": "ollama", "key_ref": "vault:secret-name"}));
    assert_eq!(h.router_zone(&with_key), Zone::Computer);
}

/// KI-22003: the cloud kit's plan and preview are the core's own over the socket (Linux only; run on a Linux host).
#[test]
fn the_cloud_kit_preview_is_the_cores_own_not_the_quiet_default() {
    use iyakki_shared::cloudlaunch::{ClusterRef, ImageStep, LaunchSpec, VaultPlan};
    let m = machine("cloudkit");
    let l = LaunchSpec {
        tenant: "acme".into(),
        image: String::new(),
        vault: VaultPlan::None,
        routes: Default::default(),
        step: ImageStep::Existing,
        cluster: ClusterRef { name: "local k3s".into(), looks_like_production: false, read_only: None, changes_allowed: true },
    };
    let want_plan = iyakki_agent::facets_b6::RealHelpersB6.deploy_kit().cloud_plan(&l);
    let want_text = iyakki_agent::facets_b6::RealHelpersB6.deploy_kit().cloud_preview(&l, &want_plan);
    for who in [ann(&m), bob(&m)] {
        let kit = who.helpers_b6().deploy_kit();
        let plan = kit.cloud_plan(&l);
        assert_eq!(plan, want_plan);
        let text = kit.cloud_preview(&l, &plan);
        assert_eq!(text, want_text);
        assert!(!text.contains("this core does not serve this call"), "{text}");
        assert!(!kit.cloud_default_image().is_empty());
    }
    // nobody signed in: refused in words, not the plan
    let anon = RemoteAgentApi::new(rpc_of(&m, None));
    let plan = anon.helpers_b6().deploy_kit().cloud_plan(&l);
    assert!(!plan.blockers.is_empty());
}
