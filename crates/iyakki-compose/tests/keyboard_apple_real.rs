//! The Apple keyboard keys over the UI socket (KI-1097 `keyboard_apple`). The real core services, the real audit sink and the real UI socket.
//! Rules checked: nobody needs to be signed in (the sign-in screen has the same keys), the screen names no folder and no settings (the call that names a
//! system folder is refused), the Touch Bar mode the screen names is kept only from 0 to 3, and a refused mode leaves the chosen one.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AgentFacetsB2, AuditApi};
use iyakki_shared::keyboard::KeyboardSettings;
use iyakki_compose::rpc::RpcRoots;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};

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

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    let d = iyakki_agent::testdir::short("iyakki-ka", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let roots = RpcRoots::new().with_audit(notes.clone()).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

/// A program connected to the core with nobody signed in (the sign-in screen).
fn nobody(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap()))
}

#[test]
fn the_background_sync_needs_nobody_signed_in_and_names_no_settings() {
    let m = machine("sync");
    let n = nobody(&m);
    // the program passes its own copy; the core takes its saved settings, and a machine without the Apple driver has nothing to write
    let done = n.keyboard_apple().apply_saved(&KeyboardSettings::default()).expect("the core answers the sync with nobody signed in");
    let _ = n.keyboard_apple().restore_saved_touchbar_mode(&KeyboardSettings::default());
    // nothing written means no audit line
    let audited = m.notes.0.lock().unwrap().iter().any(|(_, e, _)| e == "keyboard.apple");
    assert_eq!(audited, !done.is_empty(), "an audit line only when something was written");
}

#[test]
fn the_call_that_names_a_system_folder_is_refused() {
    let m = machine("folder");
    let n = nobody(&m);
    let why = n.keyboard_apple().apply_apple(std::path::Path::new("/tmp"), &KeyboardSettings::default()).unwrap_err();
    assert!(why.contains("does not name a system folder"), "{why}");
    assert_eq!(n.keyboard_apple().restore_touchbar_mode(std::path::Path::new("/tmp"), &KeyboardSettings::default()), 0);
    assert!(!n.keyboard_apple().apple_state(std::path::Path::new("/tmp")).driver);
}

#[test]
fn the_touch_bar_mode_is_kept_from_0_to_3_and_a_refused_mode_leaves_the_chosen_one() {
    // the override is one value for the whole process (the core's); this is the only test of this file that touches it
    let m = machine("mode");
    let n = nobody(&m);
    n.keyboard_apple().set_touchbar_override(Some(3));
    assert_eq!(iyakki_agent::keyboard::touchbar_override(), Some(3));
    n.keyboard_apple().set_touchbar_override(Some(9));
    assert_eq!(iyakki_agent::keyboard::touchbar_override(), Some(3), "a mode above 3 is refused and the chosen one stays");
    n.keyboard_apple().set_touchbar_override(Some(1));
    assert_eq!(iyakki_agent::keyboard::touchbar_override(), Some(1));
    n.keyboard_apple().set_touchbar_override(None);
    assert_eq!(iyakki_agent::keyboard::touchbar_override(), None, "none leaves the chosen mode");
}
