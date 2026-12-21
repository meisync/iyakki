//! Tests of the core-owned audio objects (F-SDK-6710, F-SDK-6729, F-SDK-6731), over FAKES: a fake reader, a fake speaker command, a fake microphone and a
//! fake speech to text. No sound card, no microphone and no engine is touched. The accounts are the core's real `UserStore` (a test folder), the calls are
//! made on the served objects directly with a connection that is signed in (or not). The same objects over the real socket are in
//! `iyakki-compose/tests/audio_real.rs` (Linux). How to remove: delete this file with `served_audio.rs`.

use super::*;
use iyakki_accounts::UserStore;
use iyakki_sec::policy::Role;
use iyakki_shared::voicedesk::Mic;
use iyakki_voice_model::voicedesk::fakes::FakeRecorders;
use iyakki_voice_model::voicedesk::Recorders;

use crate::Host;
use iyakki_ui_client::server::RpcServe;

// ---------------------------------------------------------------------------------------------------------------------------- the fakes

/// A reader that remembers every call (a real one would make sound).
#[derive(Default)]
struct FakeReader {
    log: Mutex<Vec<String>>,
    active: std::sync::atomic::AtomicBool,
}

impl FakeReader {
    fn said(&self) -> Vec<String> {
        lock(&self.log).clone()
    }
    fn note(&self, s: String) {
        lock(&self.log).push(s);
    }
}

impl StoryReader for FakeReader {
    fn start(&self, chunks: Vec<Chunk>, from: usize, open: bool, voice_key: &str, synth: Arc<dyn Synth>, _sink: Arc<dyn Sink>) {
        self.active.store(true, Ordering::SeqCst);
        self.note(format!("start {} from {from} open {open} key {voice_key} choice {:?}", chunks.len(), synth.choice()));
    }
    fn append(&self, more: Vec<Chunk>) {
        self.note(format!("append {}", more.len()));
    }
    fn pause(&self) {
        self.note("pause".into());
    }
    fn resume(&self) {
        self.note("resume".into());
    }
    fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
        self.note("stop".into());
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
        Snapshot { status: self.status(), chunk: 1, unit: 2, range: (3, 9), chunks: 4, fraction: 0.25, ready: 2, word: Some((4, 7)), word_exact: true, timing: Default::default() }
    }
    fn announce_holder(&self) {
        self.note("holder".into());
    }
}

#[derive(Default)]
struct FakeStory {
    made: Mutex<Vec<Arc<FakeReader>>>,
}

impl StoryFacet for FakeStory {
    fn new_reader(&self) -> Arc<dyn StoryReader> {
        let r = Arc::new(FakeReader::default());
        lock(&self.made).push(r.clone());
        r
    }
}

struct FakeSynth(SpeakOpts);
impl Synth for FakeSynth {
    fn synth(&self, _text: &str) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
    fn choice(&self) -> Option<(Option<String>, f32, Option<String>)> {
        Some((self.0.voice.clone(), self.0.speed, self.0.lang.clone()))
    }
}

struct FakeEnv {
    v: Mutex<VoiceSettings>,
    heard: Mutex<Vec<usize>>,
}

impl AudioEnv for FakeEnv {
    fn voice_settings(&self) -> VoiceSettings {
        lock(&self.v).clone()
    }
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth> {
        Arc::new(FakeSynth(opts))
    }
    fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        lock(&self.heard).push(pcm.len());
        Ok("hello world".into())
    }
}

/// The helpers: the speaker commands the core asked for, and a scripted microphone.
struct FakeHelpers {
    sinks: Mutex<Vec<String>>,
    rec: Option<Arc<FakeRecorders>>,
}

struct SilentSink;
impl Sink for SilentSink {
    fn play(&self, _wav: &[u8]) -> Result<Box<dyn iyakki_shared::story::Playing>, String> {
        Err("a fake speaker plays nothing".into())
    }
}

impl HelpersB7 for FakeHelpers {
    fn command_sink(&self, play_cmd: &str) -> Arc<dyn Sink> {
        lock(&self.sinks).push(play_cmd.to_string());
        Arc::new(SilentSink)
    }
    fn system_recorders(&self) -> Option<Arc<dyn Recorders>> {
        self.rec.clone().map(|r| r as Arc<dyn Recorders>)
    }
}

