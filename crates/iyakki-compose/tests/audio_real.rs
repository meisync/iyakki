//! The core-owned audio objects over the real UI socket (F-SDK-6710, F-SDK-6729, F-SDK-6731; docs/development/CORE-OWNED-AUDIO.md): `CoreStoryReader`,
//! `CorePlayback` and `CoreRecording`. Real accounts (administrator, plain user, guest), the real socket with peer check, the core's real services for its saved
//! voice settings. The DEVICES are made up: a fake reader instead of a speaker, a fake microphone and a fake speech to text (no sound card is touched).
//! Written 2026-12-02. Linux only: the socket checks the peer with SO_PEERCRED.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent::services::Services;
use iyakki_agent_api::{AgentFacetsS6B, AccountsApi, AgentFacetsB1, AgentFacetsB7, HelpersB7, ServicesHandle, StoryFacet};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::Role;
use iyakki_shared::story::{Chunk, Sink, Snapshot, Status, StoryReader, Synth};
use iyakki_shared::voice::{SpeakOpts, SpeechEngine, VoiceSettings};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{AudioEnv, AudioOf, RemoteAgentApi, RemotePlayback, RemoteRecording, RemoteServicesHandle, Rpc};
use iyakki_shared::voicedesk::fakes::FakeRecorders;
use iyakki_shared::voicedesk::{Mic, Recorders};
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

/// A reader that remembers its calls instead of making sound.
#[derive(Default)]
struct FakeReader {
    log: Mutex<Vec<String>>,
    active: AtomicBool,
}
impl StoryReader for FakeReader {
    fn start(&self, chunks: Vec<Chunk>, from: usize, _open: bool, key: &str, synth: Arc<dyn Synth>, _sink: Arc<dyn Sink>) {
        self.active.store(true, Ordering::SeqCst);
        self.log.lock().unwrap().push(format!("start {} from {from} key {key} choice {:?}", chunks.len(), synth.choice()));
    }
    fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.log.lock().unwrap().push("stop".into());
    }
    fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
    fn status(&self) -> Status {
        if self.is_active() {
            Status::Playing
        } else {
            Status::Idle
        }
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot { status: self.status(), chunk: 0, unit: 0, range: (0, 5), chunks: 1, fraction: 0.5, ready: 1, word: Some((0, 4)), word_exact: false, timing: Default::default() }
    }
}

#[derive(Default)]
struct FakeStory {
    made: Mutex<Vec<Arc<FakeReader>>>,
}
impl StoryFacet for FakeStory {
    fn new_reader(&self) -> Arc<dyn StoryReader> {
        let r = Arc::new(FakeReader::default());
        self.made.lock().unwrap().push(r.clone());
        r
    }
}

struct SilentSink;
impl Sink for SilentSink {
    fn play(&self, _wav: &[u8]) -> Result<Box<dyn iyakki_shared::story::Playing>, String> {
        Err("a fake speaker plays nothing".into())
    }
}

struct NoSynth;
impl Synth for NoSynth {
    fn synth(&self, _text: &str) -> Result<Vec<u8>, String> {
        Err("no engine".into())
    }
}

struct FakeHelpers {
    sinks: Mutex<Vec<String>>,
    rec: Arc<FakeRecorders>,
}
impl HelpersB7 for FakeHelpers {
    fn command_sink(&self, play_cmd: &str) -> Arc<dyn Sink> {
        self.sinks.lock().unwrap().push(play_cmd.to_string());
        Arc::new(SilentSink)
    }
    fn system_recorders(&self) -> Option<Arc<dyn Recorders>> {
        Some(self.rec.clone())
    }
}

/// The core's real saved voice settings and real synth; the speech to text is made up.
struct Env(Arc<Services>, Arc<std::sync::atomic::AtomicUsize>);
impl AudioEnv for Env {
    fn voice_settings(&self) -> VoiceSettings {
        self.0.voice_settings()
    }
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth> {
        ServicesHandle::reading_synth(&*self.0, opts)
    }
    fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Ok(format!("heard {} samples", pcm.len()))
    }
}

