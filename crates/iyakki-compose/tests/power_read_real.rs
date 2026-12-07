//! What the kernel offers about power, over the UI socket (KI-4027, KI-3974): Settings > Power of the UI program read the trait's quiet default and said
//! "Power profile: not available" and "Sleep: not available" on a computer whose kernel offers governors and sleep states. Real accounts and the real UI
//! socket over a made-up `/sys` tree: with governors and states, without them, and partly.
//! Rules checked: the core reads its own tree (the folder the screen passes is dropped), nobody signed in gets nothing offered, no audit line.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AgentFacetsS6B, AuditApi, HostProbeFacet, PowerReadFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::power::PowerEnv;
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

/// A made-up `/sys`: `governors` is what cpufreq offers (none: no cpufreq folder), `states` is `/sys/power/state` (none: no file).
fn sys(d: &std::path::Path, governors: Option<(&str, &str)>, states: Option<&str>) -> PathBuf {
    let root = d.join("sys");
    if let Some((avail, cur)) = governors {
        let p = root.join("devices/system/cpu/cpufreq/policy0");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("scaling_available_governors"), format!("{avail}\n")).unwrap();
        std::fs::write(p.join("scaling_governor"), format!("{cur}\n")).unwrap();
    }
    if let Some(s) = states {
        std::fs::create_dir_all(root.join("power")).unwrap();
        std::fs::write(root.join("power/state"), format!("{s}\n")).unwrap();
    }
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn machine(tag: &str, governors: Option<(&str, &str)>, states: Option<&str>) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-pw", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let tree = sys(&d, governors, states);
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
        .with_power_read(Arc::new(iyakki_agent::facets_b2::RealPowerRead::at(tree)));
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

/// What the program's page passes: its own `/sys`, which the core must not use.
fn screens_env() -> PowerEnv {
    PowerEnv::at("/nonexistent-the-screens-own-sys")
}

#[test]
fn governors_and_sleep_states_in_the_core_sys_are_what_the_program_reads() {
    let m = machine("both", Some(("performance powersave", "performance")), Some("freeze mem disk"));
    let w = ann(&m);
    let caps = w.host_probe().power_caps(&screens_env());
    assert!(caps.profiles, "cpufreq offers governors: {caps:?}");
    assert!(caps.sleep, "/sys/power/state lists freeze mem disk: {caps:?}");
    let limits = iyakki_shared::power::limits(&caps);
    assert!(!limits.iter().any(|l| l.contains("not available")), "nothing is said to be unavailable: {limits:?}");
    assert_eq!(w.host_probe().power_current(&screens_env()), Some(iyakki_shared::power::Profile::Performance));
}

#[test]
fn without_governors_or_states_the_page_says_so_in_words() {
    let m = machine("none", None, None);
    let caps = ann(&m).host_probe().power_caps(&screens_env());
    assert!(!caps.profiles && !caps.sleep, "{caps:?}");
    let limits = iyakki_shared::power::limits(&caps);
    assert!(limits.iter().any(|l| l.starts_with("Power profile: not available")) && limits.iter().any(|l| l.starts_with("Sleep: not available")), "{limits:?}");
}

#[test]
fn partly_offered_says_only_what_is_missing() {
    let m = machine("partly", Some(("performance powersave", "powersave")), Some("disk"));
    let w = ann(&m);
    let caps = w.host_probe().power_caps(&screens_env());
    assert!(caps.profiles, "governors are there: {caps:?}");
    assert!(!caps.sleep, "only `disk` is listed and the core never uses it: {caps:?}");
    let limits = iyakki_shared::power::limits(&caps);
    assert!(!limits.iter().any(|l| l.starts_with("Power profile")) && limits.iter().any(|l| l.starts_with("Sleep: not available")), "{limits:?}");
    assert_eq!(w.host_probe().power_current(&screens_env()), Some(iyakki_shared::power::Profile::Balanced), "powersave without an energy preference reads as the balanced card");
}

#[test]
fn the_folder_the_screen_names_is_ignored() {
    let m = machine("folder", Some(("performance", "performance")), Some("mem"));
    let fake = m.dir.join("screens-sys");
    std::fs::create_dir_all(fake.join("power")).unwrap();
    std::fs::write(fake.join("power/state"), "").unwrap();
    let caps = ann(&m).host_probe().power_caps(&PowerEnv::at(&fake));
    assert!(caps.sleep && caps.profiles, "the screen's folder decided: {caps:?}");
}

#[test]
fn nobody_signed_in_gets_nothing_offered_and_a_read_leaves_no_audit_line() {
    let m = machine("nobody", Some(("performance", "performance")), Some("mem"));
    assert_eq!(nobody(&m).host_probe().power_caps(&screens_env()), iyakki_shared::power::Caps::default());
    ann(&m).host_probe().power_caps(&screens_env());
    assert!(!m.notes.0.lock().unwrap().iter().any(|(_, e, _)| e.to_lowercase().contains("power")), "a read was audited");
}