struct Machine {
    host: Host,
    of: AudioOf,
    env: Arc<FakeEnv>,
    story: Arc<FakeStory>,
    helpers: Arc<FakeHelpers>,
    audit: Arc<Mutex<Vec<String>>>,
    clock: Arc<AtomicU64>,
    dir: std::path::PathBuf,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A machine with accounts ann (administrator), bob (plain) and gus (guest: voice off), a made-up reader, speaker and microphone.
fn machine(tag: &str, with_mic: bool) -> Machine {
    machine_with_audio(tag, with_mic, vec![1, 2, 3, 4])
}

fn machine_with_audio(tag: &str, with_mic: bool, audio: Vec<i16>) -> Machine {
    let dir = std::env::temp_dir().join(format!("iyakki-audio-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut users = UserStore::open(&dir.join("users.json")).unwrap();
    users.create_first_admin("ann", "annpass12345").unwrap();
    users.add_local("bob", "bobpass12345", Role::User).unwrap();
    users.add_local("gus", "guspass12345", Role::Guest).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(Arc::new(Mutex::new(users)));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    let host = Host::new();
    host.side_for_test(accounts, Arc::new(move |event, detail| lock(&sink).push(format!("{event} {detail}"))));
    let mut v = VoiceSettings::default();
    v.tts = Some(SpeechEngine::Command { command: "cat > {out}".into() });
    v.play_cmd = "core-player --quiet".into();
    v.record_cmd = "core-recorder -q".into();
    let env = Arc::new(FakeEnv { v: Mutex::new(v), heard: Mutex::default() });
    let story = Arc::new(FakeStory::default());
    let rec = with_mic.then(|| Arc::new(FakeRecorders { mics: vec![Mic { id: "hw:1,0".into(), label: "Built in".into(), usb: false }], audio, ..Default::default() }));
    let helpers = Arc::new(FakeHelpers { sinks: Mutex::default(), rec });
    let clock = Arc::new(AtomicU64::new(1_000));
    let c2 = clock.clone();
    let mut of = AudioOf::new(env.clone(), helpers.clone(), story.clone());
    of.now_ms = Arc::new(move || c2.load(Ordering::SeqCst));
    Machine { host, of, env, story, helpers, audit, clock, dir }
}

impl Machine {
    fn reg(&self, conn: u64) -> Registry<'_> {
        Registry { host: &self.host, conn }
    }
    fn sign_in(&self, conn: u64, who: &str) {
        self.host.bind_for_test(conn, who);
    }
    fn playback(&self) -> PlaybackObj {
        PlaybackObj { reading: Reading::new(self.of.clone(), "playback") }
    }
    fn reader(&self) -> ReaderObj {
        ReaderObj { reading: Reading::new(self.of.clone(), "story_reader") }
    }
    fn recording(&self) -> RecordingObj {
        RecordingObj::new(self.of.clone())
    }
    fn audit_text(&self) -> String {
        lock(&self.audit).join("\n")
    }
    fn readers(&self) -> Vec<Arc<FakeReader>> {
        lock(&self.story.made).clone()
    }
}

fn speak(m: &Machine, conn: u64, o: &PlaybackObj, text: &str) -> Result<Value, String> {
    o.serve(&m.reg(conn), "speak", json!([text, "", 1.0, ""]))
}

fn piece(text: &str) -> Chunk {
    Chunk { unit: 0, start: 0, end: text.len(), text: text.into() }
}

// ---------------------------------------------------------------------------------------------------------------------------- the words

#[test]
fn a_voice_a_language_and_a_speed_are_cleaned_before_the_core_uses_them() {
    assert_eq!(clean_voice("").unwrap(), None);
    assert_eq!(clean_voice("en-US_amy:2.1").unwrap().as_deref(), Some("en-US_amy:2.1"));
    for bad in ["../etc/passwd", "a/b", "a b", "x..y", &"v".repeat(65), "voi\0ce"] {
        assert!(clean_voice(bad).is_err(), "{bad:?} is a path, not a voice name");
    }
    assert_eq!(clean_lang("ta-IN").unwrap().as_deref(), Some("ta-IN"));
    assert!(clean_lang("ta IN").is_err() && clean_lang(&"x".repeat(17)).is_err());
    assert_eq!((clamp_speed(9.0), clamp_speed(0.01), clamp_speed(f32::NAN), clamp_speed(1.25)), (2.0, 0.5, 1.0, 1.25));
}

#[test]
fn a_status_and_a_snapshot_go_over_as_words_and_numbers_and_come_back_the_same() {
    for s in [Status::Idle, Status::Buffering, Status::Playing, Status::Paused, Status::Done, Status::Failed("no player".into())] {
        let (k, t) = status_words(&s);
        assert_eq!(status_of(k, &t), s);
    }
    assert!(matches!(status_of("something new", ""), Status::Failed(_)), "a word the program does not know is a failure in words, never silence");
    let snap = Snapshot { status: Status::Playing, chunk: 1, unit: 2, range: (3, 9), chunks: 4, fraction: 0.25, ready: 2, word: Some((4, 7)), word_exact: true, timing: Default::default() };
    assert_eq!(snap_of_wire(&snap_to_wire(&snap)), snap);
    let text = serde_json::to_string(&snap_to_wire(&snap)).unwrap();
    assert!(!text.contains("wav") && text.len() < 300, "numbers and a status word only: {text}");
}

#[test]
fn a_reading_is_held_to_the_bounds_also_after_more_is_appended() {
    assert_eq!(clean_chunks(&[piece("ab"), piece("cde")], (0, 0)).unwrap(), (2, 5));
    assert!(clean_chunks(&vec![piece("x"); MAX_CHUNKS + 1], (0, 0)).is_err());
    assert!(clean_chunks(&[piece(&"y".repeat(MAX_READ_BYTES + 1))], (0, 0)).is_err());
    assert!(clean_chunks(&[piece("z")], (MAX_CHUNKS, 0)).is_err(), "what was held before counts");
    assert!(clean_chunks(&[piece("z")], (0, MAX_READ_BYTES)).is_err());
}

#[test]
fn the_engine_is_named_by_a_word_never_by_an_address_or_a_command() {
    let http = SpeechEngine::Http { url: "https://speech.example/v1".into(), model: "m".into(), key_ref: None, voice: None, language: None };
    assert_eq!(engine_id(Some(&http)), "http");
    assert_eq!(engine_id(Some(&SpeechEngine::Command { command: "secret --key abc".into() })), "command");
    assert_eq!(engine_id(Some(&SpeechEngine::Host { engine: "espeak-ng".into(), program: Some("/usr/bin/espeak-ng".into()), voice: None })), "espeak-ng");
    assert_eq!(engine_id(None), "none");
}

#[test]
fn the_speaker_and_the_microphone_are_one_each_and_a_finished_holder_gives_way() {
    let g = Gate::default();
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let b2 = busy.clone();
    let a = g.claim_speaker("ann", Arc::new(move || b2.load(Ordering::SeqCst))).unwrap();
    assert_eq!(g.claim_speaker("bob", Arc::new(|| true)).unwrap_err(), SPEAKER_BUSY);
    assert!(g.claim_speaker("ann", Arc::new(|| true)).is_ok(), "the same account takes the speaker over");
    busy.store(false, Ordering::SeqCst);
    g.release_speaker(a);
    let g2 = Gate::default();
    let on = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let o2 = on.clone();
    g2.claim_mic("ann", Arc::new(move || o2.load(Ordering::SeqCst))).unwrap();
    assert_eq!(g2.claim_mic("bob", Arc::new(|| true)).unwrap_err(), MIC_BUSY);
    assert!(g2.claim_mic("ann", Arc::new(|| true)).unwrap_err().contains("already recording"));
    on.store(false, Ordering::SeqCst);
    assert!(g2.claim_mic("bob", Arc::new(|| true)).is_ok(), "a holder that stopped recording gives way");
}

// ---------------------------------------------------------------------------------------------------------------------------- CorePlayback

#[test]
fn nobody_signed_in_is_refused_in_words_and_no_reader_is_made() {
    let m = machine("nobody", false);
    let o = m.playback();
    let e = speak(&m, 1, &o, "hello").unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    assert!(m.readers().is_empty() && m.helpers.sinks.lock().unwrap().is_empty());
}

#[test]
fn an_account_without_voice_is_refused_and_the_refusal_is_audited_by_names() {
    let m = machine("guest", false);
    m.sign_in(1, "gus");
    let o = m.playback();
    assert_eq!(speak(&m, 1, &o, "a secret sentence").unwrap_err(), NOT_ALLOWED);
    assert!(m.readers().is_empty(), "nothing was started");
    let a = m.audit_text();
    assert!(a.contains("audio.playback") && a.contains("gus via the UI program: start command refused"), "{a}");
    assert!(!a.contains("secret sentence"), "the text spoken is never in the audit: {a}");
}

#[test]
fn speaking_uses_the_cores_play_command_and_cleaned_words_and_audits_names_only() {
    let m = machine("speak", false);
    m.sign_in(1, "bob");
    let o = m.playback();
    let id = o.serve(&m.reg(1), "speak", json!(["Good evening", "en-US_amy", 9.0, "en-US"])).unwrap();
    assert_eq!(id, json!(1));
    // the sink's command is the core's saved one; the screen sent none
    assert_eq!(m.helpers.sinks.lock().unwrap().as_slice(), ["core-player --quiet"]);
    let said = m.readers()[0].said();
    assert!(said[0].starts_with("start 1 from 0 open false key core:en-US_amy:2.00:en-US choice Some((Some(\"en-US_amy\"), 2.0, Some(\"en-US\")))"), "{said:?}");
    assert_eq!(said[1], "holder", "the sound holder dialog is told who holds the speaker");
    let a = m.audit_text();
    assert!(a.contains("bob via the UI program: start command ok") && !a.contains("Good evening"), "{a}");
    assert_eq!(o.serve(&m.reg(1), "say_status", json!([1])).unwrap(), json!(["playing", "", 1]));
}

#[test]
fn a_path_for_a_voice_a_long_text_and_an_empty_text_are_refused() {
    let m = machine("bad", false);
    m.sign_in(1, "bob");
    let o = m.playback();
    assert!(o.serve(&m.reg(1), "speak", json!(["x", "../../etc/shadow", 1.0, ""])).is_err());
    assert!(speak(&m, 1, &o, &"a".repeat(MAX_SPEAK_BYTES + 1)).unwrap_err().contains("longer"));
    assert!(speak(&m, 1, &o, "   ").is_err());
    assert!(m.readers().is_empty(), "none of them reached a reader");
}

#[test]
fn the_browser_voice_is_the_screens_own_and_the_core_says_so() {
    let m = machine("browser", false);
    m.env.v.lock().unwrap().tts = Some(SpeechEngine::Browser);
    m.sign_in(1, "bob");
    assert_eq!(speak(&m, 1, &m.playback(), "hi").unwrap_err(), BROWSER_VOICE);
    assert!(m.readers().is_empty());
}

#[test]
fn a_new_speak_stops_the_old_one_pause_resume_and_stop_work_and_a_stopped_playback_is_over() {
    let m = machine("replace", false);
    m.sign_in(1, "bob");
    let o = m.playback();
    speak(&m, 1, &o, "one").unwrap();
    speak(&m, 1, &o, "two").unwrap();
    let rs = m.readers();
    assert!(rs[0].said().contains(&"stop".to_string()), "the first sound ended when the second began");
    assert_eq!(o.serve(&m.reg(1), "pause", json!([2])).unwrap(), json!(true));
    o.serve(&m.reg(1), "resume", json!([2])).unwrap();
    assert!(rs[1].said().iter().any(|l| l == "pause") && rs[1].said().iter().any(|l| l == "resume"));
    assert!(o.serve(&m.reg(1), "pause", json!([1])).is_err(), "the first playback is over");
    o.serve(&m.reg(1), "stop", json!([2])).unwrap();
    assert!(!rs[1].is_active());
    assert_eq!(o.serve(&m.reg(1), "say_status", json!([2])).unwrap()[1], json!("that playback is over"));
    assert!(m.audit_text().contains("bob via the UI program: stop ok"));
}

#[test]
fn the_sound_stops_when_the_object_is_let_go() {
    let m = machine("drop", false);
    m.sign_in(1, "bob");
    let o = m.playback();
    speak(&m, 1, &o, "hello").unwrap();
    let r = m.readers()[0].clone();
    assert!(r.is_active());
    drop(o);
    assert!(!r.is_active(), "letting go of the object ends the sound");
    // and the speaker is free for another account
    m.sign_in(2, "ann");
    assert!(speak(&m, 2, &m.playback(), "next").is_ok());
}

#[test]
fn another_account_cannot_take_the_speaker_while_a_reading_is_active_but_the_same_account_can() {
    let m = machine("busy", false);
    m.sign_in(1, "bob");
    m.sign_in(2, "ann");
    let (b, a) = (m.playback(), m.playback());
    speak(&m, 1, &b, "bob reads").unwrap();
    assert_eq!(speak(&m, 2, &a, "ann reads").unwrap_err(), SPEAKER_BUSY);
    // the same account on another connection takes it over
    m.sign_in(3, "bob");
    assert!(speak(&m, 3, &m.playback(), "bob again").is_ok());
    assert!(m.audit_text().contains("ann via the UI program: start command refused"));
}

#[test]
fn a_person_who_signs_out_ends_the_sound_of_the_connection() {
    let m = machine("signout", false);
    m.sign_in(1, "bob");
    let o = m.playback();
    speak(&m, 1, &o, "hello").unwrap();
    let r = m.readers()[0].clone();
    m.sign_in(1, "ann"); // another account on the same connection now
    let e = o.serve(&m.reg(1), "say_status", json!([1])).unwrap_err();
    assert!(e.contains("another account"), "{e}");
    assert!(!r.is_active(), "the reading of the account that left is stopped");
}

// ---------------------------------------------------------------------------------------------------------------------------- CoreStoryReader

#[test]
fn a_story_reader_starts_appends_and_answers_the_page_in_numbers_and_words() {
    let m = machine("reader", false);
    m.sign_in(1, "bob");
    let o = m.reader();
    let chunks = vec![piece("Once upon a time."), piece("The end.")];
    assert_eq!(o.serve(&m.reg(1), "start", json!([chunks, 1, true, "", 1.5, ""])).unwrap(), json!(true));
    o.serve(&m.reg(1), "append", json!([[piece("More.")]])).unwrap();
    for call in ["pause", "resume", "close_input"] {
        o.serve(&m.reg(1), call, json!([])).unwrap();
    }
    o.serve(&m.reg(1), "seek", json!([0])).unwrap();
    o.serve(&m.reg(1), "set_speed", json!([9.0])).unwrap();
    let said = m.readers()[0].said();
    assert!(said[0].contains("start 2 from 1 open true") && said[0].contains("1.5"), "{said:?}");
    assert!(said.contains(&"append 1".to_string()) && said.contains(&"pause".to_string()) && said.contains(&"resume".to_string()));
    assert_eq!(o.serve(&m.reg(1), "is_active", json!([])).unwrap(), json!(true));
    assert_eq!(o.serve(&m.reg(1), "status", json!([])).unwrap(), json!(["playing", ""]));
    let snap: SnapWire = serde_json::from_value(o.serve(&m.reg(1), "snapshot", json!([])).unwrap()).unwrap();
    assert_eq!((snap.status.as_str(), snap.word, snap.chunks), ("playing", Some((4, 7)), 4));
    assert!(o.serve(&m.reg(1), "sounds", json!([])).is_err(), "the sound itself is not served; only words and numbers cross");
}

#[test]
fn a_story_reader_refuses_a_list_that_is_too_long_at_the_start_and_after_an_append() {
    let m = machine("bounds", false);
    m.sign_in(1, "bob");
    let o = m.reader();
    let too_many: Vec<Chunk> = (0..MAX_CHUNKS + 1).map(|i| piece(&format!("p{i}"))).collect();
    assert!(o.serve(&m.reg(1), "start", json!([too_many, 0, false, "", 1.0, ""])).unwrap_err().contains("longer"));
    assert!(m.readers().is_empty());
    o.serve(&m.reg(1), "start", json!([vec![piece("a")], 0, true, "", 1.0, ""])).unwrap();
    let big = vec![piece(&"b".repeat(MAX_READ_BYTES))];
    assert!(o.serve(&m.reg(1), "append", json!([big])).unwrap_err().contains("longer"));
    assert!(!m.readers()[0].said().iter().any(|l| l.starts_with("append")), "the oversize append never reached the reader");
}

#[test]
fn a_story_reader_with_nothing_started_answers_idle_and_refuses_an_append() {
    let m = machine("idle", false);
    m.sign_in(1, "bob");
    let o = m.reader();
    assert_eq!(o.serve(&m.reg(1), "status", json!([])).unwrap(), json!(["idle", ""]));
    assert_eq!(o.serve(&m.reg(1), "is_active", json!([])).unwrap(), json!(false));
    assert!(o.serve(&m.reg(1), "append", json!([[piece("x")]])).is_err());
    let snap: SnapWire = serde_json::from_value(o.serve(&m.reg(1), "snapshot", json!([])).unwrap()).unwrap();
    assert_eq!(snap.status, "idle");
}

// ---------------------------------------------------------------------------------------------------------------------------- CoreRecording

fn record(m: &Machine, conn: u64, o: &RecordingObj, purpose: &str) -> Result<Value, String> {
    o.serve(&m.reg(conn), "start", json!([purpose]))
}

#[test]
fn a_recording_needs_the_card_first_and_gives_back_words_never_the_recording() {
    let m = machine("rec", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    assert_eq!(o.serve(&m.reg(1), "needs_card", json!(["dictation"])).unwrap(), json!(true));
    assert_eq!(record(&m, 1, &o, "dictation").unwrap_err(), NO_CARD, "no card, no microphone");
    assert!(m.audit_text().contains("bob via the UI program: start dictation refused"));
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    assert_eq!(o.serve(&m.reg(1), "needs_card", json!(["dictation"])).unwrap(), json!(false));
    let id = record(&m, 1, &o, "dictation").unwrap();
    assert_eq!(id, json!(1));
    let calls = m.of.helpers.system_recorders().unwrap();
    drop(calls);
    assert_eq!(o.serve(&m.reg(1), "state", json!([1])).unwrap(), json!("recording"));
    assert_eq!(o.serve(&m.reg(1), "level", json!([1])).unwrap(), json!(0.5));
    let text = o.serve(&m.reg(1), "stop", json!([1])).unwrap();
    assert_eq!(text, json!("hello world"), "the transcript is what comes back");
    assert_eq!(m.env.heard.lock().unwrap().as_slice(), [4], "the core handed the four samples to its own speech to text");
    let a = m.audit_text();
    assert!(a.contains("bob via the UI program: start dictation ok") && a.contains("bob via the UI program: stop dictation ok"), "{a}");
    assert!(!a.contains("hello world"), "the transcript is never in the audit: {a}");
}

#[test]
fn the_recorder_command_is_the_cores_saved_one_aimed_at_the_microphone_the_core_picked() {
    let m = machine("cmd", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["assistant"])).unwrap();
    record(&m, 1, &o, "assistant").unwrap();
    // the fake recorders keep the command they were asked for; the screen sent only a purpose word
    let rec = m.helpers.rec.clone().unwrap();
    let calls = rec.calls.lock().unwrap().clone();
    let start = calls.iter().find(|c| c.starts_with("start(")).expect("a recording was started");
    assert!(start.starts_with("start(core-recorder -q") && start.ends_with(&format!(",{MAX_RECORD_SECS})")), "{start}");
}

#[test]
fn an_unknown_purpose_a_guest_and_a_muted_microphone_are_each_refused_in_words() {
    let m = machine("refuse", true);
    m.sign_in(1, "bob");
    m.sign_in(2, "gus");
    let o = m.recording();
    assert!(o.serve(&m.reg(1), "approve", json!(["eavesdrop"])).unwrap_err().contains("not a purpose"));
    assert!(record(&m, 1, &o, "eavesdrop").is_err());
    let g = m.recording();
    assert_eq!(g.serve(&m.reg(2), "approve", json!(["dictation"])).unwrap_err(), NOT_ALLOWED);
    assert_eq!(record(&m, 2, &g, "dictation").unwrap_err(), NOT_ALLOWED);
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    m.env.v.lock().unwrap().my_muted = true;
    assert_eq!(record(&m, 1, &o, "dictation").unwrap_err(), MUTED);
    assert!(m.helpers.rec.clone().unwrap().calls.lock().unwrap().iter().all(|c| !c.starts_with("start(")), "no microphone was opened");
}

#[test]
fn a_mute_during_a_recording_ends_it_at_once_and_keeps_nothing() {
    let m = machine("mute", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &o, "dictation").unwrap();
    m.env.v.lock().unwrap().my_muted = true;
    assert_eq!(o.serve(&m.reg(1), "state", json!([1])).unwrap(), json!("muted"));
    assert!(o.serve(&m.reg(1), "stop", json!([1])).unwrap_err().contains("over"));
    assert!(m.env.heard.lock().unwrap().is_empty(), "a muted recording is never turned into text");
}

#[test]
fn only_one_account_records_at_a_time_and_the_microphone_is_free_again_after_stop() {
    let m = machine("one-mic", true);
    m.sign_in(1, "bob");
    m.sign_in(2, "ann");
    let (b, a) = (m.recording(), m.recording());
    b.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    a.serve(&m.reg(2), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &b, "dictation").unwrap();
    assert_eq!(record(&m, 2, &a, "dictation").unwrap_err(), MIC_BUSY);
    b.serve(&m.reg(1), "stop", json!([1])).unwrap();
    assert!(record(&m, 2, &a, "dictation").is_ok());
}

/// D-SESSION-END: a sign-out cuts a dictation in progress. The recording is the core's (`CoreRecorders` is only the screen program's handle on it), so the end-of-session
/// hook of the agent reaches it through the set the recording is entered in: no sample kept, the microphone free for the next person.
#[test]
fn a_sign_out_ends_a_recording_in_progress_keeps_nothing_and_frees_the_microphone() {
    let m = machine("sign-out", true);
    m.sign_in(1, "bob");
    m.sign_in(2, "ann");
    let stops: &'static iyakki_shared::sessionend::StopSet = Box::leak(Box::new(iyakki_shared::sessionend::StopSet::new()));
    let mut of = m.of.clone();
    of.recording_stops = stops;
    let (b, a) = (RecordingObj::new(of.clone()), RecordingObj::new(of));
    b.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    a.serve(&m.reg(2), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &b, "dictation").unwrap();
    assert_eq!(record(&m, 2, &a, "dictation").unwrap_err(), MIC_BUSY, "bob holds the microphone");
    assert_eq!(stops.live(), 1, "the recording is entered in the end-of-session set");
    assert_eq!(stops.stop_all(), 1, "the sign-out cut it");
    assert!(b.serve(&m.reg(1), "stop", json!([1])).unwrap_err().contains("over"), "nothing is left to stop");
    assert!(m.env.heard.lock().unwrap().is_empty(), "a cut recording is never turned into text");
    assert!(record(&m, 2, &a, "dictation").is_ok(), "the microphone is free again");
}

#[test]
fn the_card_for_the_assistant_runs_out_after_ten_minutes_and_the_one_for_dictation_lasts_the_session() {
    let m = machine("card", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["assistant"])).unwrap();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    m.clock.fetch_add(CARD_HOLD_MS - 1, Ordering::SeqCst);
    assert_eq!(o.serve(&m.reg(1), "needs_card", json!(["assistant"])).unwrap(), json!(false));
    m.clock.fetch_add(2, Ordering::SeqCst);
    assert_eq!(o.serve(&m.reg(1), "needs_card", json!(["assistant"])).unwrap(), json!(true));
    assert_eq!(record(&m, 1, &o, "assistant").unwrap_err(), NO_CARD);
    m.clock.fetch_add(10 * CARD_HOLD_MS, Ordering::SeqCst);
    assert_eq!(o.serve(&m.reg(1), "needs_card", json!(["dictation"])).unwrap(), json!(false), "dictation is asked once per session");
    // a new object (a new session) must ask again
    assert_eq!(m.recording().serve(&m.reg(1), "needs_card", json!(["dictation"])).unwrap(), json!(true));
}

#[test]
fn a_computer_without_a_microphone_says_so_and_a_let_go_object_frees_the_microphone() {
    let none = machine("no-mic", false);
    none.sign_in(1, "bob");
    let o = none.recording();
    o.serve(&none.reg(1), "approve", json!(["dictation"])).unwrap();
    assert!(record(&none, 1, &o, "dictation").unwrap_err().contains("no microphone"));
    let m = machine("let-go", true);
    m.sign_in(1, "bob");
    m.sign_in(2, "ann");
    let b = m.recording();
    b.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &b, "dictation").unwrap();
    drop(b);
    let a = m.recording();
    a.serve(&m.reg(2), "approve", json!(["dictation"])).unwrap();
    assert!(record(&m, 2, &a, "dictation").is_ok(), "the connection that let go no longer holds the microphone");
}

