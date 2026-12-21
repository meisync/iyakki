//! The agent facets the UI program had at the quiet default, served over the real UI socket (KI-1097): the Store's hardware firmware card, the
//! shell's GPU page and the sound probe of the Sound and Devices pages. Each is one core object (`CoreHwFirmware`, `CoreGpuPage`, `CoreSoundProbe`);
//! the program's end is the `Remote*` client, the core's end the real facet of the composition root. Here the real accounts (`ann` an administrator,
//! `bob` a plain person), the real audit sink and the real facets run over a unix socket, as the screen's connection does.
//!
//! What is checked, per facet: nobody signed in is refused; a plain person may read but not change; an administrator reaches the facet; the screen's
//! words are judged by the core (a path or an unknown licence group is refused in words); the audit line names the account and the action only.
//! Nothing here installs firmware or changes the sound route: the facets' writes are refused before they run, or find nothing to do on this machine.
//! Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AuditApi, GpuPageFacet, HwFirmwareFacet, SoundProbeFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shared::gpu::Report;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteGpuPage, RemoteHwFirmware, RemoteSoundProbe, Rpc};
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
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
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
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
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
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The machine the screen talks to: the real services and facets, the real accounts (`ann` administrator, `bob` plain).
fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-facets", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new()
        .with_audit(notes.clone())
        .with_accounts(accounts)
        .with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope))
        .with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Machine { notes, sock, _on: on, dir: d }
}

