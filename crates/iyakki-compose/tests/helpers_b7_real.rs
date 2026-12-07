//! The reading-aloud helpers of the voice, story and lesson pages over the UI socket (KI-1097 `helpers_b7`). Real accounts, the real UI socket.
//! NOT RUN when written (written on a Mac, which cannot run it, and not yet compiled in this form): treat every line as unproven until a Linux run.
//! Rules checked: nobody signed in gets the trait defaults, the status is worked out with the core's own saved voice settings and its own PATH (the path
//! and settings the screen passes are dropped), the right to use voice is the account's policy, the screen's own state (kind of screen and whether it can
//! speak) is honoured, the one-click engines come from the core's own providers, and the three audio methods stay quiet in the program.
//! Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AccountsApi, AgentFacetsB7, HelpersB7};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::hostvoice::{Front, HostVoice};
use iyakki_shared::story::{Sink, TtsStatus};
use iyakki_shared::voice::{SpeechEngine, VoiceSettings};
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
    svc: Arc<Services>,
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
    let d = iyakki_agent::testdir::short("iyakki-hb7", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        u.add_local("gus", "guspass12345", Role::Guest).unwrap();
    }
    svc.on_login("ann", "annpass12345", false);
    svc.on_login("bob", "bobpass12345", false);
    svc.on_login("gus", "guspass12345", false);
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), svc, _on: on, dir: d }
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

fn gus(m: &Machine) -> RemoteAgentApi {
    RemoteAgentApi::new(rpc_of(m, Some(("gus", "guspass12345"))))
}

fn real() -> iyakki_agent::facets_b7::RealHelpersB7 {
    iyakki_agent::facets_b7::RealHelpersB7
}

/// The core's saved voice settings: a local command as the engine and `play` as the play command.
fn save_voice(m: &Machine, play: &str) {
    let play = play.to_string();
    m.svc.settings.lock().unwrap().update(move |s| {
        s.voice.tts = Some(SpeechEngine::Command { command: "cat > {out}".into() });
        s.voice.play_cmd = play;
    }).unwrap();
}

/// What the screen holds as its own copy: it must make no difference.
fn screens_copy() -> VoiceSettings {
    let mut v = VoiceSettings::default();
    v.tts = Some(SpeechEngine::Browser);
    v.play_cmd = "no-such-player-on-the-screen".into();
    v
}

#[test]
fn nobody_signed_in_gets_the_trait_defaults() {
    let m = machine("nobody");
    let none = RemoteAgentApi::new(rpc_of(&m, None));
    let h = none.helpers_b7();
    assert_eq!(h.tts_status(&VoiceSettings::default(), true, "", &HostVoice::new(), None), TtsStatus::NoEngine);
    assert!(h.tts_status_text(&TtsStatus::NoEngine).is_empty());
    assert!(h.quick_engines(&[], "", &[]).is_empty());
}

#[test]
fn the_status_uses_the_cores_saved_settings_and_not_the_screens_copy_or_path() {
    let m = machine("saved");
    save_voice(&m, "sh");
    let a = ann(&m);
    // the screen's copy says "browser voice" and a player that does not exist, and passes a PATH with nothing in it: none of it is used
    let got = a.helpers_b7().tts_status(&screens_copy(), true, "/nonexistent", &HostVoice::new(), None);
    let want = real().tts_status(&m.svc.voice_settings(), true, &std::env::var("PATH").unwrap_or_default(), &HostVoice::new(), None);
    assert_eq!(got, want);
    assert!(matches!(got, TtsStatus::Ready { .. }), "{got:?}");
}

#[test]
fn a_missing_player_is_named_by_the_core() {
    let m = machine("noplayer");
    save_voice(&m, "no-such-player-zz");
    let got = ann(&m).helpers_b7().tts_status(&VoiceSettings::default(), true, "", &HostVoice::new(), None);
    assert_eq!(got, TtsStatus::NoPlayer("no-such-player-zz".into()));
}

