//! KI-49901 / KI-13101: the cores of the split image must carry the media player. The UI program's SAMPLE Media pane reads `media()` of the core the
//! UI socket serves (`rpc::served_core_audited`), and the assistant of the Chat app runs its tools (`embedded_media_set`) against the core of
//! `embedded_assistant_core`. Both answered `this core has no media player`. They must hold ONE player of the installation, so that a switch-off made
//! by chat stops what an app opened and the count of open players is the same from both sides.
//! Real accounts, real services in a private temp folder; no sound card is needed (nothing is played).
//! WHAT/WHY/HOW TO REMOVE: tests the media wiring of `iyakki-compose`; delete together with `AgentCore::with_shared_media`.
#![cfg(unix)]

use std::sync::{Arc, Mutex};

use iyakki_core_api::Core;

struct Host;
impl iyakki_agent::HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

struct Lines(Arc<Mutex<Vec<String>>>);
impl iyakki_core_api::AuditSink for Lines {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
}

struct World {
    dir: std::path::PathBuf,
    served: Arc<dyn Core>,
    assistant: Arc<iyakki_agent::corehandle::AgentCore>,
    lines: Arc<Mutex<Vec<String>>>,
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The two cores the core program builds for the UI socket (`rpc_factory` and the assistant facet in `iyakki-core/src/main.rs`), over one environment.
fn world(tag: &str) -> World {
    use iyakki_shell::shell::{ShellEnv, ShellPaths};
    let d = iyakki_agent::testdir::short("iyakki-mediaf", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("data")).unwrap();
    iyakki_compose::wire();
    let paths = ShellPaths { users: d.join("users.json").display().to_string(), audit: d.join("audit.log").display().to_string(), ai_conf: d.join("ai.conf").display().to_string(), data: d.join("data").display().to_string(), hwcheck: false, headless: true };
    let env: ShellEnv = ShellEnv::from_paths(&paths, Arc::new(Host)).expect("the environment");
    env.store.lock().unwrap().create_first_admin("admin", "test-password-1").unwrap();
    let accounts = env.store.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| accounts.lock().ok().and_then(|s| s.get(u).map(|r| r.policy())));
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let served = iyakki_compose::rpc::served_core_audited(iyakki_compose::real_services(&env.services), env.store.clone(), Arc::new(Lines(lines.clone())));
    let (assistant, _host) = iyakki_compose::embedded_assistant_core(&env, policy_of, Arc::new(Lines(lines.clone())));
    World { dir: d, served, assistant, lines }
}

#[test]
fn the_core_the_ui_socket_serves_has_the_media_player_and_keeps_the_persons_switch() {
    let w = world("served");
    let m = w.served.media();
    assert!(m.enabled("admin"), "embedded players start on for a person");
    assert_eq!(m.set_enabled("admin", false), Ok(()), "the served core must carry the media player (KI-13101)");
    assert!(!m.enabled("admin"));
    assert_eq!(m.set_enabled("admin", true), Ok(()));
    assert!(m.enabled("admin"));
    let lines = w.lines.lock().unwrap().clone();
    assert!(lines.iter().any(|l| l == "admin media.switch off") && lines.iter().any(|l| l == "admin media.switch on"), "each switch is one audit line: {lines:?}");
}

#[test]
fn the_assistants_core_has_the_media_player_so_the_chat_tool_can_switch_it() {
    let w = world("assist");
    let core: &dyn Core = &*w.assistant;
    assert_eq!(core.media().set_enabled("admin", false), Ok(()), "the assistant's core must carry the media player (KI-49901)");
    assert!(!core.media().enabled("admin"));
    assert_eq!(core.media().set_enabled("admin", true), Ok(()));
}

#[test]
fn both_cores_hold_the_one_player_of_the_installation() {
    let w = world("one");
    let core: &dyn Core = &*w.assistant;
    assert_eq!(core.media().set_enabled("admin", true), Ok(()), "no player in the assistant's core");
    assert_eq!(w.served.media().set_enabled("admin", true), Ok(()), "no player in the served core");
    assert!(std::ptr::addr_eq(core.media(), w.served.media()), "the chat tool and the app's pane must reach the same player, or a switch-off by chat would not stop what an app opened");
}