#[test]
fn nobody_signed_in_cannot_ask_for_the_card_or_the_microphone() {
    let m = machine("anon", true);
    let o = m.recording();
    for (call, args) in [("needs_card", json!(["dictation"])), ("approve", json!(["dictation"])), ("start", json!(["dictation"]))] {
        assert!(o.serve(&m.reg(1), call, args).unwrap_err().contains("nobody is signed in"), "{call}");
    }
}

#[test]
fn a_program_that_did_not_get_the_audio_part_gets_a_reader_that_says_why() {
    // the core without the audio part answers "not served" to the root call; the program's reader then says it in the failed status
    let r = FailedReader("not served over the UI socket: this core has no audio for a connection".into());
    assert!(matches!(r.status(), Status::Failed(w) if w.contains("no audio")));
    assert!(!r.is_active());
}

// ------------------------------------------------------------------------------------- KI-3990: the microphone the screen program records through

#[test]
fn the_core_lists_its_microphones_and_names_the_machine_to_a_signed_in_account_only() {
    let m = machine("mics", true);
    let o = m.recording();
    assert!(o.serve(&m.reg(1), "mics", json!([])).is_err(), "nobody signed in: no list");
    m.sign_in(1, "bob");
    let list: Vec<(String, String, bool)> = serde_json::from_value(o.serve(&m.reg(1), "mics", json!([])).unwrap()).unwrap();
    assert!(!list.is_empty(), "the fake machine has a microphone");
    assert_eq!(o.serve(&m.reg(1), "product", json!([])).unwrap(), json!("Fake machine"));
}

