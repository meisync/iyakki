//! Dictate on the UI SDK (F-SDK-1051): record the person's voice with a clear indicator (a level meter and the seconds against the five minute limit), turn it into
//! text in a box the person can edit, keep listening after each pause when asked, and tidy the wording with the person's own model when asked ("Correct my wording"; the
//! words as heard are replaced only while the person has not edited them). Recording starts only when the person presses Record (or a chat tool that asks first), never by
//! itself; a card asks first when the speech or the text would go to a machine not agreed to yet. The app opens no microphone, starts no speech engine and talks to no
//! server: all of it is the [`DictatePort`]'s. Esc while recording cancels and keeps nothing.

use iyakki_ui_sdk::assist::{AssistEvent, Revise, MAX_INSTRUCTION, UNDO_DEPTH};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::dictate::{DictateEvent, DictatePort, EndReason, Mic, EMPTY_LIMIT, MAX_RECORD_SECS, MAX_TRANSCRIPT, NOISE_STOP};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

const A_D_BACK: u32 = 7001;
const A_D_RECORD: u32 = 7002;
const A_D_STOP: u32 = 7003;
const A_D_CANCEL: u32 = 7004;
const A_D_MIC: u32 = 7005;
const A_D_KEEP: u32 = 7006;
const A_D_FIX: u32 = 7007;
const A_D_COPY: u32 = 7008;
const A_D_COPY_CLEAR: u32 = 7009;
const A_D_CLEAR: u32 = 7010;
const A_D_DISMISS: u32 = 7011;
const A_D_LEVEL: u32 = 7012;
const A_D_SHORTER: u32 = 7013;
const A_D_FORMAL: u32 = 7014;
const A_D_TRANSLATE: u32 = 7015;
const A_D_LANG: u32 = 7016;
const A_D_SEND: u32 = 7017;
const A_D_APPLY: u32 = 7018;
const A_D_DISCARD: u32 = 7019;
const A_D_UNDO: u32 = 7020;
const A_D_ORIGINAL: u32 = 7021;
const A_D_READBACK: u32 = 7022;
/// Say an instruction / Stop listening (F-SDK-7701).
const A_D_SAY: u32 = 7023;
const A_D_INS: u32 = 7400;
const A_D_DLG: u32 = 7100;
const A_D_TEXT: u32 = 7200;
const A_D_SCROLL: u32 = 7300;

const BOTH_SIDES: f32 = 2.0;
const BOX_ROWS: usize = 8;
const MESSAGE_LINES: usize = 3;
/// The most lines of a proposal drawn (the whole text is still applied).
const PROPOSAL_LINES: usize = 12;
const PERCENT: f32 = 100.0;
/// The meter falls to this share of its value at every beat, so a short sound can be seen.
const FALL: f32 = 0.85;
/// The most seconds shown in one minute.
const MINUTE: u32 = 60;

enum Modal {
    None,
    Consent(Dialog),
    Mics(Dialog, Vec<Mic>),
    /// The text would go to a model on a machine not agreed to yet.
    AssistConsent(Dialog),
    /// The language Translate uses.
    Lang(Dialog, Vec<String>),
}

/// What was sent to the assistant: the instruction, the characters that were sent and where they sit in the transcript (None: all of it).
#[derive(Clone)]
struct Asked {
    what: Revise,
    range: Option<(usize, usize)>,
    sent: String,
}

/// A proposal on the table: nothing has changed until Apply.
struct Proposal {
    asked: Asked,
    text: String,
}

/// What the page asks the app to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Stay,
    Close,
    /// Read back: this transcript goes to Read aloud.
    ReadBack(String),
}

pub struct DictatePage {
    text: MultiLine,
    mics: Vec<Mic>,
    mic: Option<String>,
    recording: bool,
    transcribing: bool,
    secs: u32,
    level: f32,
    peak: f32,
    keep: bool,
    fix: bool,
    msg: Option<(String, bool)>,
    modal: Modal,
    /// The chunks as heard, to be replaced by their correction while the person has not edited them.
    heard: Vec<(usize, String)>,
    last_end: Option<EndReason>,
    scroll: ScrollArea,
    /// The machine the card asked about, kept until the person answers.
    pending_server: Option<String>,
    /// Recordings with no words in a row while keeping on listening.
    empty_streak: u32,
    // ---- the Assistant pane (F-SDK-3607)
    has_assist: bool,
    ins: MultiLine,
    langs: Vec<String>,
    lang: String,
    working: Option<Asked>,
    proposal: Option<Proposal>,
    undo: Vec<String>,
    /// (as heard, as corrected) of the chunks the corrector changed and the person has not edited.
    corrected: Vec<(String, String)>,
    original_shown: bool,
    wait_consent: Option<(String, Asked)>,
    readback: Option<String>,
    /// The assistant can listen for one spoken instruction (F-SDK-7701), it is listening now, and the card about the speech engine waits for a yes to start it.
    has_say: bool,
    listening: bool,
    say_pending: bool,
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let on = "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}";
    vec![
        ToolSpec::new("voice_dictate_status", "Say what Dictate is doing: recording or not, the seconds, the microphone, the settings and how long the transcript is", none, false),
        ToolSpec::new("voice_dictate_open", "Open the Dictate page (it records nothing until Record is pressed)", none, false),
        ToolSpec::new("voice_dictate_start", "Start recording the person's voice into the transcript; a speech engine on another machine asks the person first", none, true),
        ToolSpec::new("voice_dictate_stop", "Stop recording and turn what was said into text (keep true, the default) or throw it away (keep false)", "{\"type\":\"object\",\"properties\":{\"keep\":{\"type\":\"boolean\"}}}", false),
        ToolSpec::new("voice_dictate_mic_set", "Choose the microphone by its id (see voice_dictate_status), or auto for the first one found", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("voice_dictate_keep_set", "Turn Keep listening on or off: after each pause the text is written and it listens again until Stop", on, true),
        ToolSpec::new("voice_dictate_fix_set", "Turn Correct my wording on or off: each chunk is tidied by the person's own model (the text goes to it)", on, true),
        ToolSpec::new("voice_dictate_copy", "Put the transcript in the person's copy slot (clear true also empties it)", "{\"type\":\"object\",\"properties\":{\"clear\":{\"type\":\"boolean\"}}}", true),
        ToolSpec::new("voice_dictate_revise", "Ask the person's own model to revise the transcript (or the selected part): kind shorter, formal, translate (with language) or say (with instruction); it only proposes, nothing changes until voice_dictate_apply", "{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"},\"language\":{\"type\":\"string\"},\"instruction\":{\"type\":\"string\"}},\"required\":[\"kind\"]}", true),
        ToolSpec::new("voice_dictate_say", "Listen with the microphone for ONE spoken instruction and put its words in the Assistant's instruction line for the person to check and send (it is not sent by this); a speech engine on another machine asks the person first", none, true),
        ToolSpec::new("voice_dictate_apply", "Apply the proposal on the table to the transcript (Undo brings the old words back)", none, true),
        ToolSpec::new("voice_dictate_discard", "Throw the proposal on the table away; the transcript stays as it is", none, false),
        ToolSpec::new("voice_dictate_undo", "Undo the last applied revision", none, true),
        ToolSpec::new("voice_dictate_original", "Show the words as heard instead of the corrected ones, or the corrected ones again", none, true),
        ToolSpec::new("voice_dictate_readback", "Send the transcript to Read aloud, which reads it with the chosen voice", none, true),
        ToolSpec::new("voice_dictate_text_set", "Replace the transcript with this text", "{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}", true),
    ]
}

