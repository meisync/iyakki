//! Where Lemonade runs its models, over the UI socket (KI-1097 `lemonade_compute`). Real accounts, the real audit sink and the real UI socket.
//! Uncompiled when written.
//! Rules checked: the choice is the core's own (the folder the screen passes is dropped), nobody signed in gets the default and the core's file
//! is not read for them, any signed-in account may read it, and a read leaves no audit line.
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
use iyakki_shared::gpu_steps::Compute;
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
    /// The core's own data folder, where its choice is kept.
    data: PathBuf,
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
    let d = iyakki_agent::testdir::short("iyakki-lc", tag);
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

#[test]
fn with_nothing_chosen_a_signed_in_person_gets_the_gpu() {
    let m = machine("default");
    let ann = person(&m, "ann", "annpass12345");
    assert_eq!(ann.lemonade_compute().lemonade_compute(&m.data), Compute::Gpu);
}

#[test]
fn the_choice_kept_by_the_core_is_what_any_signed_in_person_reads() {
    let m = machine("chosen");
    iyakki_agent::gpu_steps::set_lemonade_compute(&m.data, Compute::Cpu).unwrap();
    for (n, p) in [("ann", "annpass12345"), ("bob", "bobpass12345")] {
        let w = person(&m, n, p);
        assert_eq!(w.lemonade_compute().lemonade_compute(&m.data), Compute::Cpu, "{n} did not read the core's choice");
    }
}

#[test]
fn the_folder_the_screen_passes_is_ignored() {
    let m = machine("folder");
    // a folder of the screen's own that says cpu: the core still answers from its own choice (the gpu)
    let fake = m.dir.join("fake-data");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::write(fake.join("lemonade-compute"), "cpu\n").unwrap();
    let ann = person(&m, "ann", "annpass12345");
    assert_eq!(ann.lemonade_compute().lemonade_compute(&fake), Compute::Gpu, "the screen's folder decided");
}

#[test]
fn nobody_signed_in_gets_the_default_even_when_the_core_chose_the_cpu() {
    let m = machine("nobody");
    iyakki_agent::gpu_steps::set_lemonade_compute(&m.data, Compute::Cpu).unwrap();
    assert_eq!(nobody(&m).lemonade_compute().lemonade_compute(&m.data), Compute::Gpu, "the core's choice was read for nobody");
}

#[test]
fn a_read_leaves_no_audit_line() {
    let m = machine("audit");
    let ann = person(&m, "ann", "annpass12345");
    ann.lemonade_compute().lemonade_compute(&m.data);
    assert!(!m.notes.0.lock().unwrap().iter().any(|(_, e, _)| e.to_lowercase().contains("lemonade")), "a read was audited");
}
