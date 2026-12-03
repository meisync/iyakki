//! Settings -> Voice as a `SettingsPanel` (deep link `tab:voice`, and the item `voice`): speech to text and text to speech. An administrator chooses the
//! engines (an HTTP endpoint, a local command or, for reading aloud, the browser's voice; an API key goes to the port once as a [`Secret`], typed in a masked
//! field, never audited or drawn), the microphone and speaker commands, the switches (send at once, end a dictation by itself after a pause, keep
//! listening, correct my wording, read replies aloud, time the lit word from the sound) and the speaking speed and highlight. Anyone whose account may use
//! voice tests the microphone, the speaker and speech to text; each test is a job the port runs and the page reads on every beat, and is audited as
//! `voice.test`. A person without the permission is refused and audited as `voice.denied`. The wake phrase, Gemini voice and Alexa have their own pages.
//! Keys: `s` and `v` the engines, `c` the commands, `a`, `u`, `K`, `W`, `r`, `w` the switches, `U`, `f`, `h` the steps, `S` and `V` clear an engine, `m`, `p`,
//! `t` the tests, `e` the reading engine among the ones found on this computer, `g` its voice, `l` the language the voices and the test sentence are shown
//! for, `k` look for the engines again, `y` say the test sentence, `o` open or close the voice helper in the browser.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{admin_only, line, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{EngineDraft, Secret, VoicePort, VoiceState, VoiceStep, VoiceSwitch, VoiceTest, SPEECH_LANGS};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "microphone speech voice stt tts speak listen recording speaker dictation pause speed highlight engine whisper piper command echo wording";

pub type VoicePanel = Pg<Voice>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Engine(bool),
    Clear(bool),
    Commands,
    Switch(VoiceSwitch),
    Step(VoiceStep),
    Test(VoiceTest),
    Open(&'static str),
    /// The next reading engine of this computer, the next voice, the next language, look again, say the test sentence, the voice helper.
    NextEngine,
    NextVoice,
    NextLang,
    Recheck,
    SpeakTest,
    Helper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stt,
    Tts,
    Commands,
}

pub struct Voice {
    port: Box<dyn VoicePort>,
    status: Status,
    open: Option<Open>,
    /// The language the voices and the test sentence are shown for (an index into [`SPEECH_LANGS`]).
    lang: usize,
}