impl DictatePage {
    pub fn open(port: &mut dyn DictatePort) -> DictatePage {
        let mut text = MultiLine::new(A_D_TEXT, "Transcript");
        text.enter = EnterMode::Newline;
        text.min_rows = BOX_ROWS;
        text.max_rows = BOX_ROWS;
        text.set_max(MAX_TRANSCRIPT);
        text.placeholder = "Press Record and speak; the words appear here and you can edit them".into();
        let mut ins = MultiLine::new(A_D_INS, "Instruction for the assistant");
        ins.enter = EnterMode::Send;
        ins.min_rows = 1;
        ins.max_rows = 3;
        ins.set_max(MAX_INSTRUCTION);
        ins.placeholder = "Type an instruction, e.g. make it sound polite".into();
        let has_say = port.assist().is_some_and(|a| a.can_listen());
        let (has_assist, langs) = match port.assist() {
            Some(a) => (true, a.languages()),
            None => (false, Vec::new()),
        };
        let lang = langs.iter().find(|l| l.as_str() == "English").or(langs.first()).cloned().unwrap_or_default();
        DictatePage { has_assist, ins, langs, lang, working: None, proposal: None, undo: Vec::new(), corrected: Vec::new(), original_shown: false, wait_consent: None, readback: None, text, mics: port.mics(), mic: None, recording: port.recording(), transcribing: false, secs: 0, level: 0.0, peak: 0.0, keep: port.keep_listening(), fix: port.fix_wording(), msg: None, modal: Modal::None, heard: Vec::new(), last_end: None, scroll: ScrollArea::new(A_D_SCROLL), pending_server: None, empty_streak: 0, has_say, listening: false, say_pending: false }
    }

