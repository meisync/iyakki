//! The machine check-up's inventory over the UI socket (KI-9172): the Check-up app of the UI program read the trait's quiet default (an empty machine) and said
//! "No network adapter is listed" and "No Bluetooth adapter is listed" on a computer with eth0 up and hci0. The reading is the core's; the screens the program
//! drives are passed along. Real accounts and the real UI socket, a made-up facet in the core.
//! Rules checked: the core reads, not the program; the screens are the program's; nobody signed in gets an empty machine and no tone; no audit line.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacets, AuditApi, CheckupFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_shared::checkup::{Adapter, Inventory, ScreenOut};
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
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct FakeCheckup;
impl CheckupFacet for FakeCheckup {
    fn inventory(&self, screens: Vec<ScreenOut>) -> Inventory {
        Inventory { ethernet: vec![Adapter { name: "eth0".into(), up: true }], route: true, bluetooth: 1, screens, ..Inventory::default() }
    }
    fn tone_wav(&self) -> Vec<u8> {
        b"RIFFtone".to_vec()
    }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-ck", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new()
        .with_audit(notes.clone())
        .with_accounts(accounts)
        .with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope))
        .with_host(Arc::new(Host))
        .with_checkup_read(Arc::new(FakeCheckup));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

fn ann(m: &Machine) -> RemoteAgentApi {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!(["ann", "annpass12345"])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    RemoteAgentApi::new(rpc)
}

fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

fn screen() -> ScreenOut {
    ScreenOut { name: "HDMI-A-2".into(), connected: true, current: Some((1920, 1080)) }
}

#[test]
fn the_program_reads_the_cores_adapters_and_keeps_its_own_screens() {
    let m = machine("adapters");
    let inv = ann(&m).b0().checkup().inventory(vec![screen()]);
    assert_eq!(inv.ethernet, vec![Adapter { name: "eth0".into(), up: true }], "the core's adapters did not arrive: {inv:?}");
    assert_eq!(inv.bluetooth, 1, "{inv:?}");
    assert_eq!(inv.screens, vec![screen()], "the program's screens are passed to the core and come back");
    assert_eq!(iyakki_shared::checkup::network(&inv).outcome, iyakki_shared::checkup::Outcome::Pass);
}

#[test]
fn the_speakers_tone_is_the_cores() {
    let m = machine("tone");
    assert_eq!(ann(&m).b0().checkup().tone_wav(), b"RIFFtone".to_vec());
}

#[test]
fn nobody_signed_in_gets_an_empty_machine_and_a_read_leaves_no_audit_line() {
    let m = machine("nobody");
    let inv = nobody(&m).b0().checkup().inventory(vec![screen()]);
    assert!(inv.ethernet.is_empty() && inv.bluetooth == 0, "{inv:?}");
    assert!(nobody(&m).b0().checkup().tone_wav().is_empty());
    ann(&m).b0().checkup().inventory(vec![]);
    assert!(!m.notes.0.lock().unwrap().iter().any(|(_, e, _)| e.to_lowercase().contains("checkup")), "a read was audited");
}
