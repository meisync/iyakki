//! VOICE (READ ALOUD) on the UI SDK, the shell's side: the app's `VoicePort` over the same services the usual VOICE screen uses (`voice_port.rs`: the person's voice right,
//! the voice desk with the reading voices and the consent card, the engines that speak, the story reader that plays the pieces, the sound output check and the audit
//! log). The app is the crate `iyakki-app-voice`; the tile that carries it is `sdk_apps::VoiceTile`, the only VOICE since F-SDK-7703 (the older tile `iyakki-tile-voice` is deleted; no switch).

use std::sync::Arc;

use iyakki_agent_api::StoryReader;
use iyakki_shared::story::{Sink, Status, Synth};
use iyakki_shared::voice::SpeakOpts;
use iyakki_shared::voicedesk::{self as vd, ReadVoice};
use super::voice_types::VoicePort as Old;

use iyakki_ui_sdk::pickfile::PickerPort;
use iyakki_ui_sdk::voice::{Consent, LanguageNote, ReadState, Reading, VoiceChoice, VoicePort};
use iyakki_voice_model::voicedesk::{detect_language, language_warning};

use super::pick_port::CorePicker;
use super::voice_port::CxPort;
use super::AppCx;

pub struct CoreVoicePort {
    cx: AppCx,
    /// The reader that plays the pieces (one for the life of the app, as the usual screen has).
    reader: Arc<dyn StoryReader>,
    /// F-SDK-9970c: the last level asked and when (the bars ask on every drawn frame; the core is asked at most every 50 ms).
    level: Option<(std::time::Instant, f32)>,
}

impl CoreVoicePort {
    pub fn new(cx: &AppCx) -> CoreVoicePort {
        CoreVoicePort { cx: cx.clone(), reader: crate::new_reader(), level: None }
    }

    /// F-SDK-9970c: how loud the sound being read is now, 0 to 1, from the reader's own audio (the core's reader answers the same through its `level` call in the UI program).
    /// Zero unless the reader is playing; a value outside 0 to 1 is cut to it.
    pub fn read_level(&mut self) -> f32 {
        if let Some((at, v)) = self.level {
            if at.elapsed() < std::time::Duration::from_millis(50) {
                return v;
            }
        }
        let v = self.reader.level();
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        self.level = Some((std::time::Instant::now(), v));
        v
    }

    /// Tests: let the cached level go stale at once (instead of sleeping past the 50 ms cache).
    #[cfg(test)]
    pub fn expire_level_for_test(&mut self) {
        self.level = None;
    }

    /// Tests: put another reader in place of the real one.
    #[cfg(test)]
    pub fn set_reader_for_test(&mut self, r: Arc<dyn StoryReader>) {
        self.reader = r;
        self.level = None;
    }

    fn voice(&self, id: &str) -> Option<ReadVoice> {
        CxPort(&self.cx).voicedesk().read_voices().into_iter().find(|v| v.id == id)
    }

    /// The speech engine and the speaker for `voice` at `speed`, chosen as the usual screen chooses them.
    fn plan(&self, voice: &ReadVoice, speed: f32) -> (Arc<dyn Synth>, Arc<dyn Sink>) {
        let cx = CxPort(&self.cx);
        let opts = SpeakOpts { voice: voice.voice.clone(), speed, lang: None };
        if cx.speaks_directly(&voice.engine) {
            if let Some(d) = cx.direct_voice(&voice.engine) {
                return (d.synth(), d.sink(None, None, speed));
            }
        }
        let v = cx.voice_settings();
        let path = std::env::var("PATH").unwrap_or_default();
        let play_cmd = cx.player_command(&v.play_cmd, &path).unwrap_or(v.play_cmd.clone());
        let sink: Arc<dyn Sink> = cx.voicedesk().command_sink(play_cmd).unwrap_or_else(|| Arc::new(super::voice_types::NotServedVoice));
        (cx.voicedesk().choice_synth(voice.engine.clone(), opts).unwrap_or_else(|| Arc::new(super::voice_types::NotServedVoice)), sink)
    }
}