#[test]
fn a_discarded_recording_is_never_turned_into_text_and_is_audited_by_name_only() {
    let m = machine("discard", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &o, "dictation").unwrap();
    o.serve(&m.reg(1), "discard", json!([1])).unwrap();
    assert!(m.env.heard.lock().unwrap().is_empty(), "a microphone test throws the sound away: the speech engine never hears it");
    assert!(o.serve(&m.reg(1), "stop", json!([1])).unwrap_err().contains("over"));
    assert!(m.audit_text().contains("bob via the UI program: discard dictation"), "{}", m.audit_text());
    // the microphone is free again
    assert!(record(&m, 1, &o, "dictation").is_ok());
}

#[test]
fn a_microphone_that_will_not_open_says_why_in_words_the_person_can_act_on() {
    assert!(open_failed("arecord: main:831: audio open error: Device or resource busy").contains("program is using the microphone"));
    assert!(open_failed("audio open error: Permission denied").contains("not allowed to use the microphone"));
    assert!(open_failed("audio open error: No such file or directory").contains("no microphone"));
    let other = open_failed("something odd");
    assert!(other.starts_with("The microphone could not be opened") && other.contains("something odd"), "{other}");
}

// ------------------------------------------------------------------------------------- KI-21201: no way out of a recording leaves the microphone open