/// A connection signed in as `name` (the sign-in the page does).
fn signed_in(path: &std::path::Path, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(20)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

/// A connection that never signed in.
fn nobody(path: &std::path::Path) -> Rpc {
    Rpc::new(Connection::unix(path, Duration::from_secs(20)).unwrap())
}

const ADMIN_ONLY: &str = "Only an administrator";

// ---------------------------------------------------------------------------------------------------------------- hardware firmware

#[test]
fn hw_firmware_reads_need_a_signed_in_person_and_the_licence_is_an_administrators_word_only() {
    let m = machine("hw");
    // nobody signed in: the object exists (the root answers), every call is refused in words
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_hw_firmware", json!([])).unwrap();
    let e = anon.call::<bool>("CoreHwFirmware", anon_obj, "plan_is_empty", json!([])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");

    // a plain person reads the card, and cannot accept a licence
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let bob_facet = RemoteHwFirmware::connect(&bob).unwrap();
    let _ = bob_facet.view_now(std::path::Path::new("/x"), std::path::Path::new("/h"));
    let e = bob_facet.accept(std::path::Path::new("/x"), &["nvidia".to_string()], "bob", 1).unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "a plain person accepted a licence: {e}");

    // the administrator's accept reaches the core's facet: no missing file on this machine, so the core says so (no install runs)
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_facet = RemoteHwFirmware::connect(&ann).unwrap();
    let e = ann_facet.accept(std::path::Path::new("/x"), &["nvidia".to_string()], "ann", 1).unwrap_err();
    assert!(!e.contains(ADMIN_ONLY), "the administrator was refused: {e}");
    // a group that is not a word of the list, and a path in place of a group, are refused in words by the core
    let e = ann_facet.accept(std::path::Path::new("/x"), &["/etc/passwd".to_string()], "ann", 1).unwrap_err();
    assert!(e.contains("not one this core knows"), "{e}");
    let ann_obj = ann.call::<u64>("ServicesHandle", 0, "core_hw_firmware", json!([])).unwrap();
    let e = ann.call::<Value>("CoreHwFirmware", ann_obj, "accept", json!([["nvidia"], "/some/folder"])).map(|_| ()).unwrap_err();
    assert!(!e.is_empty());

    // the audit names the account and the groups only
    let all = m.notes.everything();
    assert!(all.contains("hwfirmware.accept"), "no audit line: {all}");
    assert!(!all.contains("/etc/passwd"), "a path reached the audit: {all}");
}

// ---------------------------------------------------------------------------------------------------------------- GPU page

#[test]
fn gpu_page_report_and_refresh_need_a_signed_in_person() {
    let m = machine("gpu");
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_gpu_page", json!([])).unwrap();
    let e = anon.call::<Report>("CoreGpuPage", anon_obj, "quick_report", json!([])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");

    // a plain person reads the report over the socket: a real value, decoded from the core's answer
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let bob_gpu = RemoteGpuPage::connect(&bob).unwrap();
    let bob_obj = bob.call::<u64>("ServicesHandle", 0, "core_gpu_page", json!([])).unwrap();
    let raw = bob.call::<Report>("CoreGpuPage", bob_obj, "quick_report", json!([]));
    assert!(raw.is_ok(), "a plain person's report was refused: {raw:?}");
    let _ = bob_gpu.quick_report(std::path::Path::new("/"), std::path::Path::new("/data"));
    // the refresh is the core's own: it returns at once and asks nothing of the screen
    bob_gpu.refresh_async(Arc::new(()));
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_obj = ann.call::<u64>("ServicesHandle", 0, "core_gpu_page", json!([])).unwrap();
    let ok = ann.call::<bool>("CoreGpuPage", ann_obj, "refresh", json!([])).unwrap();
    assert!(ok);
}

#[test]
fn gpu_page_hands_the_background_answer_over_the_socket_once() {
    // KI-45703: the refresh runs in the core, the page reads in the UI program; the answer must cross the socket, not sit in a static of the core.
    let m = machine("gpubg");
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_gpu_page", json!([])).unwrap();
    let e = anon.call::<Value>("CoreGpuPage", anon_obj, "take_background", json!([])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");

    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let page = RemoteGpuPage::connect(&bob).unwrap();
    iyakki_shared::gpu_steps::set_background(None);
    assert_eq!(page.take_background(), None, "nothing is there before a refresh answered");
    let pod = iyakki_shared::gpu::GpuPod { namespace: "iyakki-gpu".into(), name: "lemonade-1".into(), how: "nvidia.com/gpu x1".into() };
    iyakki_shared::gpu_steps::set_background(Some(iyakki_shared::gpu_steps::Background { kernel_log: "k".into(), pods: vec![pod.clone()], pods_note: String::new() }));
    let got = page.take_background().expect("the core's answer crossed the socket");
    assert_eq!(got.pods, vec![pod]);
    assert_eq!(got.kernel_log, "k");
    assert_eq!(page.take_background(), None, "the answer is handed over once");
}

// ---------------------------------------------------------------------------------------------------------------- sound probe

#[test]
fn sound_probe_views_are_signed_in_and_the_bluetooth_route_is_an_administrators_word() {
    let m = machine("sound");
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let e = anon.call::<Value>("CoreSoundProbe", anon_obj, "bluetooth_sound_view", json!([])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");

    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let bob_sound = RemoteSoundProbe::connect(&bob).unwrap();
    // the view is a real value for a signed-in person
    let bob_obj = bob.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let raw = bob.call::<iyakki_agent_api::BtSoundView>("CoreSoundProbe", bob_obj, "bluetooth_sound_view", json!([]));
    assert!(raw.is_ok(), "a signed-in view was refused: {raw:?}");
    let _ = bob_sound.bluetooth_sound_view();
    // a plain person cannot send the computer's sound to a speaker, nor stop it
    let e = bob_sound.bluetooth_sound_start(std::path::Path::new("/x"), "AA:BB:CC:DD:EE:FF").unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "a plain person changed the sound route: {e}");
    let e = bob_sound.bluetooth_sound_stop(std::path::Path::new("/x")).unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "{e}");

    // the administrator's start is checked by the core before it runs: an over-long address is refused in words
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_sound = RemoteSoundProbe::connect(&ann).unwrap();
    let _ = ann_sound.audio_mixing();
    let long = "A".repeat(300);
    let e = ann_sound.bluetooth_sound_start(std::path::Path::new("/x"), &long).unwrap_err();
    assert!(e.contains("too long"), "{e}");
    // the audit names the account and the action, never the address
    let all = m.notes.everything();
    assert!(!all.contains("AA:BB:CC") && !all.contains("AAAA"), "an address reached the audit: {all}");
}

// lane CA2 (2026-12-02, D-1202-9, F-SDK-6731): seven more calls of the sound probe. Written test first; a Linux run is needed.
#[test]
fn the_card_reads_are_the_cores_own_and_the_screen_names_no_folder_pid_or_program() {
    use iyakki_agent_api::SoundProbeFacet;
    let m = machine("probe-reads");
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    for call in ["t2_mic", "audio_outputs_at", "audio_card_starting"] {
        let e = anon.call::<Value>("CoreSoundProbe", anon_obj, call, json!([])).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{call}: {e}");
    }
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let probe = RemoteSoundProbe::connect(&bob).unwrap();
    let real = iyakki_agent::facets_s6b::RealSoundProbe;
    // the folders the screen passes are dropped: the core reads its own /proc and /sys
    let nowhere = std::path::Path::new("/nonexistent/elsewhere");
    assert_eq!(probe.t2_mic(nowhere), real.t2_mic(std::path::Path::new("/proc")));
    assert_eq!(probe.audio_outputs_at(nowhere), real.audio_outputs_at(std::path::Path::new("/proc")));
    assert_eq!(probe.audio_card_starting(nowhere, nowhere), real.audio_card_starting(std::path::Path::new("/proc"), std::path::Path::new("/sys")));
    // the loudest sample, worked out by the core, a long list refused
    assert_eq!(probe.voice_peak(&[1, -300, 7]), real.voice_peak(&[1, -300, 7]));
    assert_eq!(probe.voice_peak(&vec![5; 2_000_000]), 0, "a list longer than the core accepts is the quiet default");
    // who holds the sound card is machine-wide: a plain person is refused in words, the program keeps the quiet default
    let obj = bob.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let e = bob.call::<Value>("CoreSoundProbe", obj, "sounddoctor_scan_via", json!([1, 2, true])).unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "{e}");
    assert!(!probe.sounddoctor_is_engine_via(&iyakki_core_api::audioroute::NoAudioRoute, 1, 1));
    // the administrator gets the core's own look (the route is the core's, the screen's is dropped)
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_probe = RemoteSoundProbe::connect(&ann).unwrap();
    let obs = ann_probe.sounddoctor_scan_via(&iyakki_core_api::audioroute::NoAudioRoute, 0, std::process::id(), false);
    assert!(!obs.playing);
    assert_eq!(obs, real.sounddoctor_scan_via(&*real.system_audio_route(), 0, std::process::id(), false));
}

#[test]
fn the_bluetooth_speaker_learns_the_cores_own_play_command_and_only_from_an_administrator() {
    use iyakki_agent_api::SoundProbeFacet;
    let m = machine("probe-bt-install");
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let probe = RemoteSoundProbe::connect(&bob).unwrap();
    // the closure the screen holds never crosses: the call carries no argument and a plain person is refused
    let obj = bob.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let e = bob.call::<Value>("CoreSoundProbe", obj, "bluetooth_audio_install", json!([])).unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "{e}");
    probe.bluetooth_audio_install(Box::new(|| "touch /tmp/never-run".into()));
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_obj = ann.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    assert_eq!(ann.call::<bool>("CoreSoundProbe", ann_obj, "bluetooth_audio_install", json!([])).ok(), Some(true));
    // the audit names the account and the action only
    let all = m.notes.everything();
    assert!(all.contains("soundprobe.bluetooth-install") && !all.contains("never-run"), "{all}");
}

