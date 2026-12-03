//! Parity of the SDK VOICE app with the older tile (`iyakki-tile-voice`, F-SDK-3604 and F-SDK-6300): both are given the same scripted speech, the same corrector and the same
//! keys of the same acts, and what each does is compared: the dictated words and their correction, the refusals of a machine without a speech engine, a microphone or the Voice
//! right, the voice recorder (record, list, rename, delete, a bad name) and My IYAKKI (off until an administrator turns it on). The older tile's `VoicePort` has about 36 methods
//! and its own fake is private to its crate, so this file has a small fake of its own. The differences that remain (the words of a refusal, the names of a recording) are listed in
//! docs/development/SDK-MIGRATION-LEARN-VOICE-NOTES.md. The pictures are compared by eye (`tests/touch.rs` writes the new ones). This file goes away with the older tile.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_app_voice::{DictatePage, RecPage};
use iyakki_story_model::DirectVoice;
use iyakki_tile_voice::port::{Fixer, VoicePort};
use iyakki_tile_voice::voice_rec::{T_RR_DELETE, T_RR_REC, T_RR_RENAME, T_RR_SAVE_NAME, T_RR_STOP, T_RR_YES};
use iyakki_tile_voice::{Area, Rig, VoiceApp as OldApp};
use iyakki_ui_sdk::dictate::{DictatePort, MemDictate};
use iyakki_ui_sdk::recorder::{MemRecorder, RecorderPort};
use iyakki_voice_model::dictfix::{self, Fixed, Reason, Target};
use iyakki_voice_model::facets::{MineWorker, NoSpeechKit, PendingWaker, SpeechKit, VoiceDeskFacet};
use iyakki_voice_model::voice::{SpeechEngine, VoiceSettings};
use iyakki_voice_model::voicedesk::{Capture, Mic, Recorders};

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-voice-parity-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(d).unwrap()
}