fn open_mics(m: &Machine) -> usize {
    m.helpers.rec.clone().unwrap().open()
}

#[test]
fn a_cancel_a_stop_a_mute_and_a_second_start_each_leave_no_microphone_open() {
    let m = machine("ki21201-ways", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &o, "dictation").unwrap();
    assert_eq!(open_mics(&m), 1);
    // Cancel recording: the screen asks the core to throw the sound away
    o.serve(&m.reg(1), "discard", json!([1])).unwrap();
    assert_eq!(open_mics(&m), 0, "a cancel closes the microphone");
    record(&m, 1, &o, "dictation").unwrap();
    o.serve(&m.reg(1), "stop", json!([2])).unwrap();
    assert_eq!(open_mics(&m), 0, "a stop closes the microphone");
    record(&m, 1, &o, "dictation").unwrap();
    record(&m, 1, &o, "dictation").unwrap();
    assert_eq!(open_mics(&m), 1, "a second start ends the first");
    m.env.v.lock().unwrap().my_muted = true;
    assert_eq!(o.serve(&m.reg(1), "state", json!([4])).unwrap(), json!("muted"));
    assert_eq!(open_mics(&m), 0, "a mute closes the microphone");
}

#[test]
fn a_screen_that_disconnects_while_recording_closes_the_microphone_and_keeps_nothing() {
    let m = machine("ki21201-disconnect", true);
    m.sign_in(7, "bob");
    let o = Arc::new(m.recording());
    o.serve(&m.reg(7), "approve", json!(["dictation"])).unwrap();
    record(&m, 7, &o, "dictation").unwrap();
    let held: Arc<dyn Served> = o.clone();
    let id = m.reg(7).add(Obj::Served(held));
    drop(o);
    assert_eq!(open_mics(&m), 1, "the connection still holds the recording");
    assert_eq!(m.host.held(7), 1);
    let _ = id;
    // the socket closes: the host lets go of everything the connection held
    m.host.release(7, None);
    assert_eq!(open_mics(&m), 0, "the screen is gone and so is the capture");
    assert!(m.env.heard.lock().unwrap().is_empty(), "nothing was turned into text");
    m.sign_in(7, "bob");
    let b = m.recording();
    b.serve(&m.reg(7), "approve", json!(["dictation"])).unwrap();
    assert!(record(&m, 7, &b, "dictation").is_ok(), "the microphone is free for the next recording");
}