    // ---- what a test or a tool reads
    pub fn is_recording(&self) -> bool {
        self.recording
    }
    pub fn is_transcribing(&self) -> bool {
        self.transcribing
    }
    pub fn transcript(&self) -> String {
        self.text.text()
    }
    pub fn set_transcript(&mut self, t: &str) {
        self.text.set(t);
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn level(&self) -> f32 {
        self.level
    }
    pub fn seconds(&self) -> u32 {
        self.secs
    }
    pub fn keeps_listening(&self) -> bool {
        self.keep
    }
    pub fn fixes_wording(&self) -> bool {
        self.fix
    }
    pub fn in_dialog(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }
    pub fn mic_name(&self) -> String {
        self.mic.as_ref().and_then(|id| self.mics.iter().find(|m| &m.id == id)).map_or("Automatic".to_string(), |m| m.name.clone())
    }

    pub fn has_assistant(&self) -> bool {
        self.has_assist
    }
    pub fn proposal(&self) -> Option<&str> {
        self.proposal.as_ref().map(|p| p.text.as_str())
    }
    /// Is the page listening for one spoken instruction (F-SDK-7701)?
    pub fn is_listening(&self) -> bool {
        self.listening
    }
    /// What is in the instruction line.
    pub fn instruction(&self) -> String {
        self.ins.text()
    }
    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
    pub fn shows_original(&self) -> bool {
        self.original_shown
    }
    pub fn language(&self) -> &str {
        &self.lang
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.msg = Some((t.into(), ok));
    }

    // ---- acts

    /// Press Record: the port judges the rights, the microphone and the engine; a machine not agreed to yet asks first.
    pub fn record(&mut self, port: &mut dyn DictatePort) -> Result<(), String> {
        if self.recording || self.transcribing {
            return Err("It is already recording.".into());
        }
        if self.listening {
            return Err("The microphone is listening for an instruction. Press Stop listening first.".into());
        }
        port.ready()?;
        if let Some(c) = port.consent() {
            self.modal = Modal::Consent(Dialog::ask(A_D_DLG, "Send your speech to another machine?", &c.text, "Yes, send it", false));
            self.pending_server = Some(c.server);
            return Ok(());
        }
        self.begin(port)
    }

    /// Say an instruction (F-SDK-7701): listen for ONE spoken instruction and put its words in the instruction line, for the person to check and send. The microphone is the
    /// one dictation uses; a speech engine on a machine not agreed to yet asks first. Nothing is sent to the model by this.
    pub fn say_instruction(&mut self, port: &mut dyn DictatePort) -> Result<(), String> {
        if !self.has_assist {
            return Err("This VOICE has no assistant for the transcript.".into());
        }
        if !self.has_say {
            return Err("Spoken instructions are not available here.".into());
        }
        if self.listening {
            return Err("It is already listening for an instruction.".into());
        }
        if self.recording || self.transcribing {
            return Err("Stop the dictation first: the microphone is in use.".into());
        }
        port.ready()?;
        if let Some(c) = port.consent() {
            self.modal = Modal::Consent(Dialog::ask(A_D_DLG, "Send your speech to another machine?", &c.text, "Yes, send it", false));
            self.pending_server = Some(c.server);
            self.say_pending = true;
            return Ok(());
        }
        self.begin_say(port)
    }

    fn begin_say(&mut self, port: &mut dyn DictatePort) -> Result<(), String> {
        port.assist().ok_or("This VOICE has no assistant for the transcript.")?.listen()?;
        self.listening = true;
        self.text.set_focus(false);
        self.say("Listening for one instruction. Say it, then pause (or press Stop listening).", true);
        Ok(())
    }

    /// Stop listening: what was heard is kept (its words come with the next poll).
    fn stop_say(&mut self, port: &mut dyn DictatePort) {
        if self.listening {
            if let Some(a) = port.assist() {
                a.stop_listening();
            }
        }
    }

    fn begin(&mut self, port: &mut dyn DictatePort) -> Result<(), String> {
        port.start()?;
        self.recording = true;
        self.secs = 0;
        self.level = 0.0;
        self.peak = 0.0;
        self.last_end = None;
        self.msg = None;
        self.text.set_focus(false);
        Ok(())
    }

    pub fn stop(&mut self, port: &mut dyn DictatePort, keep: bool) {
        if !self.recording {
            return;
        }
        port.stop(keep);
        self.recording = false;
        if keep {
            self.transcribing = true;
            self.last_end = Some(EndReason::Stop);
        } else {
            self.say("Recording cancelled. Nothing was kept.", true);
        }
    }

    pub fn set_keep(&mut self, port: &mut dyn DictatePort, on: bool) -> Result<(), String> {
        port.set_keep_listening(on)?;
        self.keep = on;
        self.say(if on { "Keep listening is on: after each pause the text is written and it listens again until you press Stop." } else { "Keep listening is off: each dictation ends on its pause." }, true);
        Ok(())
    }

    pub fn set_fix(&mut self, port: &mut dyn DictatePort, on: bool) -> Result<(), String> {
        port.set_fix_wording(on)?;
        self.fix = on;
        self.say(if on { "Correct my wording is on: each chunk goes to your own model to be tidied; the words as heard stay until it answers." } else { "Correct my wording is off." }, true);
        Ok(())
    }

    pub fn choose_mic(&mut self, port: &mut dyn DictatePort, id: Option<&str>) -> Result<(), String> {
        if self.recording {
            return Err("Stop recording before you change the microphone.".into());
        }
        port.choose_mic(id)?;
        self.mic = id.map(str::to_string);
        Ok(())
    }

    pub fn copy(&mut self, port: &mut dyn DictatePort, clear: bool) -> Result<usize, String> {
        let t = self.text.text();
        if t.trim().is_empty() {
            return Err("There is nothing to copy yet.".into());
        }
        port.copy_text(&t);
        let n = t.chars().count();
        if clear {
            self.text.clear();
            self.heard.clear();
        }
        self.say(format!("Copied {n} characters{}.", if clear { " and cleared the transcript" } else { "" }), true);
        Ok(n)
    }

    // ---- the Assistant pane

    /// The characters of the transcript the assistant would be sent: the selection, or all of it.
    fn source(&self) -> (Option<(usize, usize)>, String) {
        match self.text.selection() {
            Some((a, b)) => (Some((a, b)), self.text.selected_text().unwrap_or_default()),
            None => (None, self.text.text()),
        }
    }

    /// Ask the assistant to revise the transcript (or the selected part). It only proposes; the text goes to a machine not agreed to yet only after a yes.
    pub fn revise(&mut self, port: &mut dyn DictatePort, what: Revise) -> Result<(), String> {
        if !self.has_assist {
            return Err("This VOICE has no assistant for the transcript.".into());
        }
        if self.recording {
            return Err("Stop recording first.".into());
        }
        if self.working.is_some() {
            return Err("The assistant is still working on the last ask.".into());
        }
        let (range, sent) = self.source();
        if sent.trim().is_empty() {
            return Err("There is no text to revise yet.".into());
        }
        if let Revise::Say(s) = &what {
            if s.trim().is_empty() {
                return Err("Type what the assistant should do first.".into());
            }
            if s.chars().count() > MAX_INSTRUCTION {
                return Err(format!("An instruction holds at most {MAX_INSTRUCTION} characters."));
            }
        }
        let asked = Asked { what, range, sent };
        let consent = port.assist().and_then(|a| a.consent());
        if let Some(c) = consent {
            self.modal = Modal::AssistConsent(Dialog::ask(A_D_DLG, "Send your text to another machine?", &c.text, "Yes, send it", false));
            self.wait_consent = Some((c.server, asked));
            return Ok(());
        }
        self.send(port, asked)
    }

    fn send(&mut self, port: &mut dyn DictatePort, asked: Asked) -> Result<(), String> {
        let a = port.assist().ok_or("This VOICE has no assistant for the transcript.")?;
        a.ask(&asked.what, &asked.sent)?;
        self.say(format!("Asked the assistant: {}. Nothing changes until you press Apply.", asked.what.label()), true);
        self.proposal = None;
        self.working = Some(asked);
        Ok(())
    }

    /// Put the proposal into the transcript (only over the words that were sent: if they changed meanwhile, nothing is replaced).
    pub fn apply(&mut self) -> Result<(), String> {
        let p = self.proposal.take().ok_or("There is no proposal to apply.")?;
        let full: Vec<char> = self.text.text().chars().collect();
        let (a, b) = p.asked.range.unwrap_or((0, full.len()));
        let now: String = full.get(a..b.min(full.len())).map(|c| c.iter().collect()).unwrap_or_default();
        if now != p.asked.sent {
            return Err("The text changed while the assistant worked, so the proposal was thrown away. Ask again.".into());
        }
        let before = self.text.text();
        let mut out: String = full[..a].iter().collect();
        out.push_str(&p.text);
        out.extend(full[b..].iter());
        if out.chars().count() > MAX_TRANSCRIPT {
            self.proposal = Some(p);
            return Err(format!("The transcript holds at most {MAX_TRANSCRIPT} characters."));
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.text.set(&out);
        self.heard.clear();
        self.corrected.clear();
        self.original_shown = false;
        self.say(format!("Applied: {}. Undo brings the old words back.", p.asked.what.label()), true);
        Ok(())
    }

    pub fn discard(&mut self) -> Result<(), String> {
        if self.proposal.take().is_none() {
            return Err("There is no proposal to throw away.".into());
        }
        self.say("Proposal thrown away. The transcript is as it was.", true);
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), String> {
        if self.recording {
            return Err("Stop recording first.".into());
        }
        let t = self.undo.pop().ok_or("There is nothing to undo.")?;
        self.text.set(&t);
        self.heard.clear();
        self.corrected.clear();
        self.original_shown = false;
        self.say("Undone: the words before the revision are back.", true);
        Ok(())
    }

    /// Show the words as heard in place of the corrected ones, or the corrected ones again.
    pub fn toggle_original(&mut self) -> Result<(), String> {
        let mut t = self.text.text();
        let mut changed = 0;
        for (heard, fixed) in &self.corrected {
            let (from, to) = if self.original_shown { (heard, fixed) } else { (fixed, heard) };
            if t.contains(from.as_str()) {
                t = t.replacen(from.as_str(), to, 1);
                changed += 1;
            }
        }
        if changed == 0 {
            return Err("No corrected words are left to switch (an edit of yours is kept).".into());
        }
        self.text.set(&t);
        self.original_shown = !self.original_shown;
        self.say(if self.original_shown { "Showing the words as heard." } else { "Showing the corrected words." }, true);
        Ok(())
    }

    pub fn read_back(&mut self) -> Result<(), String> {
        let t = self.text.text();
        if t.trim().is_empty() {
            return Err("There is nothing to read back yet.".into());
        }
        if self.recording {
            return Err("Stop recording first.".into());
        }
        self.readback = Some(t);
        Ok(())
    }

    fn open_langs(&mut self) {
        let refs: Vec<&str> = self.langs.iter().map(String::as_str).collect();
        self.modal = Modal::Lang(Dialog::choose(A_D_DLG, "Translate into", &refs), self.langs.clone());
    }

    fn assist_poll(&mut self, port: &mut dyn DictatePort) {
        let Some(a) = port.assist() else { return };
        for ev in a.poll() {
            match ev {
                AssistEvent::Proposal(text) => {
                    if let Some(asked) = self.working.take() {
                        self.say("The assistant has a proposal. Nothing changes until you press Apply.", true);
                        self.proposal = Some(Proposal { asked, text });
                    }
                }
                AssistEvent::Heard(words) => {
                    self.listening = false;
                    let t: String = words.trim().chars().take(MAX_INSTRUCTION).collect();
                    self.ins.set(&t);
                    self.text.set_focus(false);
                    self.ins.set_focus(true);
                    self.say("Instruction heard. Check it in the instruction line, then press Send instruction (it has not run).", true);
                }
                AssistEvent::Failed(e) => {
                    if self.listening {
                        self.listening = false;
                    } else {
                        self.working = None;
                    }
                    self.say(e, false);
                }
            }
        }
    }

    /// Add heard words to the transcript (a space between chunks) and remember them for the correction.
    fn append(&mut self, n: usize, words: &str) {
        let mut t = self.text.text();
        if !t.is_empty() && !t.ends_with(char::is_whitespace) {
            t.push(' ');
        }
        t.push_str(words);
        self.text.set(&t);
        self.heard.push((n, words.to_string()));
    }

    /// One heartbeat: what the port finished.
    pub fn tick(&mut self, port: &mut dyn DictatePort) {
        for ev in port.poll() {
            match ev {
                DictateEvent::Level { level, peak, secs } => {
                    self.level = level.max(self.level * FALL);
                    self.peak = peak;
                    self.secs = secs;
                }
                DictateEvent::Ended(why) => {
                    self.recording = false;
                    self.transcribing = true;
                    self.last_end = Some(why);
                    match why {
                        EndReason::Limit => self.say("Reached the five minute limit; turning what was said into text.", true),
                        EndReason::Noise => self.say(NOISE_STOP, false),
                        _ => {}
                    }
                }
                DictateEvent::Text { n, text } => {
                    self.transcribing = false;
                    self.empty_streak = 0;
                    self.append(n, &text);
                    self.listen_again(port);
                }
                DictateEvent::NoWords => {
                    self.transcribing = false;
                    if self.keep && self.last_end == Some(EndReason::Pause) {
                        // noise that ended a recording and gave no words: listen again without a word, and stop with one plain line after a few in a row
                        self.empty_streak += 1;
                        if self.empty_streak >= EMPTY_LIMIT {
                            self.empty_streak = 0;
                            self.say(NOISE_STOP, false);
                        } else {
                            self.listen_again(port);
                        }
                    } else if self.last_end != Some(EndReason::Noise) {
                        self.say("No words were heard. Speak closer to the microphone and try again.", false);
                    }
                }
                DictateEvent::Failed(e) => {
                    self.transcribing = false;
                    self.say(e, false);
                }
                DictateEvent::Fixed { n, text } => {
                    let heard = self.heard.iter().find(|(i, _)| *i == n).map(|(_, h)| h.clone());
                    let t = self.text.text();
                    match heard.filter(|h| t.contains(h.as_str())) {
                        Some(h) => {
                            self.text.set(&t.replacen(&h, &text, 1));
                            self.corrected.push((h, text));
                        }
                        None => self.say("Kept your edit: the corrected wording was not put over it.", true),
                    }
                }
                DictateEvent::FixFailed { why, .. } => self.say(format!("The words stay as heard: {why}"), false),
            }
        }
        if self.recording && !port.recording() {
            self.recording = false;
        }
        self.assist_poll(port);
    }

    /// With Keep listening on, a recording that ended on a pause is followed by the next one at once (never after Stop, the limit or noise).
    fn listen_again(&mut self, port: &mut dyn DictatePort) {
        if self.keep && self.last_end == Some(EndReason::Pause) {
            if let Err(e) = self.begin(port) {
                self.say(e, false);
            }
        }
    }

    // ---- events

    fn dialog_event(&mut self, port: &mut dyn DictatePort, ev: &UiEvent) {
        let asking = matches!(self.modal, Modal::Consent(_) | Modal::AssistConsent(_));
        let d = match &mut self.modal {
            Modal::Consent(d) | Modal::Mics(d, _) | Modal::AssistConsent(d) | Modal::Lang(d, _) => d,
            Modal::None => return,
        };
        let r = match ev {
            UiEvent::Key(UiKey::Char('y')) if asking => DialogEvent::Answer("confirm".into()),
            UiEvent::Key(UiKey::Char('n')) if asking => DialogEvent::Cancel,
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
            UiEvent::Wheel(n) => {
                d.wheel(*n);
                DialogEvent::None
            }
            UiEvent::Pointer(p) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match (r, modal) {
            (DialogEvent::Answer(id), Modal::Consent(_)) if id == "confirm" => {
                if let Some(server) = self.pending_server.take() {
                    if let Err(e) = port.allow_server(&server) {
                        self.say(e, false);
                        return;
                    }
                }
                let r = if std::mem::take(&mut self.say_pending) { self.begin_say(port) } else { self.begin(port) };
                if let Err(e) = r {
                    self.say(e, false);
                }
            }
            (DialogEvent::Answer(id), Modal::AssistConsent(_)) if id == "confirm" => {
                if let Some((server, asked)) = self.wait_consent.take() {
                    let r = match port.assist() {
                        Some(a) => a.allow_server(&server),
                        None => Err("This VOICE has no assistant for the transcript.".to_string()),
                    };
                    if let Err(e) = r.and_then(|_| self.send(port, asked)) {
                        self.say(e, false);
                    }
                }
            }
            (DialogEvent::Answer(id), Modal::Lang(_, langs)) => {
                if let Some(l) = Dialog::choice_of(&id).and_then(|n| langs.get(n)) {
                    self.lang = l.clone();
                }
            }
            (DialogEvent::Answer(id), Modal::Mics(_, mics)) => {
                if let Some(n) = Dialog::choice_of(&id) {
                    let pick = if n == 0 { None } else { mics.get(n - 1).map(|m| m.id.clone()) };
                    if let Err(e) = self.choose_mic(port, pick.as_deref()) {
                        self.say(e, false);
                    }
                }
            }
            (DialogEvent::None, m) => self.modal = m,
            (DialogEvent::Answer(_) | DialogEvent::Cancel, _) => {
                self.say_pending = false;
                self.pending_server = None;
                self.wait_consent = None;
            }
            (_, m) => self.modal = m,
        }
    }

    fn open_mics(&mut self, port: &mut dyn DictatePort) {
        self.mics = port.mics();
        let mut labels: Vec<String> = vec!["Automatic (the first one found)".to_string()];
        labels.extend(self.mics.iter().map(|m| m.name.clone()));
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.modal = Modal::Mics(Dialog::choose(A_D_DLG, "Choose the microphone", &refs), self.mics.clone());
    }

    fn after_box(&mut self, o: Outcome) {
        if o == Outcome::Edited {
            // an edited chunk is no longer replaced by its correction
            let t = self.text.text();
            self.heard.retain(|(_, h)| t.contains(h.as_str()));
            let shown = self.original_shown;
            self.corrected.retain(|(h, f)| t.contains(if shown { h.as_str() } else { f.as_str() }));
            if self.corrected.is_empty() {
                self.original_shown = false;
            }
        }
    }

    fn act(&mut self, port: &mut dyn DictatePort, a: u32) {
        let r = match a {
            A_D_RECORD => self.record(port),
            A_D_STOP => {
                self.stop(port, true);
                Ok(())
            }
            A_D_CANCEL => {
                self.stop(port, false);
                Ok(())
            }
            A_D_MIC => {
                self.open_mics(port);
                Ok(())
            }
            A_D_KEEP => self.set_keep(port, !self.keep),
            A_D_FIX => self.set_fix(port, !self.fix),
            A_D_COPY => self.copy(port, false).map(|_| ()),
            A_D_COPY_CLEAR => self.copy(port, true).map(|_| ()),
            A_D_CLEAR => {
                self.text.clear();
                self.heard.clear();
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    fn assist_act(&mut self, port: &mut dyn DictatePort, a: u32) {
        let r = match a {
            A_D_SHORTER => self.revise(port, Revise::Shorter),
            A_D_FORMAL => self.revise(port, Revise::Formal),
            A_D_TRANSLATE => {
                let l = self.lang.clone();
                self.revise(port, Revise::Translate(l))
            }
            A_D_LANG => {
                self.open_langs();
                Ok(())
            }
            A_D_SEND => {
                let w = self.ins.text();
                let r = self.revise(port, Revise::Say(w));
                if r.is_ok() {
                    self.ins.clear();
                }
                r
            }
            A_D_APPLY => self.apply(),
            A_D_DISCARD => self.discard(),
            A_D_UNDO => self.undo(),
            A_D_ORIGINAL => self.toggle_original(),
            A_D_READBACK => self.read_back(),
            A_D_SAY => {
                if self.listening {
                    self.stop_say(port);
                    Ok(())
                } else {
                    self.say_instruction(port)
                }
            }
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    /// One event of the page (the app has taken the heartbeat's tick to `tick`).
    pub fn event(&mut self, port: &mut dyn DictatePort, ev: &UiEvent) -> Out {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            self.text.event(ev);
            self.ins.event(ev);
            return Out::Stay;
        }
        if self.in_dialog() {
            self.dialog_event(port, ev);
            return Out::Stay;
        }
        match ev {
            UiEvent::Action(A_D_BACK) => return self.leave(port),
            UiEvent::Action(A_D_DISMISS) => self.msg = None,
            UiEvent::Action(a) if (A_D_RECORD..=A_D_CLEAR).contains(a) => self.act(port, *a),
            UiEvent::Action(a) if (A_D_SHORTER..=A_D_SAY).contains(a) => self.assist_act(port, *a),
            UiEvent::Action(a) if self.ins.owns(*a) => {
                self.text.set_focus(false);
                self.ins.event(ev);
            }
            UiEvent::Action(a) if self.text.owns(*a) => {
                self.ins.set_focus(false);
                let o = self.text.event(ev);
                self.after_box(o);
            }
            UiEvent::Action(a) if self.scroll.owns(*a) => {
                self.scroll.action(*a);
            }
            UiEvent::KeyMod(UiKey::Enter, m) if m.ctrl => {
                let a = if self.recording { A_D_STOP } else { A_D_RECORD };
                self.act(port, a);
            }
            UiEvent::Key(UiKey::Esc) => {
                if self.recording {
                    self.stop(port, false);
                } else if self.ins.focus() {
                    self.ins.set_focus(false);
                } else if self.text.focus() {
                    self.text.set_focus(false);
                } else {
                    return self.leave(port);
                }
            }
            UiEvent::Key(k) => self.key(port, *k, Mods::NONE),
            UiEvent::KeyMod(k, m) => self.key(port, *k, *m),
            UiEvent::Text(t) if self.ins.focus() => {
                self.ins.insert(t);
            }
            UiEvent::Text(t) => {
                if !self.recording {
                    self.text.set_focus(true);
                    if self.text.insert(t) {
                        self.after_box(Outcome::Edited);
                    }
                }
            }
            UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => {
                self.text.event(ev);
                self.scroll.event(ev);
            }
            _ => {}
        }
        match self.readback.take() {
            Some(t) => Out::ReadBack(t),
            None => Out::Stay,
        }
    }

    fn key(&mut self, port: &mut dyn DictatePort, k: UiKey, m: Mods) {
        if self.ins.focus() {
            if let Outcome::Submit(_) = self.ins.key_mod(k, m) {
                self.assist_act(port, A_D_SEND);
            }
            return;
        }
        if self.text.focus() && !self.recording {
            let o = self.text.key_mod(k, m);
            self.after_box(o);
            return;
        }
        match k {
            UiKey::Enter | UiKey::Char(' ') => self.act(port, if self.recording { A_D_STOP } else { A_D_RECORD }),
            UiKey::Char('m') => self.act(port, A_D_MIC),
            UiKey::Char('k') => self.act(port, A_D_KEEP),
            UiKey::Char('f') => self.act(port, A_D_FIX),
            UiKey::Char('c') => self.act(port, A_D_COPY),
            UiKey::Char('x') => self.act(port, A_D_COPY_CLEAR),
            UiKey::Char('e') | UiKey::Tab => self.text.set_focus(true),
            UiKey::Char('a') if self.has_assist => self.assist_act(port, A_D_APPLY),
            UiKey::Char('u') if self.has_assist => self.assist_act(port, A_D_UNDO),
            UiKey::Char('b') => self.assist_act(port, A_D_READBACK),
            UiKey::Char('o') => self.assist_act(port, A_D_ORIGINAL),
            UiKey::Char('l') if self.has_assist => self.assist_act(port, A_D_LANG),
            UiKey::Char('i') if self.has_assist => {
                self.text.set_focus(false);
                self.ins.set_focus(true);
            }
            _ => {}
        }
    }

    fn leave(&mut self, port: &mut dyn DictatePort) -> Out {
        if self.recording {
            self.stop(port, false);
        }
        self.stop_say(port);
        Out::Close
    }

    /// The tools of the page; `Err` is the sentence for the assistant.
    pub fn tool(&mut self, port: &mut dyn DictatePort, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
            "voice_dictate_say" => {
                self.say_instruction(port)?;
                if self.in_dialog() {
                    return Ok("The speech engine is on another machine, so the page asks the person first; nothing is heard until they say yes.".into());
                }
                Ok("Listening for one instruction; its words will appear in the instruction line and nothing is sent.".into())
            }
            "voice_dictate_status" => {
                let state = if self.recording {
                    format!("recording ({}:{:02} of {}:00)", self.secs / MINUTE, self.secs % MINUTE, MAX_RECORD_SECS / MINUTE)
                } else if self.transcribing {
                    "turning the speech into text".to_string()
                } else {
                    "not recording".to_string()
                };
                let mics: Vec<String> = self.mics.iter().map(|m| format!("{} ({})", m.name, m.id)).collect();
                Ok(format!("Dictate: {state}; microphone: {}; available: {}; keep listening {}; correct my wording {}; the transcript has {} characters.", self.mic_name(), if mics.is_empty() { "none".to_string() } else { mics.join(", ") }, if self.keep { "on" } else { "off" }, if self.fix { "on" } else { "off" }, self.text.len()))
            }
            "voice_dictate_start" => {
                self.record(port)?;
                Ok(if self.in_dialog() { "The person is asked first: the speech would go to another machine.".into() } else { "Recording. Speak now; the words appear in the transcript.".into() })
            }
            "voice_dictate_stop" => {
                if !self.recording {
                    return Err("It is not recording.".into());
                }
                let keep = args.bool("keep").unwrap_or(true);
                self.stop(port, keep);
                Ok(if keep { "Stopped; the speech is being turned into text.".into() } else { "Cancelled; nothing was kept.".into() })
            }
            "voice_dictate_mic_set" => {
                let id = args.str("id").ok_or("the microphone's id is needed (or auto)")?.trim().to_string();
                self.choose_mic(port, if id == "auto" { None } else { Some(id.as_str()) })?;
                Ok(format!("Microphone: {}.", self.mic_name()))
            }
            "voice_dictate_keep_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_keep(port, on)?;
                Ok(format!("Keep listening is {}.", if on { "on" } else { "off" }))
            }
            "voice_dictate_fix_set" => {
                let on = args.bool("on").ok_or("on is true or false")?;
                self.set_fix(port, on)?;
                Ok(format!("Correct my wording is {}.", if on { "on" } else { "off" }))
            }
            "voice_dictate_copy" => {
                let n = self.copy(port, args.bool("clear").unwrap_or(false))?;
                Ok(format!("{n} characters went to the copy slot."))
            }
            "voice_dictate_revise" => {
                let kind = args.str("kind").ok_or("kind is shorter, formal, translate or say")?;
                let what = match kind {
                    "shorter" => Revise::Shorter,
                    "formal" => Revise::Formal,
                    "translate" => {
                        let l = args.str("language").map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).unwrap_or_else(|| self.lang.clone());
                        if !self.langs.contains(&l) {
                            return Err(format!("Translate offers: {}.", self.langs.join(", ")));
                        }
                        Revise::Translate(l)
                    }
                    "say" => Revise::Say(args.str("instruction").ok_or("the instruction is needed")?.to_string()),
                    _ => return Err("kind is shorter, formal, translate or say".into()),
                };
                let label = what.label();
                self.revise(port, what)?;
                Ok(if self.in_dialog() { "The person is asked first: the text would go to another machine.".into() } else { format!("Asked the assistant: {label}. It only proposes; use voice_dictate_apply to put it in the transcript.") })
            }
            "voice_dictate_apply" => {
                self.apply()?;
                Ok(format!("Applied. The transcript holds {} characters.", self.text.len()))
            }
            "voice_dictate_discard" => {
                self.discard()?;
                Ok("The proposal was thrown away.".into())
            }
            "voice_dictate_undo" => {
                self.undo()?;
                Ok(format!("Undone. The transcript holds {} characters.", self.text.len()))
            }
            "voice_dictate_original" => {
                self.toggle_original()?;
                Ok(if self.original_shown { "Showing the words as heard.".into() } else { "Showing the corrected words.".into() })
            }
            "voice_dictate_readback" => {
                self.read_back()?;
                Ok("The transcript goes to Read aloud.".into())
            }
            "voice_dictate_text_set" => {
                let t = args.str("text").ok_or("the text is needed")?;
                if t.chars().count() > MAX_TRANSCRIPT {
                    return Err(format!("The transcript holds at most {MAX_TRANSCRIPT} characters."));
                }
                if self.recording {
                    return Err("Stop recording first.".into());
                }
                self.text.set(t);
                self.heard.clear();
                self.corrected.clear();
                self.original_shown = false;
                self.undo.clear();
                self.proposal = None;
                Ok(format!("The transcript holds {} characters.", self.text.len()))
            }
            other => Err(format!("this page has no tool `{other}`")),
        }
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let g = m.gutter();
        let (x, width) = (area.x + g, (area.w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = area.y + gap;
        let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_D_BACK, false) };
        let bw = widgets::button_width(c, m, "Back").min(width);
        widgets::button_with(c, th, m, Rect::new(x, y, bw, m.control_h()), &spec);
        let big = m.size(TypeRole::Large);
        let tx = x + bw + gap;
        let t = fit(c, big, "Dictate", TextStyle::Bold, (x + width - tx).max(0.0));
        c.text(tx, y + (m.control_h() - m.leading(big)) / 2.0, big, th.text, &t, TextStyle::Bold);
        c.hit(Rect::new(tx, y, (x + width - tx).max(0.0), m.control_h()), Hit::new(0, "Dictate", Role::Text));
        y += m.control_h() + gap;
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let top = y;
            for row in wrap(c, cap, TextStyle::Regular, &text, width).iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_D_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }
        let room = Rect::new(x, y, width, (area.bottom() - y - g).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_D_SCROLL));
        scroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            self.content(&mut cc, th, m, view.w)
        });
        self.scroll = scroll;
        match &self.modal {
            Modal::Consent(d) | Modal::Mics(d, _) | Modal::AssistConsent(d) | Modal::Lang(d, _) => d.draw(c, th, m, area),
            Modal::None => {}
        }
    }