impl CoreVoicePort {
    /// Play sound that is already made (the sound saved with a story, F-SDK-7450): the reader takes the pieces and the synth that serves them from the file, and the
    /// speaker is the usual command player of the voice settings, so no voice has to be set up. Nothing starts without a speaker. To remove: delete this method.
    pub fn play_saved(&mut self, chunks: Vec<iyakki_story_model::Chunk>, synth: Arc<dyn Synth>) -> Result<(), String> {
        if chunks.is_empty() {
            return Err("The saved sound has no pieces to play.".into());
        }
        let cx = CxPort(&self.cx);
        let v = cx.voice_settings();
        let path = std::env::var("PATH").unwrap_or_default();
        let play_cmd = cx.player_command(&v.play_cmd, &path).unwrap_or(v.play_cmd.clone());
        let sink: Arc<dyn Sink> = cx.voicedesk().command_sink(play_cmd).ok_or("There is no way to play sound on this computer.")?;
        self.reader.set_speed(1.0);
        self.reader.start(chunks, 0, false, "saved-audio", synth, sink);
        cx.record("voice.play_saved", "the sound saved with a story");
        Ok(())
    }
}

impl Drop for CoreVoicePort {
    fn drop(&mut self) {
        // the app is closed: what it reads stops
        self.reader.stop();
    }
}

impl VoicePort for CoreVoicePort {
    fn allowed(&mut self) -> bool {
        let p = CxPort(&self.cx);
        if p.voice_allowed() {
            return true;
        }
        p.record("voice.denied", "read");
        false
    }

    fn voices(&mut self) -> Vec<VoiceChoice> {
        CxPort(&self.cx).voicedesk().read_voices().into_iter().map(|v| VoiceChoice { takes_speed: v.takes_speed(), id: v.id, label: v.label, source: v.source }).collect()
    }

    fn sound_output(&mut self) -> Result<(), String> {
        (CxPort(&self.cx).rig().output)()
    }