#[test]
fn the_bluetooth_audio_listeners_live_in_the_core_and_the_program_asks_it_through_the_socket() {
    use iyakki_agent_api::SoundProbeFacet;
    use iyakki_core_api::btaudio::BtAudioAction;
    let m = machine("probe-bt-route");
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let probe = RemoteSoundProbe::connect(&bob).unwrap();
    // the program gets a route that is the core's, not a hub of its own
    let route = probe.bluetooth_audio_route().expect("the core serves its Bluetooth audio route");
    let real = iyakki_agent::facets_s6b::RealSoundProbe.bluetooth_audio_route().unwrap();
    // reads are open to a signed-in person and are the core's own words
    assert_eq!(route.receive_view().why_not, real.receive_view().why_not);
    assert_eq!(route.send_view(), real.send_view());
    // a change needs an administrator, in words
    let e = route.apply(&BtAudioAction::Pairing { on: true }).unwrap_err();
    assert!(e.contains(ADMIN_ONLY), "{e}");
    let ann = signed_in(&m.sock, "ann", "annpass12345");
    let ann_route = RemoteSoundProbe::connect(&ann).unwrap().bluetooth_audio_route().unwrap();
    let r = ann_route.apply(&BtAudioAction::Pairing { on: false });
    assert!(!matches!(&r, Err(e) if e.contains(ADMIN_ONLY)), "{r:?}");
    assert!(m.notes.everything().contains("soundprobe.bluetooth-audio"), "{}", m.notes.everything());
}

#[test]
fn the_browser_sound_status_words_are_the_cores_own_and_need_a_signed_in_person() {
    use iyakki_shared::webmix::TapState;
    let m = machine("webmix-words");
    let anon = nobody(&m.sock);
    let anon_obj = anon.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let e = anon.call::<Value>("CoreSoundProbe", anon_obj, "web_mix_status_text", json!([true, true, ""])).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    let bob = signed_in(&m.sock, "bob", "bobpass12345");
    let remote = RemoteSoundProbe::connect(&bob).unwrap();
    let real = iyakki_agent::facets_s6b::RealSoundProbe;
    for web_mix in [false, true] {
        for mixer in [false, true] {
            for tap in [None, Some(TapState::Idle), Some(TapState::Carrying), Some(TapState::Refused)] {
                assert_eq!(remote.web_mix_status_text(web_mix, mixer, tap), real.web_mix_status_text(web_mix, mixer, tap), "{web_mix} {mixer} {tap:?}");
            }
        }
    }
    // an unknown tap word is refused in words by the core (a direct call)
    let obj = bob.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([])).unwrap();
    let e = bob.call::<String>("CoreSoundProbe", obj, "web_mix_status_text", json!([true, true, "sideways"])).unwrap_err();
    assert!(e.contains("tap"), "{e}");
}