#[test]
fn a_sign_out_closes_the_microphone_not_only_the_state() {
    let m = machine("ki21201-signout", true);
    m.sign_in(1, "bob");
    let stops: &'static iyakki_shared::sessionend::StopSet = Box::leak(Box::new(iyakki_shared::sessionend::StopSet::new()));
    let mut of = m.of.clone();
    of.recording_stops = stops;
    let o = RecordingObj::new(of);
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    record(&m, 1, &o, "dictation").unwrap();
    assert_eq!(open_mics(&m), 1);
    assert_eq!(stops.stop_all(), 1);
    assert_eq!(open_mics(&m), 0, "the capture is let go at the sign-out");
}

// ---- the screen's side: a capture of the core that is let go without Stop or Cancel still tells the core (the page, the app or the port is dropped)

#[derive(Default)]
struct CountingCore {
    calls: Mutex<Vec<String>>,
}
impl CaptureCalls for CountingCore {
    fn level(&self, _id: u64) -> f32 {
        0.2
    }
    fn state(&self, _id: u64) -> String {
        "recording".into()
    }
    fn stop(&self, id: u64) -> Result<String, String> {
        lock(&self.calls).push(format!("stop {id}"));
        Ok("words".into())
    }
    fn discard(&self, id: u64) -> Result<(), String> {
        lock(&self.calls).push(format!("discard {id}"));
        Ok(())
    }
}