struct Machine {
    sock: PathBuf,
    svc: Arc<Services>,
    story: Arc<FakeStory>,
    helpers: Arc<FakeHelpers>,
    /// How many times this machine's speech engine was asked.
    heard: Arc<std::sync::atomic::AtomicUsize>,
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
    let d = iyakki_agent::testdir::short("iyakki-audio", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    svc.settings
        .lock()
        .unwrap()
        .update(|s| {
            s.voice.tts = Some(SpeechEngine::Command { command: "cat > {out}".into() });
            s.voice.play_cmd = "core-player --quiet".into();
            s.voice.record_cmd = "core-recorder -q".into();
        })
        .unwrap();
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
    let story = Arc::new(FakeStory::default());
    let rec = Arc::new(FakeRecorders { mics: vec![Mic { id: "hw:1,0".into(), label: "Built in".into(), usb: false }], audio: vec![1, 2, 3], ..Default::default() });
    let helpers = Arc::new(FakeHelpers { sinks: Mutex::default(), rec });
    let heard = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let audio = AudioOf::new(Arc::new(Env(svc.clone(), heard.clone())), helpers.clone(), story.clone());
    let roots = RpcRoots::new().with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_audio(audio);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    Machine { sock: on.path().to_path_buf(), svc, story, helpers, heard, _on: on, dir: d }
}

fn rpc_of(m: &Machine, name: Option<(&str, &str)>) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    if let Some((n, pw)) = name {
        let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([n, pw])).unwrap();
        assert!(s.get("Ok").is_some(), "{s}");
    }
    rpc
}

fn ann(m: &Machine) -> Rpc {
    rpc_of(m, Some(("ann", "annpass12345")))
}
fn bob(m: &Machine) -> Rpc {
    rpc_of(m, Some(("bob", "bobpass12345")))
}
fn gus(m: &Machine) -> Rpc {
    rpc_of(m, Some(("gus", "guspass12345")))
}

fn piece(text: &str) -> Chunk {
    Chunk { unit: 0, start: 0, end: text.len(), text: text.into() }
}

#[test]
fn the_page_reads_through_the_cores_reader_and_the_screens_own_synth_and_sink_are_not_used() {
    let m = machine("reader");
    let rpc = ann(&m);
    let program = RemoteAgentApi::new(rpc.clone());
    let reader = program.story().new_reader();
    // what the page builds: a synth that carries its words, and a sink naming a program the screen would like to run
    let synth = RemoteServicesHandle::new(rpc.clone()).reading_synth(SpeakOpts { voice: Some("amy".into()), speed: 1.5, lang: Some("en-US".into()) });
    let sink = program.helpers_b7().command_sink("touch /should-never-exist");
    reader.start(vec![piece("Once upon a time.")], 0, false, "page-key", synth, sink);
    let said = m.story.made.lock().unwrap()[0].log.lock().unwrap().clone();
    // the voice, speed and language the screen's synth carried arrive as words and the CORE built its own synth from them (a real core synth has no `choice`)
    assert!(said[0].contains("key core:amy:1.50:en-US") && said[0].ends_with("choice None"), "{said:?}");
    assert_eq!(m.helpers.sinks.lock().unwrap().as_slice(), ["core-player --quiet"], "the core's saved play command, never the screen's");
    let snap = reader.snapshot();
    assert_eq!((snap.status, snap.word, snap.range), (Status::Playing, Some((0, 4)), (0, 5)));
    assert!(reader.is_active());
    reader.stop();
    assert!(!reader.is_active());
}

#[test]
fn nobody_signed_in_and_a_guest_get_no_sound_and_say_why() {
    let m = machine("refuse");
    let none = RemoteAgentApi::new(rpc_of(&m, None)).story().new_reader();
    none.start(vec![piece("hi")], 0, false, "k", Arc::new(NoSynth), Arc::new(iyakki_agent_api::NoSink));
    assert!(matches!(none.snapshot().status, Status::Failed(_)), "the page shows the core's sentence, not silence");
    let guest = RemoteAgentApi::new(gus(&m)).story().new_reader();
    guest.start(vec![piece("hi")], 0, false, "k", Arc::new(NoSynth), Arc::new(iyakki_agent_api::NoSink));
    assert!(matches!(guest.snapshot().status, Status::Failed(w) if w.contains("may not use voice")));
    assert!(m.story.made.lock().unwrap().is_empty(), "no reader of the core was made for either");
}

#[test]
fn a_second_account_cannot_take_the_speaker_and_a_connection_that_lets_go_frees_it() {
    let m = machine("speaker");
    let a = RemotePlayback::connect(&ann(&m)).unwrap();
    let id = a.speak("Hello there", "", 1.0, "").unwrap();
    assert_eq!(a.status(id), Status::Playing);
    let b = RemotePlayback::connect(&bob(&m)).unwrap();
    let e = b.speak("My turn", "", 1.0, "").unwrap_err();
    assert!(e.contains("Another account is using the speaker"), "{e}");
    a.pause(id).unwrap();
    // the first connection lets go WITHOUT stopping: the core's object is released and its sound ends with it
    drop(a);
    assert!(b.speak("My turn", "", 1.0, "").is_ok(), "the speaker is free once the first object was let go");
    assert!(!m.story.made.lock().unwrap()[0].is_active(), "the first reader was stopped by the release");
}

