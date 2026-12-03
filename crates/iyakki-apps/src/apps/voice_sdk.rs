//! VOICE (READ ALOUD) on the UI SDK, the shell's side: the app's `VoicePort` over the same services the usual VOICE screen uses (`voice_port.rs`: the person's voice right,
//! the voice desk with the reading voices and the consent card, the engines that speak, the story reader that plays the pieces, the sound output check and the audit
//! log). The app is the crate `iyakki-app-voice`; the tile that carries it is `sdk_apps::VoiceTile`, the person's choice under the id `voice` (`display_sdk_apps_set`
//! with app `voice`); the usual screen (`voice.rs` over `iyakki-tile-voice`) stays the default and has dictation, the recorder and My IYAKKI.

use std::sync::Arc;

use iyakki_agent_api::StoryReader;
use iyakki_shared::story::{Sink, Status, Synth};
use iyakki_shared::voice::SpeakOpts;
use iyakki_shared::voicedesk::{self as vd, ReadVoice};
use iyakki_tile_voice::port::VoicePort as Old;
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::voice::{Consent, LanguageNote, ReadState, Reading, VoiceChoice, VoicePort};
use iyakki_voice_model::voicedesk::{detect_language, language_warning};

use super::sample::CoreFilesPort;
use super::voice_port::CxPort;
use super::AppCx;

pub struct CoreVoicePort {
    cx: AppCx,
    /// The reader that plays the pieces (one for the life of the app, as the usual screen has).
    reader: Arc<dyn StoryReader>,
    /// The person's own files, for the file the person opens into the box (through the core, so its file rules hold).
    files: CoreFilesPort,
}

impl CoreVoicePort {
    pub fn new(cx: &AppCx) -> CoreVoicePort {
        CoreVoicePort { cx: cx.clone(), reader: crate::new_reader(), files: CoreFilesPort { core: cx.core.clone(), user: cx.session.user.clone() } }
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
        let sink: Arc<dyn Sink> = cx.voicedesk().command_sink(play_cmd).unwrap_or_else(|| Arc::new(iyakki_tile_voice::NotServedVoice));
        (cx.voicedesk().choice_synth(voice.engine.clone(), opts).unwrap_or_else(|| Arc::new(iyakki_tile_voice::NotServedVoice)), sink)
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

    fn files(&mut self) -> Option<&mut dyn FilesPort> {
        Some(&mut self.files)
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
        // the files are the core's: a file that is not there is refused in a sentence, never a raw error
        let e = p.files().unwrap().read_text("Documents/none-here.txt", 100).unwrap_err().sentence();
        assert!(!e.is_empty(), "{e}");
    }
}
