//! Dictate on the UI SDK (F-SDK-1051): record the person's voice with a clear indicator (a level meter and the seconds against the five minute limit), turn it into
//! text in a box the person can edit, keep listening after each pause when asked, and tidy the wording with the person's own model when asked ("Correct my wording"; the
//! words as heard are replaced only while the person has not edited them). Recording starts only when the person presses Record (or a chat tool that asks first), never by
//! itself; a card asks first when the speech or the text would go to a machine not agreed to yet. The app opens no microphone, starts no speech engine and talks to no
//! server: all of it is the [`DictatePort`]'s. Esc while recording cancels and keeps nothing.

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
const A_D_DLG: u32 = 7100;
const A_D_TEXT: u32 = 7200;
const A_D_SCROLL: u32 = 7300;

const BOTH_SIDES: f32 = 2.0;
const BOX_ROWS: usize = 8;
const MESSAGE_LINES: usize = 3;
const PERCENT: f32 = 100.0;
/// The meter falls to this share of its value at every beat, so a short sound can be seen.
const FALL: f32 = 0.85;
/// The most seconds shown in one minute.
const MINUTE: u32 = 60;

enum Modal {
    None,
    Consent(Dialog),
    Mics(Dialog, Vec<Mic>),
}

/// What the page asks the app to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Stay,
    Close,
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
        DictatePage { text, mics: port.mics(), mic: None, recording: port.recording(), transcribing: false, secs: 0, level: 0.0, peak: 0.0, keep: port.keep_listening(), fix: port.fix_wording(), msg: None, modal: Modal::None, heard: Vec::new(), last_end: None, scroll: ScrollArea::new(A_D_SCROLL), pending_server: None, empty_streak: 0 }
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

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.msg = Some((t.into(), ok));
    }

    // ---- acts

    /// Press Record: the port judges the rights, the microphone and the engine; a machine not agreed to yet asks first.
    pub fn record(&mut self, port: &mut dyn DictatePort) -> Result<(), String> {
        if self.recording || self.transcribing {
            return Err("It is already recording.".into());
        }
        port.ready()?;
        if let Some(c) = port.consent() {
            self.modal = Modal::Consent(Dialog::ask(A_D_DLG, "Send your speech to another machine?", &c.text, "Yes, send it", false));
            self.pending_server = Some(c.server);
            return Ok(());
        }
        self.begin(port)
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
                        Some(h) => self.text.set(&t.replacen(&h, &text, 1)),
                        None => self.say("Kept your edit: the corrected wording was not put over it.", true),
                    }
                }
                DictateEvent::FixFailed { why, .. } => self.say(format!("The words stay as heard: {why}"), false),
            }
        }
        if self.recording && !port.recording() {
            self.recording = false;
        }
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
        let asking = matches!(self.modal, Modal::Consent(_));
        let d = match &mut self.modal {
            Modal::Consent(d) | Modal::Mics(d, _) => d,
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
                if let Err(e) = self.begin(port) {
                    self.say(e, false);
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
            (DialogEvent::Answer(_) | DialogEvent::Cancel, _) => self.pending_server = None,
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

    /// One event of the page (the app has taken the heartbeat's tick to `tick`).
    pub fn event(&mut self, port: &mut dyn DictatePort, ev: &UiEvent) -> Out {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            self.text.event(ev);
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
            UiEvent::Action(a) if self.text.owns(*a) => {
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
                } else if self.text.focus() {
                    self.text.set_focus(false);
                } else {
                    return self.leave(port);
                }
            }
            UiEvent::Key(k) => self.key(port, *k, Mods::NONE),
            UiEvent::KeyMod(k, m) => self.key(port, *k, *m),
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
        Out::Stay
    }

    fn key(&mut self, port: &mut dyn DictatePort, k: UiKey, m: Mods) {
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
            _ => {}
        }
    }

    fn leave(&mut self, port: &mut dyn DictatePort) -> Out {
        if self.recording {
            self.stop(port, false);
        }
        Out::Close
    }

    /// The tools of the page; `Err` is the sentence for the assistant.
    pub fn tool(&mut self, port: &mut dyn DictatePort, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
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
            Modal::Consent(d) | Modal::Mics(d, _) => d.draw(c, th, m, area),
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
        y + h + gap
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