    fn consent(&mut self, voice: &str) -> Option<Consent> {
        let v = self.voice(voice)?;
        CxPort(&self.cx).voicedesk().consent_text(&v.engine, false).map(|(dest, text)| Consent { server: dest.server, text })
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        let p = CxPort(&self.cx);
        p.record("voice.remote_ok", server);
        p.allow_speech_server(server)
    }

    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
        let v = self.voice(voice).ok_or("No reading voice is set up yet.")?;
        let pieces = CxPort(&self.cx).voicedesk().pieces(text);
        if pieces.is_empty() {
            return Err("There is nothing to say in this text (only addresses or marks).".into());
        }
        let n = pieces.len();
        let (synth, sink) = self.plan(&v, speed);
        self.reader.set_speed(speed);
        self.reader.start(pieces, from.min(n - 1), false, &vd::voice_key(&v, speed), synth, sink);
        if from == 0 {
            CxPort(&self.cx).record("voice.read", &format!("{} characters with {}", text.chars().count(), v.id));
        }
        Ok(n)
    }

    fn read_state(&mut self) -> ReadState {
        let s = self.reader.snapshot();
        let status = match s.status {
            Status::Idle => Reading::Idle,
            Status::Buffering => Reading::Buffering,
            Status::Playing => Reading::Playing,
            Status::Paused => Reading::Paused,
            Status::Done => Reading::Done,
            Status::Failed(e) => Reading::Failed(e),
        };
        ReadState { status, chunk: s.chunk, chunks: s.chunks, fraction: s.fraction, range: s.range }
    }

    fn read_pause(&mut self) {
        self.reader.pause();
    }

    fn read_resume(&mut self) {
        self.reader.resume();
    }

    fn read_stop(&mut self) {
        self.reader.stop();
    }

    fn language_note(&mut self, text: &str, voice: &str) -> Option<LanguageNote> {
        let hint = detect_language(text)?;
        let v = self.voice(voice);
        Some(LanguageNote { name: hint.name.to_string(), warning: language_warning(text, v.as_ref()) })
    }

    fn clipboard_paste(&mut self) -> Option<String> {
        crate::ui::clipboard::paste()
    }

    fn picker(&mut self) -> Option<Box<dyn PickerPort>> {
        Some(Box::new(CorePicker::new(self.cx.core.clone(), &self.cx.session.user, iyakki_app_voice::ID)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::VoiceTile;
    use crate::apps::App;

    #[test]
    fn the_port_judges_the_voice_right_lists_voices_and_has_nothing_playing_until_asked() {
        let cx = crate::apps::tests::cx_with_admin_store("voice-sdk-port");
        let mut p = CoreVoicePort::new(&cx);
        assert_eq!(p.read_state().status, Reading::Idle, "nothing starts by itself");
        let _ = p.voices();
        assert!(p.read_start("Hello.", "no-such-voice", 1.0, 0).is_err(), "an unknown voice is refused in words");
        assert!(p.consent("no-such-voice").is_none());
        p.read_stop();
    }

    #[test]
    fn the_tile_opens_the_voice_app_and_names_it_like_the_usual_screen() {
        let t = VoiceTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Voice", false));
    }

    /// F-SDK-7481 and F-SDK-7482 (test first): the app the tile makes for a person has the recorder and My IYAKKI as well as Dictate, so their buttons show on a device.
    #[test]
    fn the_app_the_tile_makes_has_dictate_the_recorder_and_my_iyakki() {
        let cx = crate::apps::tests::cx_with_admin_store("voice-sdk-made");
        // one page is open at a time, so each page is tried on an app of its own
        assert!(crate::apps::sdk_apps::make_voice(&cx, "admin").has_dictate());
        assert!(crate::apps::sdk_apps::make_voice(&cx, "admin").open_recorder().is_ok(), "the recorder page opens (nothing records until Record is pressed)");
        assert!(crate::apps::sdk_apps::make_voice(&cx, "admin").open_mine().is_ok(), "the My IYAKKI page opens (the microphone stays closed until Talk)");
    }

    #[test]
    fn the_port_notices_the_language_with_the_voice_desks_own_rule_and_opens_files_through_the_persons_folders() {
        let cx = crate::apps::tests::cx_with_admin_store("voice-sdk-lang");
        let mut p = CoreVoicePort::new(&cx);
        // a text in the Tamil script is Tamil whatever voice is asked about; an unknown voice cannot be warned about
        let tamil = "\u{0B87}\u{0BA4}\u{0BC1} \u{0B92}\u{0BB0}\u{0BC1} \u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD} \u{0BB5}\u{0BBE}\u{0B95}\u{0BCD}\u{0B95}\u{0BBF}\u{0BAF}\u{0BAE}\u{0BCD}";
        let n = p.language_note(tamil, "no-such-voice").unwrap();
        assert_eq!((n.name.as_str(), n.warning), ("Tamil", None));
        assert_eq!(p.language_note("Too few", "x"), None, "too few letters to tell");
        // the files are the core's: with no file chosen the door refuses in a sentence, never a raw error
        let e = p.picker().unwrap().take_text(100).unwrap_err().sentence();
        assert!(!e.is_empty(), "{e}");
    }

    /// F-SDK-9965 (test first): READ ALOUD holds no files port. Its chooser door lists for the chooser, tells the core the person's choice, and the app takes THAT file once: a file nobody chose
    /// cannot be taken, and another app's choice is not its own.
    #[test]
    fn the_voice_door_hands_over_the_chosen_file_once_and_never_one_that_was_not_chosen() {
        let mut cx = crate::apps::tests::cx_with_admin_store("voice-sdk-pick");
        let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let tree = core.file_tree_fake();
        tree.put_file(&user, "Documents/story.txt", "Once upon a time.");
        tree.put_file(&user, "Documents/private.txt", "not chosen");
        let mut p = CoreVoicePort::new(&cx);
        let mut door = p.picker().unwrap();
        assert!(door.browse("Documents").unwrap().entries.iter().any(|e| e.name == "story.txt"), "the chooser lists for the person");
        assert!(door.take_text(100).is_err(), "nothing chosen yet");
        let info = door.grant("Documents/story.txt").unwrap();
        assert_eq!((info.name.as_str(), info.size), ("story.txt", 17));
        // another app's door (the same person) cannot take it
        assert!(cx.core.files().pick_take_text(&user, "sample", 100).is_err());
        assert_eq!(door.take_text(100).unwrap().text, "Once upon a time.");
        assert!(door.take_text(100).is_err(), "the second take is refused");
        // a path the person never chose is not reachable through the door
        assert!(door.take_text(100).is_err());
        assert!(door.grant("../etc/passwd").is_err() && door.grant("Documents").is_err());
    }
}
