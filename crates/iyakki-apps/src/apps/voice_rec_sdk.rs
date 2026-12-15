//! The voice recorder on the UI SDK, the shell's side (F-SDK-7481): the VOICE app's `RecorderPort` over the pieces the older tile's Record area uses
//! (`iyakki-tile-voice::voice_rec`): the recorders of the rig (the one microphone dictation also uses), the person's own `Recordings` folder with the file rules of
//! `iyakki_voice_model::recordings` (a name check, nothing overwritten, a file appears whole or not at all), the speaker the rig gives (or the speech kit's recording
//! sink) and the audit lines. A recording starts only when the app asks; nothing is written until Stop (or the five minute limit).
//! The ONE microphone: a recording and a dictation never run together; [`MicLock`] is the shared flag both ports take before they open the microphone.
//! WHY: the app side and the port trait were written and tested over a fake; this is the part that reaches files, the microphone and the speaker.
//! HOW TO REMOVE: delete this file, its `pub mod` line in `mod.rs` and the `with_recorder` call in `sdk_apps::make_voice` (the Recorder button then hides).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use iyakki_story_model::{Playing, Sink};
use super::voice_types::VoicePort as Old;
use super::voice_types::Rig;
use iyakki_ui_sdk::recorder::{RecEvent, Recording, RecorderPort, MAX_RECORD_SECS};
use iyakki_voice_model::recordings as recs;
use iyakki_voice_model::voicedesk::{self as vd, Capture};

use super::voice_port::CxPort;
use super::AppCx;

/// Who holds the microphone now: 0 nobody, 1 a recording, 2 a dictation. One microphone, one holder (the T2 microphone is a single-use device).
static MIC: AtomicU8 = AtomicU8::new(0);