#[test]
fn the_microphone_needs_the_card_gives_words_and_a_guest_never_records() {
    let m = machine("mic");
    let r = RemoteRecording::connect(&bob(&m)).unwrap();
    assert!(r.needs_card("dictation").unwrap());
    assert!(r.start("dictation").unwrap_err().contains("card"));
    r.approve("dictation").unwrap();
    let id = r.start("dictation").unwrap();
    assert_eq!(r.state(id), "recording");
    assert!(r.level(id) > 0.0);
    assert_eq!(r.stop(id).unwrap(), "heard 3 samples", "words come back, never the recording");
    let g = RemoteRecording::connect(&gus(&m)).unwrap();
    assert!(g.approve("dictation").unwrap_err().contains("may not use voice"));
    assert!(g.start("dictation").is_err());
    // the muted microphone is the core's saved setting
    m.svc.settings.lock().unwrap().update(|s| s.voice.my_muted = true).unwrap();
    assert!(r.start("dictation").unwrap_err().contains("muted"));
}

// ------------------------------------------------------------------------------------- KI-3990: the screen program records through the core

fn program_recorders(rpc: &Rpc) -> Arc<dyn Recorders> {
    RemoteAgentApi::new(rpc.clone()).sound_probe().system_recorders().expect("the program has a recorder that talks to the core")
}

#[test]
fn the_programs_recorder_lists_the_cores_microphone_records_in_the_core_and_hands_back_words() {
    let m = machine("prog-rec");
    let rec = program_recorders(&bob(&m));
    assert_eq!(rec.mics().iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["Built in"], "the microphone the core lists, so the screen never says 'missing'");
    assert_eq!(rec.product(), "Fake machine");
    // the person has not pressed anything: a listener that runs on its own gets the core's refusal, no microphone opens
    let e = rec.start("ignored by the core", 30).err().expect("no card, no recording");
    assert!(e.contains("card"), "{e}");
    rec.person_asked("dictation").unwrap();
    let before = m.heard.load(Ordering::SeqCst);
    let cap = rec.start("a command the core ignores", 30).unwrap();
    assert!(!cap.keeps_sound(), "the sound stays in the core");
    assert!(cap.level() > 0.0, "the meter shows what the core's microphone heard");
    let words = cap.stop_words(&|_| panic!("the screen never turns sound into text: it has none")).unwrap();
    assert_eq!(words, "heard 3 samples");
    assert_eq!(m.heard.load(Ordering::SeqCst), before + 1, "the core's own speech engine heard it once");
}

#[test]
fn a_capture_from_the_core_has_no_sound_to_give_and_a_cancel_keeps_nothing_and_turns_nothing_into_text() {
    let m = machine("prog-cancel");
    let rec = program_recorders(&bob(&m));
    rec.person_asked("dictation").unwrap();
    let cap = rec.start("x", 30).unwrap();
    let e = cap.stop().unwrap_err();
    assert!(e.contains("stays in the core"), "{e}");
    // that stop ended the recording; a new one, cancelled, is not heard by the engine
    let before = m.heard.load(Ordering::SeqCst);
    let cap = rec.start("x", 30).unwrap();
    cap.cancel();
    assert_eq!(m.heard.load(Ordering::SeqCst), before, "a microphone test never reaches the speech engine");
    assert!(rec.start("x", 30).is_ok(), "the microphone is free after a cancel");
}

#[test]
fn the_programs_recorder_says_why_for_a_guest_a_mute_and_a_second_account() {
    let m = machine("prog-refuse");
    let g = program_recorders(&gus(&m));
    assert!(g.person_asked("dictation").unwrap_err().contains("may not use voice"));
    assert!(g.start("x", 30).is_err());
    let b = program_recorders(&bob(&m));
    b.person_asked("dictation").unwrap();
    let held = b.start("x", 30).unwrap();
    let a = program_recorders(&ann(&m));
    a.person_asked("dictation").unwrap();
    let e = a.start("x", 30).err().expect("one microphone");
    assert!(e.contains("Another account"), "{e}");
    held.cancel();
    m.svc.settings.lock().unwrap().update(|s| s.voice.my_muted = true).unwrap();
    assert!(b.start("x", 30).err().unwrap().contains("muted"));
}

#[test]
fn a_purpose_the_program_makes_up_is_never_asked_to_the_core_as_a_card() {
    let m = machine("prog-purpose");
    let rec = program_recorders(&bob(&m));
    assert!(rec.person_asked("eavesdrop").is_err());
    assert!(rec.start("x", 30).is_err());
}
