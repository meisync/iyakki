//! KI-4800: the core object the real UI socket serves must know the signed-in accounts' policies, so the kept app data, the window's folder and the
//! host files answer for a person who is signed in, and still refuse an account the core does not know. The core is built by
//! `iyakki_compose::rpc::served_core`, the same function the core program calls. Real accounts, real UI socket. Linux only (SO_PEERCRED).
//! WHAT/WHY/HOW TO REMOVE: tests `served_core`; delete both together.
#![cfg(target_os = "linux")]

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_compose::rpc::RpcRoots;
use iyakki_core_api::hostdoor::DoorReq;
use iyakki_core_api::HostFilesCore;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{remote_host_files, RemoteServicesHandle, Rpc};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct TestHost;
impl iyakki_core_api::HostApi for TestHost {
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
    sock: std::path::PathBuf,
    _on: UiServer,
    dir: std::path::PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-spol", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = iyakki_accounts::UsersRef::of_store(&Arc::new(std::sync::Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap())));
    users.lock().unwrap().create_first_admin("admin", "adminpass12345").unwrap();
    let roots = RpcRoots::new().with_users(users.clone()).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(TestHost)).with_core(iyakki_compose::rpc::served_core(svc, users));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), _on: on, dir: d }
}

fn signed_in(m: &Machine) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: serde_json::Value = rpc.call("AccountsApi", 0, "authenticate", serde_json::json!(["admin", "adminpass12345"])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

const UNKNOWN: &str = "does not know the account";

#[test]
fn a_signed_in_account_reads_its_kept_app_data_over_the_socket() {
    let m = machine("usage");
    let f = RemoteServicesHandle::new(signed_in(&m)).ui_facets();
    let files = f.files.as_ref().unwrap();
    let rows = files.app_data_usage("admin");
    assert!(rows.is_ok(), "the served core knows the signed-in account: {rows:?}");
    let view = files.app_data_view("admin", "pictures", 5);
    assert!(view.is_ok(), "{view:?}");
}

#[test]
fn a_signed_in_account_gets_the_window_folder_door_and_host_files_answer_it_by_name() {
    let m = machine("doors");
    let rpc = signed_in(&m);
    let f = RemoteServicesHandle::new(signed_in(&m)).ui_facets();
    let door = f.files.as_ref().unwrap().host_door("admin", "files", &DoorReq::Status);
    assert!(door.is_ok(), "{door:?}");
    let hf = remote_host_files(&rpc, 0);
    // the host folders may be off on this machine: the answer is then another word, never that the core does not know the account
    if let Err(e) = hf.listing("admin", "/host") {
        assert!(!e.contains(UNKNOWN), "{e}");
    }
}

#[test]
fn an_account_the_core_does_not_know_is_still_refused() {
    let m = machine("unknown");
    let rpc = signed_in(&m);
    let f = RemoteServicesHandle::new(signed_in(&m)).ui_facets();
    let files = f.files.as_ref().unwrap();
    assert!(files.app_data_usage("nobody").is_err());
    assert!(files.host_door("nobody", "files", &DoorReq::Status).is_err());
    assert!(remote_host_files(&rpc, 0).listing("nobody", "/host").is_err());
}