#[test]
fn the_right_to_use_voice_is_the_accounts_not_the_screens_word() {
    let m = machine("allowed");
    save_voice(&m, "sh");
    // a guest has no voice in the default policy; the screen says "allowed" and the core does not believe it
    let got = gus(&m).helpers_b7().tts_status(&VoiceSettings::default(), true, "", &HostVoice::new(), None);
    assert_eq!(got, TtsStatus::NotAllowed);
    // the administrator is allowed whatever the screen says
    let a = ann(&m);
    assert!(matches!(a.helpers_b7().tts_status(&VoiceSettings::default(), false, "", &HostVoice::new(), None), TtsStatus::Ready { .. }));
}

#[test]
fn the_screens_own_state_is_honoured_for_the_browser_voice() {
    let m = machine("browser");
    m.svc.settings.lock().unwrap().update(|s| s.voice.tts = Some(SpeechEngine::Browser)).unwrap();
    let a = ann(&m);
    let console = HostVoice::in_state(Front::Console, iyakki_shared::hostvoice::Support::Unknown);
    assert!(matches!(a.helpers_b7().tts_status(&VoiceSettings::default(), true, "", &console, None), TtsStatus::BrowserUnavailable(_)));
    let speaking = HostVoice::in_state(Front::Browser, iyakki_shared::hostvoice::Support::Yes);
    assert!(matches!(a.helpers_b7().tts_status(&VoiceSettings::default(), true, "", &speaking, None), TtsStatus::Ready { .. }));
    let silent = HostVoice::in_state(Front::Window, iyakki_shared::hostvoice::Support::No("no speech in this window".into()));
    assert_eq!(a.helpers_b7().tts_status(&VoiceSettings::default(), true, "", &silent, None), TtsStatus::BrowserUnavailable("no speech in this window".into()));
}

#[test]
fn the_words_of_a_status_are_the_cores_own() {
    let m = machine("words");
    let b = ann(&m);
    let h = b.helpers_b7();
    for s in [TtsStatus::Ready { engine: "espeak-ng".into() }, TtsStatus::NoEngine, TtsStatus::NotAllowed, TtsStatus::NoPlayer("aplay".into()), TtsStatus::BrowserChecking, TtsStatus::HostUnavailable("gone".into())] {
        assert_eq!(h.tts_status_text(&s), real().tts_status_text(&s), "{s:?}");
    }
    // an over-long text is refused by the core; a direct call shows the sentence
    let rpc = rpc_of(&m, Some(("ann", "annpass12345")));
    let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b7", json!([])).unwrap();
    let r = rpc.call::<String>("CoreHelpersB7", obj, "tts_status_text", json!(["host_unavailable", "x".repeat(5000)]));
    assert!(r.as_ref().is_err_and(|e| e.contains("longer")), "{r:?}");
}

#[test]
fn the_one_click_engines_come_from_the_cores_own_providers() {
    let m = machine("quick");
    let a = ann(&m);
    let providers = m.svc.settings.lock().unwrap().get().providers.clone();
    let want: Vec<(String, SpeechEngine)> = real().quick_engines(&providers, &std::env::var("PATH").unwrap_or_default(), &[m.svc.dir().join("voices")]).into_iter().map(|q| (q.label, q.engine)).collect();
    // the list the screen passes is dropped (an empty one, a path and a folder it names)
    let got: Vec<(String, SpeechEngine)> = a.helpers_b7().quick_engines(&[], "/nonexistent", &[PathBuf::from("/nonexistent")]).into_iter().map(|q| (q.label, q.engine)).collect();
    assert_eq!(got, want);
}

#[test]
fn the_three_audio_methods_stay_quiet_in_the_program() {
    let m = machine("quiet");
    let a = ann(&m);
    let h = a.helpers_b7();
    assert!(h.system_recorders().is_none());
    assert!(h.system_players().is_none());
    // the default sink refuses to play: the screen cannot get the core to run a program it names
    assert!(h.command_sink("touch /should-never-exist").play(b"RIFF").is_err());
}