    fn content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        // the indicator: recording or not, the time against the limit, the level
        let state = if self.recording {
            format!("Recording · {}:{:02} of {}:00", self.secs / MINUTE, self.secs % MINUTE, MAX_RECORD_SECS / MINUTE)
        } else if self.transcribing {
            "Turning what was said into text…".to_string()
        } else {
            "Not recording".to_string()
        };
        let col = if self.recording { th.err } else { th.muted };
        for l in wrap(c, body, TextStyle::Bold, &state, w) {
            c.text(0.0, y, body, col, &l, TextStyle::Bold);
            y += m.leading(body);
        }
        y += m.gap(Space::Xs);
        let bar = Rect::new(0.0, y, w, m.gap(Space::Md));
        c.rrect(bar, bar.h / 2.0, th.well);
        let f = self.level.clamp(0.0, 1.0);
        if f > 0.0 {
            c.rrect(Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / 2.0, th.accent);
        }
        let pk = self.peak.clamp(0.0, 1.0);
        if pk > 0.0 {
            c.rect(Rect::new(bar.x + (bar.w * pk - m.line(iyakki_ui_sdk::tokens::Line::Normal)).max(0.0), bar.y, m.line(iyakki_ui_sdk::tokens::Line::Normal), bar.h), th.text);
        }
        c.hit(Rect::new(bar.x, bar.y, bar.w, bar.h.max(small)), Hit::new(A_D_LEVEL, "Microphone level", Role::Text).with_value(format!("{} percent", (f * PERCENT).round())));
        y = bar.bottom() + gap;
        let mic = format!("Microphone: {}", self.mic_name());
        y = widgets_para(c, th, m, y, w, small, &mic);
        // the buttons
        let rec = self.recording;
        let specs = [
            ButtonSpec { key_hint: Some("Ctrl+Enter"), enabled: !self.transcribing, ..ButtonSpec::new(if rec { "Stop" } else { "Record" }, if rec { A_D_STOP } else { A_D_RECORD }, true) },
            ButtonSpec { key_hint: Some("Esc"), enabled: rec, ..ButtonSpec::new("Cancel recording", A_D_CANCEL, false) },
            ButtonSpec { key_hint: Some("m"), enabled: !rec, ..ButtonSpec::new("Microphone", A_D_MIC, false) },
            ButtonSpec { key_hint: Some("k"), ..ButtonSpec::new(if self.keep { "Keep listening: on" } else { "Keep listening: off" }, A_D_KEEP, false) },
            ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new(if self.fix { "Correct my wording: on" } else { "Correct my wording: off" }, A_D_FIX, false) },
            ButtonSpec { key_hint: Some("c"), enabled: !self.text.is_empty(), ..ButtonSpec::new("Copy", A_D_COPY, false) },
            ButtonSpec { key_hint: Some("x"), enabled: !self.text.is_empty(), ..ButtonSpec::new("Copy and clear", A_D_COPY_CLEAR, false) },
            ButtonSpec { enabled: !self.text.is_empty(), ..ButtonSpec::new("Clear", A_D_CLEAR, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs).bottom + gap;
        // the transcript
        let h = self.text.height(c, m, w);
        self.text.draw(c, th, m, Rect::new(0.0, y, w, h));
        y += h + gap;
        if self.has_assist {
            y = self.assist_content(c, th, m, w, y);
        }
        y
    }