/// Tests that hold the one microphone take turns (the lock is global to the process); every such test takes this first.
#[cfg(test)]
pub(super) static TEST_MIC_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The microphone, held by one of the two ports until this value is dropped.
#[derive(Debug)]
pub struct MicLock(u8, #[allow(dead_code)] Option<iyakki_shared::micgate::MicHold>);

impl MicLock {
    /// Take the microphone for a `recording` (true) or a dictation (false). `Err` is the sentence that says who has it.
    pub fn take(recording: bool) -> Result<MicLock, String> {
        let me = if recording { 1 } else { 2 };
        match MIC.compare_exchange(0, me, Ordering::SeqCst, Ordering::SeqCst) {
            // F-SDK-9949: the agent's lock (one microphone for the browser tile's dictation and the router's recording, also across programs) is taken too
            Ok(_) => match iyakki_shared::micgate::take(if recording { iyakki_shared::micgate::Holder::Recorder } else { iyakki_shared::micgate::Holder::Dictation }) {
                Ok(hold) => Ok(MicLock(me, Some(hold))),
                Err(e) => {
                    let _ = MIC.compare_exchange(me, 0, Ordering::SeqCst, Ordering::SeqCst);
                    Err(e)
                }
            },
            Err(1) => Err("The recorder is using the microphone. Stop it first.".into()),
            Err(_) => Err("Dictation is using the microphone. Stop it first.".into()),
        }
    }
}

impl Drop for MicLock {
    fn drop(&mut self) {
        let _ = MIC.compare_exchange(self.0, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

pub struct CoreRecorderPort {
    cx: AppCx,
    rig: Rig,
    /// Where recordings go (None: the person's `Recordings` folder).
    dir: Option<PathBuf>,
    cap: Option<(Box<dyn Capture>, MicLock)>,
    playing: Option<(String, Box<dyn Playing>)>,
    own: Vec<RecEvent>,
    peak: f32,
}

impl CoreRecorderPort {
    pub fn new(cx: &AppCx) -> CoreRecorderPort {
        CoreRecorderPort::with_rig(cx, CxPort(cx).rig())
    }

    /// The same port over another rig (a fake microphone and speaker in tests).
    pub fn with_rig(cx: &AppCx, rig: Rig) -> CoreRecorderPort {
        CoreRecorderPort { cx: cx.clone(), rig, dir: None, cap: None, playing: None, own: Vec::new(), peak: 0.0 }
    }

    /// Keep the recordings in `dir` instead of the person's folder (tests).
    pub fn in_dir(mut self, dir: PathBuf) -> CoreRecorderPort {
        self.dir = Some(dir);
        self
    }

    fn folder(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| recs::folder(&CxPort(&self.cx).home_root()))
    }

    /// The recording is over: its sound is written as a WAV and the app is told its name (or why not).
    fn finish(&mut self) {
        let Some((cap, _lock)) = self.cap.take() else { return };
        let p = CxPort(&self.cx);
        let pcm = match cap.stop() {
            Ok(x) if !x.is_empty() => x,
            Ok(_) => return self.own.push(RecEvent::Failed("Nothing was recorded.".into())),
            Err(e) => return self.own.push(RecEvent::Failed(e)),
        };
        let dir = self.folder();
        let made = std::fs::create_dir_all(&dir);
        p.give_saved(&dir);
        let stem = format!("recording-{}", p.stamp());
        match made.map_err(|e| e.to_string()).and_then(|_| recs::save(&dir, &stem, &pcm, iyakki_voice_model::voice::SAMPLE_RATE)) {
            Ok(e) => {
                p.give_saved(&dir.join(e.file()));
                p.record("voice.recorder.save", &e.name);
                self.own.push(RecEvent::Saved(e.name));
            }
            Err(e) => self.own.push(RecEvent::Failed(p.reword_storage_error(&e))),
        }
    }

    fn stop_sound(&mut self) {
        if let Some((_, mut s)) = self.playing.take() {
            s.stop();
        }
    }
}

impl Drop for CoreRecorderPort {
    fn drop(&mut self) {
        // the app is closed: the microphone is let go (the lock drops with the capture) and a sound that plays stops
        self.stop_sound();
    }
}

impl RecorderPort for CoreRecorderPort {
    fn ready(&mut self) -> Result<(), String> {
        let p = CxPort(&self.cx);
        if !p.voice_allowed() {
            p.record("voice.refused", "record");
            return Err("Your account does not include Voice.".into());
        }
        if self.rig.recorders.mics().is_empty() {
            return Err(p.no_mic_text(&self.rig.recorders.product(), p.t2_mic_hidden()));
        }
        let dir = self.folder();
        if !p.allows_write(&dir.display().to_string()) {
            return Err(format!("Your account may not save in {}.", dir.display()));
        }
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        if self.cap.is_some() {
            return Err("It is already recording.".into());
        }
        self.ready()?;
        // a microphone whose sound stays in the core cannot fill a sound file: say so BEFORE anything records (nothing is recorded that cannot be kept)
        if !self.rig.recorders.keeps_sound() {
            return Err("This screen cannot keep a sound file: the sound stays in the core and only words come back. Use Dictate to turn speech into text. Nothing was recorded.".into());
        }
        let lock = MicLock::take(true)?;
        self.stop_sound();
        let p = CxPort(&self.cx);
        let mics = self.rig.recorders.mics();
        let mic = vd::pick_mic(&mics, &self.cx.voice_settings().mic);
        let cmd = p.record_cmd_for(&self.cx.voice_settings().record_cmd, mic);
        match self.rig.recorders.start(&cmd, MAX_RECORD_SECS as usize) {
            Ok(c) => {
                self.cap = Some((c, lock));
                self.peak = 0.0;
                p.record("voice.recorder.start", "");
                Ok(())
            }
            Err(e) => Err(format!("The microphone could not be opened: {e}")),
        }
    }

    fn stop(&mut self) {
        self.finish();
    }

    fn recording(&mut self) -> bool {
        self.cap.is_some()
    }

    fn recordings(&mut self) -> Vec<Recording> {
        recs::list(&self.folder()).into_iter().map(|e| Recording { name: e.name, secs: e.secs.round() as u32 }).collect()
    }

    fn play(&mut self, name: &str) -> Result<(), String> {
        if self.cap.is_some() {
            return Err("Stop recording first.".into());
        }
        if let Err(why) = (self.rig.output)() {
            log::info!("voice: no sound output: {why}");
            return Err("No sound output: choose where sound plays in Settings -> Sound.".into());
        }
        let wav = recs::read(&self.folder(), name)?;
        let sink: Arc<dyn Sink> = self.rig.sink.clone().unwrap_or_else(|| CxPort(&self.cx).speech_kit().recording_sink());
        self.stop_sound();
        match sink.play(&wav) {
            Ok(s) => {
                self.playing = Some((name.to_string(), s));
                Ok(())
            }
            Err(e) => Err(format!("It could not be played: {e}")),
        }
    }

    fn stop_play(&mut self) {
        self.stop_sound();
    }

    fn playing(&mut self) -> Option<String> {
        self.playing.as_ref().map(|(n, _)| n.clone())
    }

    fn rename(&mut self, name: &str, to: &str) -> Result<(), String> {
        let new = recs::rename(&self.folder(), name, to)?;
        if let Some((n, _)) = self.playing.as_mut() {
            if n == name {
                *n = new.clone();
            }
        }
        CxPort(&self.cx).record("voice.recorder.rename", &new);
        Ok(())
    }

    fn delete(&mut self, name: &str) -> Result<(), String> {
        if self.playing.as_ref().is_some_and(|(n, _)| n == name) {
            self.stop_sound();
        }
        recs::delete(&self.folder(), name)?;
        CxPort(&self.cx).record("voice.recorder.delete", name);
        Ok(())
    }

    fn poll(&mut self) -> Vec<RecEvent> {
        let mut out = std::mem::take(&mut self.own);
        if let Some((c, _)) = self.cap.as_mut() {
            let (alive, full, secs, level) = (c.is_alive(), c.is_full(), c.elapsed().as_secs(), c.level());
            self.peak = level.max(self.peak * 0.97);
            out.push(RecEvent::Level { level, peak: self.peak, secs: secs as u32 });
            if !alive || full || secs >= u64::from(MAX_RECORD_SECS) {
                // the program ended by itself or the five minutes are used: what was heard is kept
                self.finish();
                out.append(&mut self.own);
            }
        }
        let ended = self.playing.as_mut().and_then(|(n, s)| if s.is_playing() { None } else { Some((n.clone(), s.error())) });
        if let Some((name, err)) = ended {
            self.playing = None;
            match err {
                Some(e) => out.push(RecEvent::Failed(e)),
                None => out.push(RecEvent::PlayEnded(name)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::{cx_with_admin_store, temp_dir};
    use iyakki_voice_model::voicedesk::{Mic, Recorders};
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::sync::Mutex;
    use std::time::Duration;


    #[derive(Clone)]
    struct Cfg {
        pcm: Vec<i16>,
        secs: Arc<AtomicU64>,
        full: Arc<AtomicBool>,
        alive: Arc<AtomicBool>,
    }

    struct Cap(Cfg);
    impl Capture for Cap {
        fn level(&self) -> f32 {
            0.5
        }
        fn elapsed(&self) -> Duration {
            Duration::from_secs(self.0.secs.load(Ordering::SeqCst))
        }
        fn is_full(&self) -> bool {
            self.0.full.load(Ordering::SeqCst)
        }
        fn is_alive(&mut self) -> bool {
            self.0.alive.load(Ordering::SeqCst)
        }
        fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
            Ok(self.0.pcm.clone())
        }
    }

    struct Recs(Vec<Mic>, Cfg);
    impl Recorders for Recs {
        fn mics(&self) -> Vec<Mic> {
            self.0.clone()
        }
        fn product(&self) -> String {
            "Test".into()
        }
        fn start(&self, _cmd: &str, _max: usize) -> Result<Box<dyn Capture>, String> {
            Ok(Box::new(Cap(self.1.clone())))
        }
    }

    struct Held(Arc<AtomicBool>);
    impl Playing for Held {
        fn is_playing(&mut self) -> bool {
            !self.0.load(Ordering::SeqCst)
        }
        fn stop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    /// A speaker that keeps what it was given and plays until the test opens the gate.
    struct Speaker(Mutex<Vec<usize>>, Arc<AtomicBool>);
    impl Sink for Speaker {
        fn play(&self, wav: &[u8]) -> Result<Box<dyn Playing>, String> {
            self.0.lock().unwrap().push(wav.len());
            Ok(Box::new(Held(self.1.clone())))
        }
    }

    struct Bench {
        port: CoreRecorderPort,
        cfg: Cfg,
        speaker: Arc<Speaker>,
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    fn bench(tag: &str, mics: Vec<Mic>) -> Bench {
        let turn = super::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let cx = cx_with_admin_store(tag);
        let cfg = Cfg { pcm: iyakki_shared::voice::tone(300.0, 1200), secs: Arc::new(AtomicU64::new(2)), full: Arc::new(AtomicBool::new(false)), alive: Arc::new(AtomicBool::new(true)) };
        let speaker = Arc::new(Speaker(Mutex::new(vec![]), Arc::new(AtomicBool::new(false))));
        let rig = Rig { recorders: Arc::new(Recs(mics, cfg.clone())), sink: Some(speaker.clone()), output: Arc::new(|| Ok(())) };
        let port = CoreRecorderPort::with_rig(&cx, rig).in_dir(temp_dir(&format!("{tag}-recs")).join("Recordings"));
        Bench { port, cfg, speaker, _turn: turn }
    }

    fn usb() -> Mic {
        Mic { id: "plughw:1,0".into(), label: "USB".into(), usb: true }
    }

    /// A recorder like the core's seen from the screen program: it lists a microphone, keeps no sound, and notes every start.
    struct CoreLike(Vec<Mic>, Arc<Mutex<Vec<String>>>);
    impl Recorders for CoreLike {
        fn mics(&self) -> Vec<Mic> {
            self.0.clone()
        }
        fn product(&self) -> String {
            "Test".into()
        }
        fn keeps_sound(&self) -> bool {
            false
        }
        fn start(&self, _cmd: &str, _max: usize) -> Result<Box<dyn Capture>, String> {
            self.1.lock().unwrap().push("start".into());
            Err("must not be reached".into())
        }
    }

    /// KI-3990: on the screen program the sound stays in the core, so the recorder says so BEFORE anything records: no microphone opens, no empty file is made.
    #[test]
    fn a_recorder_whose_sound_stays_in_the_core_says_so_before_it_records_anything() {
        let turn = super::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let cx = cx_with_admin_store("rec-sdk-core-like");
        let calls = Arc::new(Mutex::new(vec![]));
        let rig = Rig { recorders: Arc::new(CoreLike(vec![usb()], calls.clone())), sink: None, output: Arc::new(|| Ok(())) };
        let mut port = CoreRecorderPort::with_rig(&cx, rig).in_dir(temp_dir("rec-sdk-core-like-recs").join("Recordings"));
        let e = port.start().unwrap_err();
        assert!(e.contains("cannot keep a sound file") && e.contains("Nothing was recorded"), "{e}");
        assert!(!port.recording() && calls.lock().unwrap().is_empty(), "no microphone was asked");
        assert!(MicLock::take(false).is_ok(), "the microphone was never taken");
        drop(turn);
    }

    #[test]
    fn nothing_records_until_asked_and_stop_writes_a_16_bit_wav_and_names_it() {
        let mut b = bench("rec-sdk-save", vec![usb()]);
        assert!(!b.port.recording() && b.port.poll().is_empty() && b.port.recordings().is_empty(), "opening records and lists nothing");
        b.port.start().unwrap();
        assert!(b.port.recording());
        assert!(matches!(b.port.poll()[0], RecEvent::Level { secs: 2, .. }), "the level and the seconds follow the microphone");
        b.port.stop();
        let saved = b.port.poll();
        let RecEvent::Saved(name) = &saved[0] else { panic!("{saved:?}") };
        assert!(name.starts_with("recording-"), "{name}");
        let list = b.port.recordings();
        assert_eq!(list.len(), 1);
        let bytes = std::fs::read(b.port.folder().join(format!("{name}.wav"))).unwrap();
        assert_eq!(iyakki_shared::voice::parse_wav(&bytes).unwrap().samples.len(), b.cfg.pcm.len());
        assert_eq!(&bytes[34..36], &16u16.to_le_bytes(), "16 bit");
    }

    #[test]
    fn five_minutes_or_a_program_that_ended_save_what_was_heard_by_themselves() {
        let mut b = bench("rec-sdk-limit", vec![usb()]);
        b.port.start().unwrap();
        b.cfg.full.store(true, Ordering::SeqCst);
        let ev = b.port.poll();
        assert!(ev.iter().any(|e| matches!(e, RecEvent::Saved(_))), "{ev:?}");
        assert!(!b.port.recording(), "the microphone is let go");
        b.cfg.full.store(false, Ordering::SeqCst);
        b.port.start().unwrap();
        b.cfg.alive.store(false, Ordering::SeqCst);
        assert!(b.port.poll().iter().any(|e| matches!(e, RecEvent::Saved(_))));
        assert_eq!(b.port.recordings().len(), 2);
    }

    #[test]
    fn a_machine_without_a_microphone_and_a_dictation_that_holds_it_are_refused_in_words() {
        let mut none = bench("rec-sdk-nomic", vec![]);
        let e = none.port.start().unwrap_err();
        assert!(!e.is_empty() && !none.port.recording(), "{e}");
        drop(none);
        let mut b = bench("rec-sdk-held", vec![usb()]);
        let held = MicLock::take(false).unwrap();
        assert!(b.port.start().unwrap_err().contains("Dictation"), "one microphone");
        assert!(MicLock::take(true).is_err());
        drop(held);
        b.port.start().unwrap();
        assert!(MicLock::take(false).unwrap_err().contains("recorder"), "the recorder holds it now");
        b.port.stop();
        assert!(MicLock::take(false).is_ok(), "stopping lets the microphone go");
    }

    /// F-SDK-9949 (test first): the shell's lock and the agent's lock are one microphone: a hold of either refuses the other, in words, and a drop lets it go.
    #[test]
    fn the_shells_lock_honours_the_agents_hold_and_the_agent_honours_the_shells() {
        let _t = TEST_MIC_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let agent = iyakki_shared::micgate::take(iyakki_shared::micgate::Holder::Recorder).unwrap();
        assert!(MicLock::take(false).unwrap_err().contains("recording"));
        drop(agent);
        let shell = MicLock::take(true).unwrap();
        assert!(iyakki_shared::micgate::take(iyakki_shared::micgate::Holder::Dictation).is_err(), "the agent side refuses while the recorder app holds the microphone");
        drop(shell);
        assert!(iyakki_shared::micgate::take(iyakki_shared::micgate::Holder::Dictation).is_ok());
        assert!(MicLock::take(true).is_ok(), "all let go");
    }

    #[test]
    fn play_rename_and_delete_work_on_the_files_with_the_name_rules() {
        let mut b = bench("rec-sdk-files", vec![usb()]);
        for _ in 0..2 {
            b.port.start().unwrap();
            b.port.stop();
            b.port.poll();
        }
        let names: Vec<String> = b.port.recordings().into_iter().map(|r| r.name).collect();
        assert_eq!(names.len(), 2);
        // playing: the speaker got the file; it ends when the sound ends
        b.port.play(&names[0]).unwrap();
        assert_eq!(b.port.playing().as_deref(), Some(names[0].as_str()));
        assert_eq!(b.speaker.0.lock().unwrap().len(), 1);
        b.speaker.1.store(true, Ordering::SeqCst);
        assert_eq!(b.port.poll(), vec![RecEvent::PlayEnded(names[0].clone())]);
        assert!(b.port.playing().is_none());
        // rename: a new name works, a taken name and a slash are refused, nothing is overwritten
        b.port.rename(&names[0], "meeting").unwrap();
        assert!(b.port.rename(&names[1], "meeting").unwrap_err().contains("already exists"));
        assert!(b.port.rename(&names[1], "../outside").is_err());
        assert!(b.port.folder().join("meeting.wav").is_file() && !b.port.folder().parent().unwrap().join("outside.wav").exists());
        // delete removes the file; a second delete says it is gone
        b.port.delete("meeting").unwrap();
        assert!(!b.port.folder().join("meeting.wav").exists());
        assert!(b.port.delete("meeting").unwrap_err().contains("gone"));
        assert_eq!(b.port.recordings().len(), 1);
    }

    #[test]
    fn no_sound_output_and_a_missing_file_are_sentences_and_the_recorder_does_not_play_while_recording() {
        let mut b = bench("rec-sdk-play-refuse", vec![usb()]);
        b.port.start().unwrap();
        assert!(b.port.play("x").unwrap_err().contains("Stop recording"));
        b.port.stop();
        assert!(b.port.play("no-such").is_err());
        b.port.rig.output = Arc::new(|| Err("no card".into()));
        b.port.start().unwrap();
        b.port.stop();
        let name = b.port.recordings()[0].name.clone();
        assert!(b.port.play(&name).unwrap_err().contains("No sound output"));
    }
    /// F-SDK-7481 (real part): the REAL Voice app (its chat tools, as the shell drives them) over the REAL recorder port, the real file rules and a real folder on disk. Only the
    /// microphone and the speaker are made up (no device here). A recording is a file whole, the name rules hold on disk, the microphone is let go at every end.
    /// Not covered: a real microphone and a real speaker.
    #[test]
    fn the_real_voice_app_records_renames_and_deletes_a_file_in_a_real_folder_through_its_tools() {
        let b = bench("rec-sdk-app-real", vec![usb()]);
        let folder = b.port.folder();
        let cx = cx_with_admin_store("rec-sdk-app-real-app");
        let Bench { port, speaker, _turn, .. } = b;
        let mut app = iyakki_app_voice::VoiceApp::new(Box::new(crate::apps::voice_sdk::CoreVoicePort::new(&cx))).with_recorder(Box::new(port));
        let run = |app: &mut iyakki_app_voice::VoiceApp, t: &str, a: &str| iyakki_ui_sdk::app::UiApp::run_tool(app, t, a);
        assert!(run(&mut app, "voice_rec_open", "{}").unwrap().contains("records nothing"));
        assert!(!folder.exists() || std::fs::read_dir(&folder).unwrap().count() == 0, "opening makes no file");
        assert!(run(&mut app, "voice_rec_stop", "{}").is_err(), "nothing records yet");
        assert!(run(&mut app, "voice_rec_start", "{}").unwrap().contains("Recording"));
        assert!(MicLock::take(false).is_err(), "the microphone is held while the app records");
        run(&mut app, "voice_rec_stop", "{}").unwrap();
        assert!(MicLock::take(false).is_ok(), "stopping let the microphone go");
        let files = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&folder).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
            v.sort();
            v
        };
        let made = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
            let f = files();
            if f.len() == 1 { Ok(f) } else { Err(format!("{f:?}")) }
        });
        assert!(made[0].starts_with("recording-") && made[0].ends_with(".wav"), "{made:?}");
        let bytes = std::fs::read(folder.join(&made[0])).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert!(iyakki_shared::voice::parse_wav(&bytes).unwrap().samples.len() > 1000, "the sound is in the file");
        let stem = made[0].trim_end_matches(".wav").to_string();
        // playing: the speaker is given the file's bytes, and a stop lets it go
        run(&mut app, "voice_rec_play", &format!("{{\"name\":\"{stem}\"}}")).unwrap();
        assert_eq!(speaker.0.lock().unwrap().as_slice(), [bytes.len()], "the speaker got the whole file");
        run(&mut app, "voice_rec_stop_play", "{}").unwrap();
        run(&mut app, "voice_rec_rename", &format!("{{\"name\":\"{stem}\",\"to\":\"meeting\"}}")).unwrap();
        assert_eq!(files(), ["meeting.wav"]);
        assert!(run(&mut app, "voice_rec_rename", "{\"name\":\"meeting\",\"to\":\"../outside\"}").is_err());
        assert!(!folder.parent().unwrap().join("outside.wav").exists(), "a name with a slash never leaves the folder");
        run(&mut app, "voice_rec_delete", "{\"name\":\"meeting\"}").unwrap();
        assert!(files().is_empty(), "{:?}", files());
        assert!(run(&mut app, "voice_rec_delete", "{\"name\":\"meeting\"}").is_err(), "a second delete says it is gone");
        drop(app);
    }
}
