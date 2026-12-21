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
use iyakki_ui_sdk::assistant::{Choice, ToolSpec};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as SControl, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{EngineDraft, Secret, SttFound, VoicePort, VoiceState, VoiceStep, VoiceSwitch, VoiceTest, SPEECH_LANGS};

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
    /// Look for a speech-to-text server on this computer and pick one of its transcription models.
    PickStt,
    /// The card of speech engine `n` (a tap on it only says which one it is).
    Pick(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stt,
    /// The SDK model chooser over the transcription models found on this computer.
    SttPick,
    Tts,
    Commands,
}

pub struct Voice {
    port: Box<dyn VoicePort>,
    status: Status,
    open: Option<Open>,
    /// The language the voices and the test sentence are shown for (an index into [`SPEECH_LANGS`]).
    lang: usize,
    /// A look for local speech-to-text servers is running (read on the heartbeat).
    detecting: bool,
    /// What the last look found: the chooser's rows are `stt/<server>/<model>` and `stt/other`.
    found: Vec<SttFound>,
}

pub fn panel(port: Box<dyn VoicePort>) -> VoicePanel {
    let meta = Meta { id: "voice", aliases: &[], title: "Voice", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "VoicePort", deep_links: &["voice"], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Voice { port, status: None, open: None, lang: 0, detecting: false, found: Vec::new() })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("voice_assistant_status", "Say how the voice settings are: the engines, the switches, the speed. Changes nothing.", none, false),
        ToolSpec::new("voice_engine_status", "List the speech engines found on this computer, which one reads aloud and its voice, for one language. Changes nothing.", r#"{"type":"object","properties":{"language":{"type":"string"}}}"#, false),
        ToolSpec::new("voice_engine_set", "Choose the reading engine of this computer (its id, or automatic) and optionally its voice. The person approves first.", r#"{"type":"object","properties":{"engine":{"type":"string"},"voice":{"type":"string"},"language":{"type":"string"}},"required":["engine"]}"#, true),
        ToolSpec::new("voice_test_sentence", "Say the test sentence of a language with the engine that reads aloud, to hear it. The person approves first.", r#"{"type":"object","properties":{"language":{"type":"string"}}}"#, true),
        ToolSpec::new("voice_stt_detect", "Look for speech-to-text servers on this computer (a short fixed list of local ports: Lemonade, Ollama and other OpenAI-compatible servers) and list the transcription models each has with the address to use. Changes nothing.", none, false),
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
        self.engine_form_with(stt, None)
    }

    /// The engine form; `chosen` is the (address, model) of a model picked from a server found on this computer.
    fn engine_form_with(&self, stt: bool, chosen: Option<(&str, &str)>) -> ModalForm {
        let mut f = self.port.engine_form(stt);
        if let Some((url, model)) = chosen {
            f.kind = 0;
            f.target = url.into();
            f.model = model.into();
        }
        let kinds: &[&str] = if stt { &["HTTP endpoint (OpenAI-compatible)", "Local command"] } else { &["HTTP endpoint (OpenAI-compatible)", "Local command", "Browser voice"] };
        let hint = if stt { "http://127.0.0.1:PORT/v1/audio/transcriptions, or: whisper-cli -m model.bin -f {wav} -nt -np" } else { "piper -m voice.onnx -f {out}" };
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

    /// Start the look (it never blocks) and read it at once when the port answered already.
    fn look_for_stt(&mut self, m: &mut Modals<Kind>) {
        if self.detecting {
            return;
        }
        self.port.audit("settings.voice.stt.detect", "");
        if let Err(e) = self.port.start_detect_stt() {
            return self.say(false, e);
        }
        self.detecting = true;
        self.read_look(m);
    }

    /// The look has finished: the chooser over the models found, or the form with an honest line when there is nothing to pick.
    fn read_look(&mut self, m: &mut Modals<Kind>) {
        let Some(found) = self.port.take_detected_stt() else { return };
        self.detecting = false;
        let mut choices = Vec::new();
        for (i, srv) in found.iter().enumerate() {
            for (j, model) in srv.models.iter().enumerate() {
                choices.push(Choice { id: format!("stt/{i}/{j}"), label: format!("{} \u{b7} {model}", srv.name), provider: srv.name.clone(), name: model.clone(), ..Default::default() });
            }
        }
        if choices.is_empty() {
            let named: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
            let said = if named.is_empty() {
                "No speech-to-text server answered on this computer (looked at ports 13305, 8000, 8080 and 11434). Type the address of your server, or a command, yourself.".to_string()
            } else {
                format!("{} answered on this computer but lists no speech-to-text model. Type the address yourself, or add a Whisper model to the server first.", named.join(" and "))
            };
            self.found = found;
            m.open_form(Kind::Stt, self.engine_form_with(true, None));
            return self.say(false, said);
        }
        choices.push(Choice { id: "stt/other".into(), label: "Other \u{b7} type the address yourself".into(), provider: "Other".into(), name: "Other (type the address or a command yourself)".into(), ..Default::default() });
        let group = choices[0].provider.clone();
        self.found = found;
        if !m.model_pick(Kind::SttPick, "Speech-to-text model found on this computer", &choices, &group) {
            m.open_form(Kind::Stt, self.engine_form_with(true, None));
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
            "voice_stt_detect" => {
                if !self.detecting {
                    if let Err(e) = self.port.start_detect_stt() {
                        return Some(Err(e));
                    }
                    self.detecting = true;
                }
                let Some(found) = self.port.take_detected_stt() else { return Some(Ok("Still looking for speech-to-text servers on this computer; ask again in a moment.".into())) };
                self.detecting = false;
                let parts: Vec<String> = found.iter().map(|f| if f.models.is_empty() { format!("{} ({}): no speech-to-text model", f.name, f.base) } else { format!("{} ({}): {} -> {}", f.name, f.base, f.models.join(", "), f.url()) }).collect();
                self.found = found;
                Ok(if parts.is_empty() { "No speech-to-text server answered on this computer (looked at ports 13305, 8000, 8080 and 11434).".to_string() } else { parts.join("; ") })
            }
            "dictation_wording_status" => Ok(if self.port.state().fix_wording { "Dictated text is corrected by the assistant before it lands in the box." } else { "Dictated text is not corrected: it lands in the box as it was heard." }.to_string()),
            "voice_engine_set" | "voice_test_sentence" | "dictation_wording_set" => Err("This asks the person first, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, m: &mut Modals<Kind>) {
        if self.detecting {
            self.read_look(m);
        }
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
            Act::Pick(_) => {}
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
            // a speech-to-text engine that is not set yet starts with a look at this computer; one that is set opens its form as it was
            Act::Engine(true) if self.port.engine_form(true).target.is_empty() => self.look_for_stt(m),
            Act::PickStt => self.look_for_stt(m),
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
            Kind::SttPick => Ok(String::new()),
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

    fn picked(&mut self, k: Kind, id: &str, m: &mut Modals<Kind>) {
        if k != Kind::SttPick {
            return;
        }
        let at = id.strip_prefix("stt/").and_then(|r| r.split_once('/')).and_then(|(i, j)| Some((i.parse::<usize>().ok()?, j.parse::<usize>().ok()?)));
        let chosen = at.and_then(|(i, j)| self.found.get(i).and_then(|s| Some((s.url(), s.models.get(j)?.clone(), s.name.clone()))));
        match chosen {
            Some((url, model, name)) => {
                m.open_form(Kind::Stt, self.engine_form_with(true, Some((&url, &model))));
                self.say(true, format!("{model} on {name}: check the address and Save. A server on this computer needs no key."));
            }
            None => m.open_form(Kind::Stt, self.engine_form_with(true, None)),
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
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy().or_else(|| self.detecting.then(|| "Looking for a speech-to-text server on this computer".to_string())));
        y = ink.para(c, 0.0, y, w, &s.status, iyakki_ui_sdk::size::TypeRole::Body, if s.ready { Tone::Good } else { Tone::Bad }, iyakki_ui_sdk::canvas::TextStyle::Bold);
        if !s.may_use && !admin {
            y = note(c, ink, y, w, "Voice is not enabled for your account: the tests are off.");
        }
        // one row per setting, one control at the right: a switch, the value (a tap opens the form or goes to the next value) or a chevron
        let pick = |admin: bool, title: &str, sub: &str, value: String, a: Act, acts: &mut Acts<Act>| if admin { SRow::new(title, sub, SControl::Choice(value), acts.reg(a)) } else { SRow::new(title, sub, SControl::Value(value), 0) };
        let sw = |admin: bool, title: &str, sub: &str, on: bool, which: VoiceSwitch, acts: &mut Acts<Act>| if admin { SRow::new(title, sub, SControl::Switch(on), acts.reg(Act::Switch(which))) } else { SRow::new(title, sub, SControl::Value(on_off(on).into()), 0) };
        let mut stt = vec![pick(admin, "Speech-to-text engine", "Turns what you say into text.", s.stt.clone(), Act::Engine(true), acts), SRow::new("Microphone", "", SControl::Value(s.mic.clone()), 0)];
        stt.push(SRow::new("Test the microphone", "Records a moment and plays it back.", SControl::Chevron, acts.reg(Act::Test(VoiceTest::Mic))));
        stt.push(SRow::new("Test speech to text", "", SControl::Chevron, acts.reg(Act::Test(VoiceTest::Stt))));
        if admin {
            stt.push(SRow::new("Pick a local speech model", "Looks on this computer for Lemonade and other servers and lists their Whisper models.", SControl::Chevron, acts.reg(Act::PickStt)));
            stt.push(SRow::new("Clear speech-to-text", "Forget the engine and its key.", SControl::Chevron, acts.reg(Act::Clear(true))));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Speech to text", stt));
        let mut lis = vec![sw(admin, "Send at once", "Send the dictation when it ends.", s.auto_send, VoiceSwitch::AutoSend, acts), sw(admin, "End after a pause", "Stop listening by itself after a pause.", s.auto_stop, VoiceSwitch::AutoStop, acts)];
        if s.auto_stop {
            lis.push(pick(admin, "Pause length", "How long a pause ends a dictation.", format!("{:.1} s", s.pause_ms as f32 / 1000.0), Act::Step(VoiceStep::Pause), acts));
        }
        lis.push(sw(admin, "Keep listening", "Listen again after each answer.", s.keep_listening, VoiceSwitch::KeepListening, acts));
        lis.push(sw(admin, "Correct my wording", "Tidy the text before it is sent.", s.fix_wording, VoiceSwitch::FixWording, acts));
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Dictation", lis));
        let mut tts = vec![pick(admin, "Text-to-speech engine", "Reads text aloud.", s.tts.clone(), Act::Engine(false), acts), sw(admin, "Read replies aloud", "Say the assistant's answers.", s.speak_replies, VoiceSwitch::SpeakReplies, acts)];
        tts.push(pick(admin, "Speaking speed", "", format!("{}%", s.speed_pct), Act::Step(VoiceStep::Speed), acts));
        tts.push(pick(admin, "Highlight", "What is lit while reading aloud.", s.highlight.to_lowercase(), Act::Step(VoiceStep::Highlight), acts));
        tts.push(sw(admin, "Word timing from sound", "Time the lit word from the sound, not by estimate.", s.align_words, VoiceSwitch::AlignWords, acts));
        tts.push(SRow::new("Test the speaker", "", SControl::Chevron, acts.reg(Act::Test(VoiceTest::Speaker))));
        if admin {
            tts.push(SRow::new("Clear text-to-speech", "Forget the engine and its key.", SControl::Chevron, acts.reg(Act::Clear(false))));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Reading aloud", tts));
        let hs = self.port.host_speech(self.lang);
        if hs.enabled {
            // the speech engines found on this computer: a card each, its state in words
            y = ink.para(c, 0.0, y, w, "Speech engines on this computer", TypeRole::Large, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
            if hs.scanning {
                y = note(c, ink, y, w, "Still looking for speech engines on this computer\u{2026}");
            }
            if hs.engines.is_empty() && !hs.scanning {
                y = note(c, ink, y, w, "No speech engine was found. Install one (Piper or espeak) and press Look again, or open the voice helper in your browser.");
            }
            for (n, e) in hs.engines.iter().enumerate() {
                let body = acts.reg(Act::Pick(n));
                let mut badges = Vec::new();
                if e.chosen {
                    badges.push(("chosen".to_string(), BadgeTone::Accent));
                }
                let spec = CardSpec {
                    name: e.label.clone(),
                    badges,
                    state: format!("{}. {}", if e.usable { "Ready" } else { "Not usable" }, e.line),
                    tone: if e.usable { CTone::Good } else { CTone::Muted },
                    switch: None,
                    body,
                    buttons: Vec::new(),
                    menu: 0,
                    menu_items: Vec::new(),
                    menu_open: false,
                    expanded: false,
                    focused: e.chosen,
                    details: Vec::new(),
                    progress: None,
                };
                y = cards::draw(ci, c, 0.0, y, w, &spec);
            }
            let mut r = vec![
                pick(admin, "Reading engine", "Which engine on this computer reads aloud.", hs.engine.clone(), Act::NextEngine, acts),
                pick(admin, "Voice", &format!("{} to choose from.", hs.voices), hs.voice.clone(), Act::NextVoice, acts),
                SRow::new("Language", "The voices and the test sentence are shown for it.", SControl::Choice(hs.lang.clone()), acts.reg(Act::NextLang)),
                SRow::new("Test sentence", &hs.sentence, SControl::Chevron, acts.reg(Act::SpeakTest)),
                SRow::new("Look again", "Look for speech engines on this computer.", SControl::Chevron, acts.reg(Act::Recheck)),
            ];
            if let Some(h) = &hs.helper {
                r.push(SRow::new(if h == "not open" { "Open the voice helper" } else { "Disconnect the voice helper" }, &format!("Voice helper in the browser: {h}."), SControl::Chevron, acts.reg(Act::Helper)));
            }
            y = rows::draw(ci, c, 0.0, y, w, &Group::new("Reading engine and voice", r));
        }
        let mut cm = vec![SRow::new("Commands", &format!("record: {}  play: {}", s.record_cmd, s.play_cmd), if admin { SControl::Chevron } else { SControl::Value(String::new()) }, if admin { acts.reg(Act::Commands) } else { 0 })];
        cm.truncate(1);
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Microphone and speaker commands", cm));
        let other = vec![
            SRow::new("Wake phrase (experimental)", "Off by default. Experimental.", SControl::Chevron, acts.reg(Act::Open("voicewake"))),
            SRow::new("Gemini voice (experimental)", "Experimental. Sends nothing until you say yes.", SControl::Chevron, acts.reg(Act::Open("geminivoice"))),
            SRow::new("Alexa", "Amazon's assistant.", SControl::Chevron, acts.reg(Act::Open("alexa"))),
        ];
        rows::draw(ci, c, 0.0, y, w, &Group::new("More voice pages", other))
    }
}