fn capture_of(core: &Arc<CountingCore>) -> Box<dyn iyakki_voice_model::voicedesk::Capture> {
    Box::new(CoreCapture::new(core.clone(), 5))
}

#[test]
fn a_core_capture_let_go_without_stop_or_cancel_throws_the_sound_away_in_the_core() {
    let core = Arc::new(CountingCore::default());
    let cap = capture_of(&core);
    drop(cap);
    assert_eq!(lock(&core.calls).as_slice(), ["discard 5"], "the page that was left, the app that was closed: the microphone is let go");
}

#[test]
fn a_core_capture_that_is_cancelled_or_stopped_tells_the_core_exactly_once() {
    let core = Arc::new(CountingCore::default());
    capture_of(&core).cancel();
    assert_eq!(lock(&core.calls).as_slice(), ["discard 5"], "Cancel recording: one discard, not two");
    let core = Arc::new(CountingCore::default());
    assert_eq!(capture_of(&core).stop_words(&|_| unreachable!()).unwrap(), "words");
    assert_eq!(lock(&core.calls).as_slice(), ["stop 5"], "a stop that gave words is not followed by a discard");
    let core = Arc::new(CountingCore::default());
    assert!(capture_of(&core).stop().is_err());
    assert_eq!(lock(&core.calls).as_slice(), ["discard 5"]);
}