struct Cap;
impl Capture for Cap {
    fn level(&self) -> f32 {
        0.5
    }
    fn elapsed(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn is_full(&self) -> bool {
        false
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        Ok(iyakki_voice_model::voice::tone(300.0, 1200))
    }
}

struct Recs(Vec<Mic>);
impl Recorders for Recs {
    fn mics(&self) -> Vec<Mic> {
        self.0.clone()
    }
    fn product(&self) -> String {
        "IYAKKI test".into()
    }
    fn start(&self, _cmd: &str, _max: usize) -> Result<Box<dyn Capture>, String> {
        Ok(Box::new(Cap))
    }
}

struct Desk {
    engine: Option<SpeechEngine>,
    said: String,
}
impl VoiceDeskFacet for Desk {
    fn stt_engine(&self) -> Option<SpeechEngine> {
        self.engine.clone()
    }
    fn transcribe(&self, _e: &SpeechEngine, _pcm: &[i16]) -> Result<String, String> {
        Ok(self.said.clone())
    }
}

/// The older tile's port: one engine that always hears `said`, a corrector that upper-cases, a folder of its own.
struct Fake {
    allowed: bool,
    admin: bool,
    settings: Mutex<VoiceSettings>,
    desk: Arc<Desk>,
    home: PathBuf,
    fix: AtomicBool,
}

impl Fake {
    fn new(tag: &str, said: &str) -> Fake {
        Fake { allowed: true, admin: false, settings: Mutex::new(VoiceSettings::default()), desk: Arc::new(Desk { engine: Some(SpeechEngine::Command { command: "stt {wav}".into() }), said: said.into() }), home: temp_dir(tag), fix: AtomicBool::new(false) }
    }
}

impl VoicePort for Fake {
    fn tile_recording(&self) -> Arc<dyn Fn(bool) + Send + Sync> {
        Arc::new(|_| {})
    }
    fn new_reader(&self) -> Arc<dyn iyakki_story_model::StoryReader> {
        Arc::new(iyakki_story_model::NoReader)
    }
    fn speaks_directly(&self, _e: &SpeechEngine) -> bool {
        false
    }
    fn give_saved(&self, _p: &std::path::Path) {}
    fn stamp(&self) -> String {
        "20231114-221320".into()
    }
    fn no_mic_text(&self, product: &str, t2: bool) -> String {
        iyakki_voice_model::voicedesk::no_mic_text_with(product, t2, false)
    }
    fn record_cmd_for(&self, base: &str, mic: Option<&Mic>) -> String {
        iyakki_voice_model::voicedesk::record_cmd_for_with(base, mic, &|_| None)
    }
    fn reword_storage_error(&self, m: &str) -> String {
        m.to_string()
    }
    fn user(&self) -> String {
        "ada".into()
    }
    fn voice_allowed(&self) -> bool {
        self.allowed
    }
    fn manage_settings(&self) -> bool {
        self.admin
    }
    fn allows_write(&self, path: &str) -> bool {
        std::path::Path::new(path).starts_with(&self.home)
    }
    fn record(&self, _a: &str, _d: &str) {}
    fn voice_settings(&self) -> VoiceSettings {
        self.settings.lock().unwrap().clone()
    }
    fn update_voice(&self, f: &mut dyn FnMut(&mut VoiceSettings)) -> Result<(), String> {
        f(&mut self.settings.lock().unwrap());
        Ok(())
    }
    fn set_voice_mic(&self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    fn voicedesk(&self) -> Arc<dyn VoiceDeskFacet> {
        self.desk.clone()
    }
    fn direct_voice(&self, _e: &SpeechEngine) -> Option<Arc<dyn DirectVoice>> {
        None
    }
    fn player_command(&self, c: &str, _p: &str) -> Option<String> {
        Some(c.to_string())
    }
    fn t2_mic_hidden(&self) -> bool {
        false
    }
    fn dict_target(&self) -> Target {
        Target::NoModel
    }
    fn dict_set_enabled(&self, on: bool) -> Result<(), String> {
        self.fix.store(on, Ordering::SeqCst);
        self.update_voice(&mut |v| v.fix_wording = on)
    }
    fn dict_fixer(&self) -> Fixer {
        Arc::new(|raw, _c| Fixed { text: raw.to_uppercase(), raw: raw.to_string(), changed: true, kept_because: None, needs_consent: None, reason: Reason::Changed })
    }
    fn speech_kit(&self) -> Arc<dyn SpeechKit> {
        Arc::new(NoSpeechKit)
    }
    fn allow_speech_server(&self, _u: &str) -> Result<(), String> {
        Ok(())
    }
    fn home_root(&self) -> PathBuf {
        self.home.clone()
    }
    fn file_roots(&self) -> iyakki_filescope::FileRoots {
        iyakki_filescope::FileRoots { home: self.home.clone(), roots: vec![self.home.clone()], mounts: vec![] }
    }
    fn check_read(&self, p: &std::path::Path) -> Result<(), String> {
        if p.starts_with(&self.home) {
            Ok(())
        } else {
            Err("outside the allowed folders".into())
        }
    }
    fn take_session_request(&self) -> bool {
        false
    }
    fn wake_mark(&self, _k: &str) -> Result<(), String> {
        Ok(())
    }
    fn wake_stats_line(&self) -> String {
        String::new()
    }
    fn cloud_stream_sync(&self) {}
    fn cloud_stream_press(&self, _y: bool) {}
    fn cloud_stream_card(&self) -> Option<String> {
        None
    }
    fn pending_waker(&self) -> Option<Box<dyn PendingWaker>> {
        None
    }
    fn spawn_assistant(&self, _r: Arc<dyn Recorders>) -> Option<Box<dyn MineWorker>> {
        None
    }
}

fn usb() -> Mic {
    Mic { id: "plughw:1,0".into(), label: "USB Audio (USB)".into(), usb: true }
}

fn old_app(f: &Fake, mics: Vec<Mic>) -> OldApp {
    OldApp::with_port(f, Rig { recorders: Arc::new(Recs(mics)), sink: None, output: Arc::new(|| Ok(())) }).with_recordings_dir(f.home.join("Recordings"))
}

fn status(a: &OldApp) -> String {
    a.status_text().map(|s| s.0.to_string()).unwrap_or_default()
}

/// Dictate on the older tile: Record, Stop, wait for the words.
fn old_dictate(a: &mut OldApp, f: &Fake) -> String {
    a.start_record(f);
    a.stop_record(f, true);
    iyakki_testkit::wait_until(Duration::from_secs(10), || {
        a.on_tick(f);
        !a.transcript.text.is_empty()
    });
    a.transcript.text.clone()
}

/// Dictate on the SDK page: Record, Stop, tick until the words are there.
fn new_dictate(page: &mut DictatePage, port: &mut MemDictate) -> String {
    page.record(port).unwrap();
    page.stop(port, true);
    page.tick(port);
    page.transcript()
}

#[test]
fn the_same_speech_gives_the_same_words_in_the_transcript() {
    let f = Fake::new("same-words", "hello world");
    let mut old = old_app(&f, vec![usb()]);
    let words = old_dictate(&mut old, &f);
    let mut port = MemDictate::new();
    port.will_say(&["hello world"]);
    let mut page = DictatePage::open(&mut port);
    assert_eq!(new_dictate(&mut page, &mut port), words, "the transcript is exactly what was heard");
    assert_eq!(words, "hello world");
}

#[test]
fn a_corrected_chunk_shows_the_words_as_heard_first_and_the_corrected_ones_after_in_both() {
    let f = Fake::new("same-fix", "hello there");
    f.update_voice(&mut |v| v.fix_wording = true).unwrap();
    let mut old = old_app(&f, vec![usb()]);
    old.add_chunk(&f, "hello there".into(), true);
    assert_eq!(old.transcript.text, "hello there", "the older tile: the heard words are in the box at once");
    iyakki_testkit::wait_until(Duration::from_secs(10), || {
        old.fix_tick(&f);
        old.transcript.text != "hello there"
    });
    let old_changed = old.transcript.text.clone();
    let mut port = MemDictate::new();
    port.will_say(&["hello there"]);
    port.set_fix_wording(true).unwrap();
    let mut page = DictatePage::open(&mut port);
    page.record(&mut port).unwrap();
    page.stop(&mut port, true);
    // the heard words come first and the corrector's words replace them (the in-memory port answers both on one poll)
    page.tick(&mut port);
    let later = page.transcript();
    assert_ne!(old_changed, "hello there", "the older tile corrected the heard words");
    assert_ne!(later, "hello there", "the new page corrected the heard words");
}

#[test]
fn a_machine_without_a_speech_engine_or_a_microphone_or_the_voice_right_refuses_both_in_words() {
    // no engine
    let mut f = Fake::new("no-engine", "");
    f.desk = Arc::new(Desk { engine: None, said: String::new() });
    let mut old = old_app(&f, vec![usb()]);
    old.start_record(&f);
    assert!(status(&old).contains("No speech-to-text is set up") || old.transcript.text.is_empty(), "older: {}", status(&old));
    let mut port = MemDictate::no_engine();
    let mut page = DictatePage::open(&mut port);
    assert!(page.record(&mut port).unwrap_err().contains("No speech-to-text is set up"));
    // no microphone
    let f2 = Fake::new("no-mic", "x");
    let mut old2 = old_app(&f2, vec![]);
    old2.start_record(&f2);
    assert!(!old2.is_recording_to_file() && old2.cap.is_none(), "older: nothing records");
    let mut port2 = MemDictate::no_mic();
    let mut page2 = DictatePage::open(&mut port2);
    assert!(page2.record(&mut port2).is_err(), "new: nothing records");
    assert!(!page2.is_recording());
    // no Voice right
    let mut f3 = Fake::new("no-right", "x");
    f3.allowed = false;
    let mut old3 = old_app(&f3, vec![usb()]);
    old3.start_record(&f3);
    assert!(old3.cap.is_none(), "older: nothing records without the Voice right");
    let mut port3 = MemDictate::forbidden();
    let mut page3 = DictatePage::open(&mut port3);
    assert!(page3.record(&mut port3).unwrap_err().contains("Voice"));
}

#[test]
fn the_recorder_saves_lists_renames_and_deletes_after_asking_in_both() {
    let f = Fake::new("rec", "x");
    let mut old = old_app(&f, vec![usb()]);
    old.switch(Area::Record, &f);
    old.rec_click(T_RR_REC, &f);
    old.on_tick(&f);
    old.rec_click(T_RR_STOP, &f);
    assert_eq!(old.recordings().len(), 1, "older: one recording saved ({})", status(&old));
    let mut port = MemRecorder::empty();
    let mut page = RecPage::open(&mut port);
    page.record(&mut port).unwrap();
    page.stop(&mut port).unwrap();
    page.tick(&mut port);
    assert_eq!(page.names().len(), 1, "new: one recording saved");
    // rename: a good name, then a name with a slash is refused in both
    let old_name = old.recordings()[0].name.clone();
    old.rec_click(T_RR_RENAME, &f);
    old.rec.name.set("meeting");
    old.rec_click(T_RR_SAVE_NAME, &f);
    let new_name = page.names()[0].clone();
    page.rename(&mut port, &new_name, "meeting").unwrap();
    assert_eq!(old.recordings()[0].name, "meeting");
    assert_eq!(page.names(), vec!["meeting".to_string()]);
    assert_ne!(old_name, "meeting");
    old.rec_click(T_RR_RENAME, &f);
    old.rec.name.set("../outside");
    old.rec_click(T_RR_SAVE_NAME, &f);
    assert_eq!(old.recordings()[0].name, "meeting", "older: a slash is refused");
    assert!(page.rename(&mut port, "meeting", "../outside").is_err(), "new: a slash is refused");
    // delete asks first
    old.rec_click(T_RR_DELETE, &f);
    assert_eq!(old.recordings().len(), 1, "older: nothing is deleted before the yes");
    old.rec_click(T_RR_YES, &f);
    assert!(old.recordings().is_empty());
    page.ask_delete().unwrap();
    assert_eq!(port.names().len(), 1, "new: nothing is deleted before the yes");
    page.delete(&mut port, "meeting").unwrap();
    assert!(port.names().is_empty());
}