    /// The Assistant pane: the chips, the typed instruction, the proposal on the table (nothing changes until Apply), Undo, Show original and Read back.
    fn assist_content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, top: f32) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let gap = m.gap(Space::Md);
        let mut y = top;
        let part = self.text.selection().is_some();
        for l in wrap(c, body, TextStyle::Bold, if part { "Assistant (the selected part)" } else { "Assistant" }, w) {
            c.text(0.0, y, body, th.text, &l, TextStyle::Bold);
            y += m.leading(body);
        }
        let idle = !self.recording && self.working.is_none();
        let has_text = !self.text.is_empty();
        let translate = format!("Translate to {}", self.lang);
        let show = if self.original_shown { "Show corrected" } else { "Show original" };
        let specs = [
            ButtonSpec { enabled: idle && has_text, ..ButtonSpec::new("Shorter", A_D_SHORTER, false) },
            ButtonSpec { enabled: idle && has_text, ..ButtonSpec::new("Formal", A_D_FORMAL, false) },
            ButtonSpec { enabled: idle && has_text, ..ButtonSpec::new(&translate, A_D_TRANSLATE, false) },
            ButtonSpec { enabled: idle, ..ButtonSpec::new("Language", A_D_LANG, false) },
            ButtonSpec { key_hint: Some("a"), enabled: self.proposal.is_some(), ..ButtonSpec::new("Apply", A_D_APPLY, true) },
            ButtonSpec { enabled: self.proposal.is_some(), ..ButtonSpec::new("Discard", A_D_DISCARD, false) },
            ButtonSpec { key_hint: Some("u"), enabled: !self.undo.is_empty() && !self.recording, ..ButtonSpec::new("Undo", A_D_UNDO, false) },
            ButtonSpec { key_hint: Some("o"), enabled: !self.corrected.is_empty(), ..ButtonSpec::new(show, A_D_ORIGINAL, false) },
            ButtonSpec { key_hint: Some("b"), enabled: has_text && !self.recording, ..ButtonSpec::new("Read back", A_D_READBACK, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &specs).bottom + gap;
        let h = self.ins.height(c, m, w);
        self.ins.draw(c, th, m, Rect::new(0.0, y, w, h));
        y += h + m.gap(Space::Xs);
        let say_label = if self.listening { "Stop listening" } else { "Say an instruction" };
        let mut send = vec![ButtonSpec { enabled: idle && has_text && !self.ins.is_empty(), ..ButtonSpec::new("Send instruction", A_D_SEND, false) }];
        // F-SDK-7701: only an assistant that can listen has the button
        if self.has_say {
            send.push(ButtonSpec { enabled: self.listening || (!self.recording && !self.transcribing), ..ButtonSpec::new(say_label, A_D_SAY, false) });
        }
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &send).bottom + gap;
        if self.working.is_some() {
            y = widgets_para(c, th, m, y, w, small, "The assistant is working…");
        }
        if let Some(p) = &self.proposal {
            let head = format!("Proposal ({}): nothing changes until you press Apply", p.asked.what.label());
            for l in wrap(c, small, TextStyle::Bold, &head, w) {
                c.text(0.0, y, small, th.muted, &l, TextStyle::Bold);
                y += m.leading(small);
            }
            let text = p.text.clone();
            // F-SDK-7700: the words the assistant added or changed are drawn in the accent colour and underlined; the legend says what the colour means. A text too long to
            // compare, or lines that do not hold the proposal's words one for one, is drawn plain. To remove: draw the lines with one `c.text` again and drop `added_words`.
            let lines = wrap(c, body, TextStyle::Regular, &text, w);
            let marks = added_words(&p.asked.sent, &text);
            let counted: usize = lines.iter().map(|l| l.split_whitespace().count()).sum();
            let marks = if marks.len() == counted { marks } else { Vec::new() };
            if marks.iter().any(|m| *m) {
                y = widgets_para(c, th, m, y, w, small, "Changed words are marked in colour and underlined.");
            } else if !marks.is_empty() {
                y = widgets_para(c, th, m, y, w, small, "Words were only taken away; nothing is marked.");
            }
            let mut at = 0usize;
            for l in lines.iter().take(PROPOSAL_LINES) {
                let words: Vec<&str> = l.split_whitespace().collect();
                if marks.is_empty() || words.is_empty() {
                    c.text(0.0, y, body, th.text, l, TextStyle::Regular);
                } else {
                    for (k, word) in words.iter().enumerate() {
                        let x = if k == 0 { 0.0 } else { c.measure(body, &format!("{} ", words[..k].join(" ")), TextStyle::Regular) };
                        let hot = marks.get(at + k).copied().unwrap_or(false);
                        c.text(x, y, body, if hot { th.accent } else { th.text }, word, TextStyle::Regular);
                        if hot {
                            let ww = c.measure(body, word, TextStyle::Regular);
                            c.rect(Rect::new(x, y + m.leading(body) - m.tokens.focus_width(), ww, m.tokens.focus_width()), th.accent);
                        }
                    }
                }
                at += words.len();
                y += m.leading(body);
            }
            c.hit(Rect::new(0.0, y - m.leading(body), w, m.leading(body)), Hit::new(0, "Proposal", Role::Text).with_value(text));
            y += gap;
        }
        y
    }
}