pub fn panel(port: Box<dyn VoicePort>) -> VoicePanel {
    let meta = Meta { id: "voice", aliases: &[], title: "Voice", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "VoicePort", deep_links: &["voice"], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Voice { port, status: None, open: None, lang: 0 })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("voice_assistant_status", "Say how the voice settings are: the engines, the switches, the speed. Changes nothing.", none, false),
        ToolSpec::new("voice_engine_status", "List the speech engines found on this computer, which one reads aloud and its voice, for one language. Changes nothing.", r#"{"type":"object","properties":{"language":{"type":"string"}}}"#, false),
        ToolSpec::new("voice_engine_set", "Choose the reading engine of this computer (its id, or automatic) and optionally its voice. The person approves first.", r#"{"type":"object","properties":{"engine":{"type":"string"},"voice":{"type":"string"},"language":{"type":"string"}},"required":["engine"]}"#, true),
        ToolSpec::new("voice_test_sentence", "Say the test sentence of a language with the engine that reads aloud, to hear it. The person approves first.", r#"{"type":"object","properties":{"language":{"type":"string"}}}"#, true),
        ToolSpec::new("dictation_wording_status", "Say whether dictated text is corrected by the assistant before it lands in the box. Changes nothing.", none, false),
        ToolSpec::new("dictation_wording_set", "Switch the correction of dictated wording on or off. The person approves first.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
    ]
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

impl Voice {
    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    fn engine_form(&self, stt: bool) -> ModalForm {
        let f = self.port.engine_form(stt);
        let kinds: &[&str] = if stt { &["HTTP endpoint (OpenAI-compatible)", "Local command"] } else { &["HTTP endpoint (OpenAI-compatible)", "Local command", "Browser voice"] };
        let hint = if stt { "whisper-cli -m model.bin -f {wav} -nt -np" } else { "piper -m voice.onnx -f {out}" };
        let m = ModalForm::new(A_MODAL, if stt { "Speech-to-text engine" } else { "Text-to-speech engine" })
            .choice("Type", kinds, f.kind.min(kinds.len() - 1), "")
            .text("URL or command", &f.target, hint)
            .text("Model (HTTP only)", &f.model, if stt { "whisper-1, tiny.en, ..." } else { "tts-1, kokoro, ..." })
            .secret("API key (optional, HTTP only)", if f.has_key { "leave empty to keep the current key" } else { "stored in the system vault" });
        if stt {
            m.text("Language hint (optional)", &f.extra, "en")
        } else {
            m.text("Voice (optional)", &f.extra, "alloy, nova, ...")
        }
    }

    fn switched(&mut self, w: VoiceSwitch, m: &mut Modals<Kind>) {
        let _ = m;
        let on = match self.port.toggle(w) {
            Ok(on) => on,
            Err(e) => return self.say(false, e),
        };
        let said = match w {
            VoiceSwitch::AutoSend => format!("Send at once is {}.", on_off(on)),
            VoiceSwitch::AutoStop => (if on { "Dictation now ends by itself after a pause." } else { "Dictation now ends only when you stop it." }).to_string(),
            VoiceSwitch::KeepListening => (if on { "Keep listening is on: after each pause the text is written and it listens again until Stop." } else { "Keep listening is off." }).to_string(),
            VoiceSwitch::FixWording => {
                self.port.audit("voice.fixwording", on_off(on));
                (if on { "Correct my wording is on: dictated text is tidied by the chat assistant before it lands in the box." } else { "Correct my wording is off." }).to_string()
            }
            VoiceSwitch::SpeakReplies => format!("Read replies aloud is {}.", on_off(on)),
            VoiceSwitch::AlignWords => (if on { "Word timing: from the sound (speech-to-text matches the read words when a server is there)." } else { "Word timing: estimated." }).to_string(),
        };
        self.say(true, said);
    }

    fn stepped(&mut self, w: VoiceStep) {
        match self.port.step(w) {
            Err(e) => self.say(false, e),
            Ok(v) => match w {
                VoiceStep::Pause => {
                    self.port.audit("settings.voice.pause", &v);
                    self.say(true, format!("A pause of {:.1} s ends a dictation.", v.parse::<f32>().unwrap_or(0.0) / 1000.0));
                }
                VoiceStep::Speed => {
                    self.port.audit("settings.voice.speed", &v);
                    self.say(true, format!("Speaking speed {v}%."));
                }
                VoiceStep::Highlight => {
                    self.port.audit("settings.voice.highlight", &v);
                    self.say(true, format!("While reading aloud: highlight {}.", v.to_lowercase()));
                }
            },
        }
    }
}

impl Body for Voice {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the three readings (the voice settings, the speech engines found here for the language on show, whether dictated wording is corrected). Choosing
    /// the reading engine, saying the test sentence and switching the correction ask the person first, so the core's own tools of the same names do those.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "voice_assistant_status" => {
                let s = self.port.state();
                let on = |b: bool| if b { "on" } else { "off" };
                Ok(format!(
                    "{} Speech-to-text: {}. Reading engine: {}. Send when I stop: {}. Stop on a pause: {}. Keep listening: {}. Correct dictated wording: {}. Speak replies: {}. Align words: {}. A pause of {} ms ends a dictation. Reading speed {}%. Highlight: {}. Microphone: {}. This account {} use the microphone and the speaker.",
                    s.status,
                    s.stt,
                    s.tts,
                    on(s.auto_send),
                    on(s.auto_stop),
                    on(s.keep_listening),
                    on(s.fix_wording),
                    on(s.speak_replies),
                    on(s.align_words),
                    s.pause_ms,
                    s.speed_pct,
                    s.highlight,
                    s.mic,
                    if s.may_use { "may" } else { "may not" }
                ))
            }
            "voice_engine_status" => {
                let h = self.port.host_speech(self.lang);
                if !h.enabled {
                    return Some(Ok("Looking for speech engines is not allowed in this build.".into()));
                }
                let engines: Vec<String> = h.engines.iter().map(|e| format!("{} ({}): {}{}", e.label, e.id, e.line, if e.chosen { " [chosen]" } else if e.usable { "" } else { " [cannot be used]" })).collect();
                Ok(format!("Language {}. Reads now: {}. Voice: {} ({} voices). {}{}", h.lang, h.engine, h.voice, h.voices, if engines.is_empty() { "No engine was found.".to_string() } else { engines.join("; ") }, if h.scanning { " The look is still running." } else { "" }))
            }
            "dictation_wording_status" => Ok(if self.port.state().fix_wording { "Dictated text is corrected by the assistant before it lands in the box." } else { "Dictated text is not corrected: it lands in the box as it was heard." }.to_string()),
            "voice_engine_set" | "voice_test_sentence" | "dictation_wording_set" => Err("This asks the person first, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, _m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            self.result(r);
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            's' => Act::Engine(true),
            'v' => Act::Engine(false),
            'c' => Act::Commands,
            'a' => Act::Switch(VoiceSwitch::AutoSend),
            'u' => Act::Switch(VoiceSwitch::AutoStop),
            'K' => Act::Switch(VoiceSwitch::KeepListening),
            'W' => Act::Switch(VoiceSwitch::FixWording),
            'r' => Act::Switch(VoiceSwitch::SpeakReplies),
            'w' => Act::Switch(VoiceSwitch::AlignWords),
            'U' => Act::Step(VoiceStep::Pause),
            'f' => Act::Step(VoiceStep::Speed),
            'h' => Act::Step(VoiceStep::Highlight),
            'S' => Act::Clear(true),
            'V' => Act::Clear(false),
            'm' => Act::Test(VoiceTest::Mic),
            'p' => Act::Test(VoiceTest::Speaker),
            't' => Act::Test(VoiceTest::Stt),
            'e' => Act::NextEngine,
            'g' => Act::NextVoice,
            'l' => Act::NextLang,
            'k' => Act::Recheck,
            'y' => Act::SpeakTest,
            'o' => Act::Helper,
            _ => return None,
        })
    }

    fn open_item(&mut self, _item: &str, _m: &mut Modals<Kind>) {
        // the item `voice` only asks for this page
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        match a {
            Act::Open(p) => self.open = Some(Open::Tab(p.into())),
            Act::Test(t) => {
                if !self.port.state().may_use {
                    self.port.audit("voice.denied", "test");
                    return self.say(false, "Voice is not enabled for your account.");
                }
                self.port.audit("voice.test", &t.key().to_string());
                if let Err(e) = self.port.start_test(t) {
                    self.say(false, e);
                }
            }
            Act::NextLang => self.lang = (self.lang + 1) % SPEECH_LANGS.len(),
            Act::Recheck => {
                self.port.audit("voice.recheck", "");
                let r = self.port.recheck_engines();
                self.result(r);
            }
            Act::SpeakTest => {
                if !self.port.state().may_use {
                    self.port.audit("voice.denied", "speak");
                    return self.say(false, "Voice is not enabled for your account.");
                }
                self.port.audit("voice.test", "speak");
                if let Err(e) = self.port.start_speak_test(self.lang) {
                    self.say(false, e);
                }
            }
            Act::Helper => {
                if !self.port.state().may_use {
                    self.port.audit("voice.denied", "helper");
                    return self.say(false, "Voice is not enabled for your account.");
                }
                let h = self.port.host_speech(self.lang).helper;
                let r = self.port.toggle_helper();
                if r.is_ok() {
                    self.port.audit("voice.helper", if h.as_deref() == Some("not open") { "opened" } else { "disconnected" });
                }
                self.result(r);
            }
            _ if !admin_only(&*self.port, &mut self.status, "Voice") => {}
            Act::NextEngine => {
                let r = self.port.cycle_engine(self.lang);
                if let Ok(said) = &r {
                    self.port.audit("settings.voice.tts", said);
                }
                self.result(r);
            }
            Act::NextVoice => {
                let r = self.port.cycle_voice(self.lang);
                if let Ok(said) = &r {
                    self.port.audit("settings.voice.tts", said);
                }
                self.result(r);
            }
            Act::Engine(stt) => m.open_form(if stt { Kind::Stt } else { Kind::Tts }, self.engine_form(stt)),
            Act::Clear(stt) => {
                let r = self.port.clear_engine(stt);
                if r.is_ok() {
                    self.port.audit(if stt { "settings.voice.stt" } else { "settings.voice.tts" }, "cleared");
                }
                self.result(r);
            }
            Act::Commands => {
                let s = self.port.state();
                m.open_form(Kind::Commands, ModalForm::new(A_MODAL, "Microphone and speaker commands").text("Record command (raw 16 kHz mono S16_LE on stdout)", &s.record_cmd, "arecord -q -f S16_LE -r 16000 -c 1 -t raw").required().text("Play command (WAV on stdin)", &s.play_cmd, "aplay -q").required());
            }
            Act::Switch(w) => self.switched(w, m),
            Act::Step(w) => self.stepped(w),
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes the voice engines.".into());
        }
        match k {
            Kind::Commands => {
                let said = self.port.save_commands(&f.value(0), &f.value(1))?;
                self.port.audit("settings.voice.commands", "");
                Ok(said)
            }
            Kind::Stt | Kind::Tts => {
                let stt = k == Kind::Stt;
                let d = EngineDraft { stt, kind: f.choice_of(0), target: f.value(1), model: f.value(2), key: Secret::new(&f.raw(3)), extra: f.value(4) };
                let said = self.port.save_engine(&d)?;
                self.port.audit(if stt { "settings.voice.stt" } else { "settings.voice.tts" }, if !stt && d.kind == 2 { "browser" } else { "" });
                Ok(said)
            }
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(if s.ready { s.status } else { "No speech engine is ready".to_string() })
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s: VoiceState = self.port.state();
        let admin = self.port.is_admin();
        let st = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        y = ink.para(c, 0.0, y, w, &s.status, iyakki_ui_sdk::size::TypeRole::Body, if s.ready { Tone::Good } else { Tone::Bad }, iyakki_ui_sdk::canvas::TextStyle::Bold);
        if !s.may_use && !admin {
            y = note(c, ink, y, w, "Voice is not enabled for your account: the tests are off.");
        }
        y = line(c, ink, y, w, "Speech to text", &s.stt, Tone::Text);
        y = line(c, ink, y, w, "Text to speech", &s.tts, Tone::Text);
        y = line(c, ink, y, w, "Microphone", &s.mic, Tone::Text);
        y = line(c, ink, y, w, "Send at once", on_off(s.auto_send), Tone::Text);
        y = line(c, ink, y, w, "End a dictation after a pause", &if s.auto_stop { format!("on, {:.1} s", s.pause_ms as f32 / 1000.0) } else { "off".to_string() }, Tone::Text);
        y = line(c, ink, y, w, "Keep listening", on_off(s.keep_listening), Tone::Text);
        y = line(c, ink, y, w, "Correct my wording", on_off(s.fix_wording), Tone::Text);
        y = line(c, ink, y, w, "Read replies aloud", on_off(s.speak_replies), Tone::Text);
        y = line(c, ink, y, w, "Speed and highlight", &format!("{}%, {}", s.speed_pct, s.highlight.to_lowercase()), Tone::Text);
        y = line(c, ink, y, w, "Word timing", if s.align_words { "from the sound" } else { "estimated" }, Tone::Text);
        y = line(c, ink, y, w, "Commands", &format!("record: {}  play: {}", s.record_cmd, s.play_cmd), Tone::Muted);
        let hs = self.port.host_speech(self.lang);
        if hs.enabled {
            y = ink.para(c, 0.0, y, w, "Speech engines on this computer", TypeRole::Body, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
            if hs.scanning {
                y = note(c, ink, y, w, "Still looking for speech engines on this computer\u{2026}");
            }
            if hs.engines.is_empty() && !hs.scanning {
                y = note(c, ink, y, w, "No speech engine was found. Install one (Piper or espeak) and press Look again, or open the voice helper in your browser.");
            }
            for e in &hs.engines {
                let mark = if e.usable { "\u{25cf}" } else { "\u{25cb}" };
                let chosen = if e.chosen { "  (chosen)" } else { "" };
                y = ink.para(c, 0.0, y, w, &format!("{mark} {} \u{b7} {}{chosen}", e.label, e.line), TypeRole::Small, if e.usable { Tone::Good } else { Tone::Muted }, iyakki_ui_sdk::canvas::TextStyle::Regular);
            }
            y = line(c, ink, y, w, &format!("Reading in {}", hs.lang), &format!("{} \u{b7} voice {} ({} to choose from)", hs.engine, hs.voice, hs.voices), Tone::Text);
            y = line(c, ink, y, w, "Test sentence", &hs.sentence, Tone::Muted);
            if let Some(h) = &hs.helper {
                y = line(c, ink, y, w, "Voice helper in the browser", h, Tone::Text);
            }
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            b.push(("Speech-to-text engine".into(), acts.reg(Act::Engine(true)), true));
            b.push(("Text-to-speech engine".into(), acts.reg(Act::Engine(false)), true));
            b.push(("Commands".into(), acts.reg(Act::Commands), false));
            if hs.enabled {
                b.push((format!("Reading engine: {}", hs.engine), acts.reg(Act::NextEngine), false));
                b.push((format!("Voice: {}", hs.voice), acts.reg(Act::NextVoice), false));
            }
            b.push(("Clear speech-to-text".into(), acts.reg(Act::Clear(true)), false));
            b.push(("Clear text-to-speech".into(), acts.reg(Act::Clear(false)), false));
            for (label, sw) in [("Send at once", VoiceSwitch::AutoSend), ("End after a pause", VoiceSwitch::AutoStop), ("Keep listening", VoiceSwitch::KeepListening), ("Correct my wording", VoiceSwitch::FixWording), ("Read replies aloud", VoiceSwitch::SpeakReplies), ("Word timing from sound", VoiceSwitch::AlignWords)] {
                b.push((label.into(), acts.reg(Act::Switch(sw)), false));
            }
            b.push(("Pause length".into(), acts.reg(Act::Step(VoiceStep::Pause)), false));
            b.push(("Speaking speed".into(), acts.reg(Act::Step(VoiceStep::Speed)), false));
            b.push(("Highlight".into(), acts.reg(Act::Step(VoiceStep::Highlight)), false));
        }
        b.push(("Test the microphone".into(), acts.reg(Act::Test(VoiceTest::Mic)), false));
        b.push(("Test the speaker".into(), acts.reg(Act::Test(VoiceTest::Speaker)), false));
        b.push(("Test speech to text".into(), acts.reg(Act::Test(VoiceTest::Stt)), false));
        if hs.enabled {
            b.push((format!("Language: {}", hs.lang), acts.reg(Act::NextLang), false));
            b.push(("Look again".into(), acts.reg(Act::Recheck), false));
            b.push(("Say the test sentence".into(), acts.reg(Act::SpeakTest), false));
            if let Some(h) = &hs.helper {
                b.push((if h == "not open" { "Open the voice helper".to_string() } else { "Disconnect the voice helper".to_string() }, acts.reg(Act::Helper), false));
            }
        }
        b.push(("Wake phrase (experimental)".into(), acts.reg(Act::Open("voicewake")), false));
        b.push(("Gemini voice (experimental)".into(), acts.reg(Act::Open("geminivoice")), false));
        b.push(("Alexa".into(), acts.reg(Act::Open("alexa")), false));
        ink.buttons(c, 0.0, y, w, &b)
    }
}