// ---- seamless dictation in the core: the recording is cut at pauses and read while it goes on (F-SDK-7510)

use iyakki_voice_model::dictstream::StreamEvent;

/// A second of voice after a quarter of a second of a quiet room (the recording learns the room from its first moments).
fn a_second_of_voice() -> Vec<i16> {
    let quiet = std::iter::repeat_n(20i16, 4_000);
    quiet.chain((0..16_000).map(|i| if (i / 8) % 2 == 0 { 3000 } else { -3000 })).collect()
}

#[test]
fn a_streamed_dictation_needs_the_card_gives_events_and_keeps_the_sound_in_the_core() {
    let m = machine_with_audio("stream", true, a_second_of_voice());
    m.sign_in(1, "bob");
    let o = m.recording();
    assert_eq!(o.serve(&m.reg(1), "start_stream", json!(["dictation"])).unwrap_err(), NO_CARD, "no card, no microphone");
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    let id = o.serve(&m.reg(1), "start_stream", json!(["dictation"])).unwrap();
    assert_eq!(id, json!(1));
    assert_eq!(o.serve(&m.reg(1), "state", json!([1])).unwrap(), json!("recording"));
    let none: Vec<StreamEvent> = serde_json::from_value(o.serve(&m.reg(1), "words", json!([1])).unwrap()).unwrap();
    assert!(none.is_empty(), "nothing has been said yet, and asking never waits");
    let rest: Vec<StreamEvent> = serde_json::from_value(o.serve(&m.reg(1), "finish", json!([1])).unwrap()).unwrap();
    assert!(rest.contains(&StreamEvent::Text { n: 1, text: "hello world".into() }), "{rest:?}");
    assert_eq!(o.serve(&m.reg(1), "state", json!([1])).unwrap(), json!("none"), "the microphone is let go");
    let a = m.audit_text();
    assert!(a.contains("bob via the UI program: start dictation ok") && a.contains("bob via the UI program: stop dictation ok"), "{a}");
    assert!(!a.contains("hello world"), "the words are never in the audit: {a}");
}

#[test]
fn a_streamed_dictation_that_is_discarded_is_never_read_and_the_words_call_refuses_another_account() {
    let m = machine("stream-discard", true);
    m.sign_in(1, "bob");
    m.sign_in(2, "ann");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    o.serve(&m.reg(1), "start_stream", json!(["dictation"])).unwrap();
    assert!(o.serve(&m.reg(2), "words", json!([1])).is_err(), "another account cannot read bob's words, and asking ends his recording");
    assert_eq!(o.serve(&m.reg(1), "state", json!([1])).unwrap(), json!("none"), "the microphone is let go");
    assert!(m.env.heard.lock().unwrap().is_empty(), "nothing was sent to the engine");
}

#[test]
fn the_old_start_still_gives_one_text_at_stop_so_other_users_of_the_recording_are_unchanged() {
    let m = machine("stream-old", true);
    m.sign_in(1, "bob");
    let o = m.recording();
    o.serve(&m.reg(1), "approve", json!(["dictation"])).unwrap();
    let id = record(&m, 1, &o, "dictation").unwrap();
    assert_eq!(o.serve(&m.reg(1), "stop", json!([id])).unwrap(), json!("hello world"));
}

#[derive(Default)]
struct StreamingCore {
    calls: Mutex<Vec<String>>,
}
impl CaptureCalls for StreamingCore {
    fn level(&self, _id: u64) -> f32 {
        0.2
    }
    fn state(&self, _id: u64) -> String {
        "recording".into()
    }
    fn stop(&self, _id: u64) -> Result<String, String> {
        unreachable!()
    }
    fn discard(&self, id: u64) -> Result<(), String> {
        lock(&self.calls).push(format!("discard {id}"));
        Ok(())
    }
    fn words(&self, id: u64) -> Vec<StreamEvent> {
        lock(&self.calls).push(format!("words {id}"));
        vec![StreamEvent::Text { n: 1, text: "so far".into() }]
    }
    fn finish(&self, id: u64) -> Result<Vec<StreamEvent>, String> {
        lock(&self.calls).push(format!("finish {id}"));
        Ok(vec![StreamEvent::Text { n: 2, text: "the rest".into() }])
    }
}

#[test]
fn a_streaming_core_capture_asks_for_words_and_finishes_without_discarding() {
    use iyakki_voice_model::voicedesk::Capture;
    let core = Arc::new(StreamingCore::default());
    let mut cap: Box<dyn Capture> = Box::new(CoreCapture::streaming(core.clone(), 7));
    assert!(cap.streams() && !cap.keeps_sound());
    assert_eq!(cap.take_words(), vec![StreamEvent::Text { n: 1, text: "so far".into() }]);
    assert_eq!(cap.finish_words().unwrap(), vec![StreamEvent::Text { n: 2, text: "the rest".into() }]);
    assert_eq!(lock(&core.calls).as_slice(), ["words 7", "finish 7"], "a finished recording is not discarded afterwards");
    let core = Arc::new(StreamingCore::default());
    drop(Box::new(CoreCapture::streaming(core.clone(), 8)) as Box<dyn Capture>);
    assert_eq!(lock(&core.calls).as_slice(), ["discard 8"], "a page that is left lets the microphone go");
}