fn widgets_para(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, size: f32, text: &str) -> f32 {
    let mut y = y;
    for l in wrap(c, size, TextStyle::Regular, text, w) {
        c.text(0.0, y, size, th.muted, &l, TextStyle::Regular);
        y += m.leading(size);
    }
    y + m.gap(Space::Sm)
}

/// Which words of `new` are not in the longest run of words it shares with `old` (the words the assistant added or changed), one flag per word of `new`. Empty when either
/// text is too long to compare (so nothing is marked).
fn added_words(old: &str, new: &str) -> Vec<bool> {
    const MAX_WORDS: usize = 400;
    let a: Vec<&str> = old.split_whitespace().collect();
    let b: Vec<&str> = new.split_whitespace().collect();
    if a.len() > MAX_WORDS || b.len() > MAX_WORDS {
        return Vec::new();
    }
    let (n, m) = (a.len(), b.len());
    let at = |i: usize, j: usize| i * (m + 1) + j;
    let mut t = vec![0u16; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[at(i, j)] = if a[i] == b[j] { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
        }
    }
    let mut out = vec![true; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out[j] = false;
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] >= t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod diff_tests {
    use super::added_words;

    #[test]
    fn added_words_are_the_new_words_outside_the_shared_run() {
        assert_eq!(added_words("hello world", "Dear reader, hello world"), vec![true, true, false, false]);
        assert_eq!(added_words("one two three four", "one two"), vec![false, false]);
        assert_eq!(added_words("a b c", "a x c"), vec![false, true, false]);
        assert_eq!(added_words("", "new text"), vec![true, true]);
        assert!(added_words(&"w ".repeat(500), "x").is_empty(), "too long to compare: nothing is marked");
    }
}
