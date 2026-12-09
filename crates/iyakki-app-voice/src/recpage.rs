//! The voice recorder on the UI SDK (F-SDK-3605): Record and Stop save a recording in the person's own folder (the core's: the page never sees a file), the list below plays,
//! renames and deletes (a delete asks first; a rename is a small form). Nothing is recorded until the person presses Record or a chat tool that asks first; a recording and a
//! dictation never run together. Esc while recording stops and keeps what was said (a recording is a file the person asked for); Esc again goes back.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::recorder::{RecEvent, Recording, RecorderPort, MAX_NAME, MAX_RECORD_SECS};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

const A_R_BACK: u32 = 8001;
const A_R_RECORD: u32 = 8002;
const A_R_STOP: u32 = 8003;
const A_R_PLAY: u32 = 8004;
const A_R_STOP_PLAY: u32 = 8005;
const A_R_RENAME: u32 = 8006;
const A_R_DELETE: u32 = 8007;
const A_R_DISMISS: u32 = 8008;
const A_R_LEVEL: u32 = 8009;
const A_R_DLG: u32 = 8100;
const A_R_FORM: u32 = 8200;
const A_R_SCROLL: u32 = 8300;
/// Row `i` of the list is `A_R_ROW + i`.
const A_R_ROW: u32 = 8500;

const BOTH_SIDES: f32 = 2.0;
const MESSAGE_LINES: usize = 3;
const PERCENT: f32 = 100.0;
const MINUTE: u32 = 60;

enum Modal {
    None,
    Delete(Dialog, String),
    Rename(Box<ModalForm>, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecOut {
    Stay,
    Close,
}

pub struct RecPage {
    /// The host clock of the last frame (set by the app before `draw`), for the dialogs' transition.
    pub now_ms: u64,
    list: Vec<Recording>,
    sel: usize,
    recording: bool,
    secs: u32,
    level: f32,
    peak: f32,
    playing: Option<String>,
    msg: Option<(String, bool)>,
    modal: Modal,
    scroll: ScrollArea,
}

pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let name = "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}";
    vec![
        ToolSpec::new("voice_rec_open", "Open the voice recorder (it records nothing until Record is pressed)", none, false),
        ToolSpec::new("voice_rec_status", "Say whether the recorder is recording, what is playing and the list of saved recordings", none, false),
        ToolSpec::new("voice_rec_start", "Start recording the person's voice into a new saved recording", none, true),
        ToolSpec::new("voice_rec_stop", "Stop recording and save the recording", none, false),
        ToolSpec::new("voice_rec_play", "Play a saved recording by its name", name, true),
        ToolSpec::new("voice_rec_stop_play", "Stop the recording that is playing", none, false),
        ToolSpec::new("voice_rec_rename", "Rename a saved recording", "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"},\"to\":{\"type\":\"string\"}},\"required\":[\"name\",\"to\"]}", true),
        ToolSpec::new("voice_rec_delete", "Delete a saved recording by its name (it cannot be brought back)", name, true),
    ]
}

impl RecPage {
    pub fn open(port: &mut dyn RecorderPort) -> RecPage {
        RecPage { now_ms: 0, list: port.recordings(), sel: 0, recording: port.recording(), secs: 0, level: 0.0, peak: 0.0, playing: port.playing(), msg: None, modal: Modal::None, scroll: ScrollArea::new(A_R_SCROLL) }
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }
    pub fn names(&self) -> Vec<String> {
        self.list.iter().map(|r| r.name.clone()).collect()
    }
    pub fn selected(&self) -> Option<&Recording> {
        self.list.get(self.sel)
    }
    pub fn playing(&self) -> Option<&str> {
        self.playing.as_deref()
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn in_dialog(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }
    pub fn seconds(&self) -> u32 {
        self.secs
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.msg = Some((t.into(), ok));
    }

    fn reload(&mut self, port: &mut dyn RecorderPort) {
        self.list = port.recordings();
        self.sel = self.sel.min(self.list.len().saturating_sub(1));
        self.playing = port.playing();
    }

    // ---- acts

    pub fn record(&mut self, port: &mut dyn RecorderPort) -> Result<(), String> {
        if self.recording {
            return Err("It is already recording.".into());
        }
        port.start()?;
        self.recording = true;
        self.secs = 0;
        self.level = 0.0;
        self.peak = 0.0;
        self.playing = None;
        self.msg = None;
        Ok(())
    }

    pub fn stop(&mut self, port: &mut dyn RecorderPort) -> Result<(), String> {
        if !self.recording {
            return Err("It is not recording.".into());
        }
        port.stop();
        self.recording = false;
        self.tick(port);
        Ok(())
    }

    pub fn select(&mut self, name: &str) -> Result<(), String> {
        let i = self.list.iter().position(|r| r.name == name).ok_or_else(|| format!("There is no recording called `{name}`."))?;
        self.sel = i;
        Ok(())
    }

    pub fn play(&mut self, port: &mut dyn RecorderPort) -> Result<(), String> {
        let name = self.selected().map(|r| r.name.clone()).ok_or("There is no recording to play.")?;
        port.play(&name)?;
        self.playing = Some(name.clone());
        self.say(format!("Playing {name}."), true);
        Ok(())
    }

    pub fn stop_play(&mut self, port: &mut dyn RecorderPort) -> Result<(), String> {
        if self.playing.is_none() {
            return Err("Nothing is playing.".into());
        }
        port.stop_play();
        self.playing = None;
        Ok(())
    }

    /// Open the rename form for the selected recording.
    pub fn ask_rename(&mut self) -> Result<(), String> {
        let name = self.selected().map(|r| r.name.clone()).ok_or("There is no recording to rename.")?;
        let form = ModalForm::new(A_R_FORM, "Rename recording").with_enter_submits().with_submit("Rename").text("Name", &name, "A new name").required();
        self.modal = Modal::Rename(Box::new(form), name);
        Ok(())
    }

    pub fn rename(&mut self, port: &mut dyn RecorderPort, name: &str, to: &str) -> Result<(), String> {
        port.rename(name, to)?;
        self.reload(port);
        self.select(to.trim()).ok();
        self.say(format!("Renamed to {}.", to.trim()), true);
        Ok(())
    }

    /// Open the card that asks before a recording is deleted.
    pub fn ask_delete(&mut self) -> Result<(), String> {
        let name = self.selected().map(|r| r.name.clone()).ok_or("There is no recording to delete.")?;
        self.modal = Modal::Delete(Dialog::ask(A_R_DLG, "Delete this recording?", &format!("{name} will be deleted from your folder. This cannot be undone."), "Delete", true), name);
        Ok(())
    }

    pub fn delete(&mut self, port: &mut dyn RecorderPort, name: &str) -> Result<(), String> {
        port.delete(name)?;
        self.reload(port);
        self.say(format!("Deleted {name}."), true);
        Ok(())
    }

    /// One heartbeat: what the port finished.
    pub fn tick(&mut self, port: &mut dyn RecorderPort) {
        for ev in port.poll() {
            match ev {
                RecEvent::Level { level, peak, secs } => {
                    self.level = level;
                    self.peak = peak;
                    self.secs = secs;
                }
                RecEvent::Saved(name) => {
                    self.recording = false;
                    self.reload(port);
                    self.select(&name).ok();
                    self.say(format!("Saved as {name}."), true);
                }
                RecEvent::Failed(e) => {
                    self.recording = false;
                    self.say(e, false);
                }
                // the end of a playing recording is said, so a person who is not looking hears it stopped
                RecEvent::PlayEnded(name) => {
                    self.playing = None;
                    self.say(format!("Finished playing {name}."), true);
                }
            }
        }
        if self.recording && !port.recording() {
            self.recording = false;
        }
    }

    // ---- events

    fn modal_event(&mut self, port: &mut dyn RecorderPort, ev: &UiEvent) {
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::Delete(mut d, name) => {
                let r = match ev {
                    UiEvent::Key(UiKey::Char('y')) => DialogEvent::Answer("confirm".into()),
                    UiEvent::Key(UiKey::Char('n')) => DialogEvent::Cancel,
                    UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                    UiEvent::Key(k) => d.key(*k),
                    UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(id) if id == "confirm" => {
                        if let Err(e) = self.delete(port, &name) {
                            self.say(e, false);
                        }
                    }
                    DialogEvent::None => self.modal = Modal::Delete(d, name),
                    _ => {}
                }
            }
            Modal::Rename(mut f, name) => {
                let r = match ev {
                    UiEvent::Action(a) if f.owns(*a) => f.action(*a),
                    UiEvent::Key(k) => f.key(*k),
                    UiEvent::KeyMod(k, m) => f.key_mod(*k, m.shift),
                    UiEvent::Text(t) => f.text_in(t),
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => {
                        let to = f.value(0);
                        match self.rename(port, &name, &to) {
                            Ok(()) => {}
                            Err(e) => {
                                f.set_error(Some(&e));
                                self.modal = Modal::Rename(f, name);
                            }
                        }
                    }
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Rename(f, name),
                }
            }
            Modal::None => {}
        }
    }

    fn act(&mut self, port: &mut dyn RecorderPort, a: u32) {
        let r = match a {
            A_R_RECORD => self.record(port),
            A_R_STOP => self.stop(port),
            A_R_PLAY => self.play(port),
            A_R_STOP_PLAY => self.stop_play(port),
            A_R_RENAME => self.ask_rename(),
            A_R_DELETE => self.ask_delete(),
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    pub fn event(&mut self, port: &mut dyn RecorderPort, ev: &UiEvent) -> RecOut {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            return RecOut::Stay;
        }
        if self.in_dialog() {
            self.modal_event(port, ev);
            return RecOut::Stay;
        }
        match ev {
            UiEvent::Action(A_R_BACK) => return self.leave(port),
            UiEvent::Action(A_R_DISMISS) => self.msg = None,
            UiEvent::Action(a) if (A_R_RECORD..=A_R_DELETE).contains(a) => self.act(port, *a),
            UiEvent::Action(a) if (A_R_ROW..A_R_ROW + self.list.len() as u32).contains(a) => self.sel = (*a - A_R_ROW) as usize,
            UiEvent::Action(a) if self.scroll.owns(*a) => {
                self.scroll.action(*a);
            }
            UiEvent::KeyMod(UiKey::Enter, m) if m.ctrl => self.act(port, if self.recording { A_R_STOP } else { A_R_RECORD }),
            UiEvent::Key(UiKey::Esc) => {
                if self.recording {
                    self.act(port, A_R_STOP);
                } else {
                    return self.leave(port);
                }
            }
            UiEvent::Key(UiKey::Up) => self.sel = self.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.sel = (self.sel + 1).min(self.list.len().saturating_sub(1)),
            UiEvent::Key(UiKey::Enter | UiKey::Char(' ')) => self.act(port, if self.playing.is_some() { A_R_STOP_PLAY } else { A_R_PLAY }),
            UiEvent::Key(UiKey::Char('r')) => self.act(port, if self.recording { A_R_STOP } else { A_R_RECORD }),
            UiEvent::Key(UiKey::Char('n')) => self.act(port, A_R_RENAME),
            UiEvent::Key(UiKey::Char('x') | UiKey::Delete) => self.act(port, A_R_DELETE),
            UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => {
                self.scroll.event(ev);
            }
            _ => {}
        }
        RecOut::Stay
    }

    fn leave(&mut self, port: &mut dyn RecorderPort) -> RecOut {
        if self.recording {
            port.stop();
            self.recording = false;
        }
        if self.playing.is_some() {
            port.stop_play();
            self.playing = None;
        }
        RecOut::Close
    }

    /// The tools of the page; `Err` is the sentence for the assistant.
    pub fn tool(&mut self, port: &mut dyn RecorderPort, tool: &str, args: &Args) -> Result<String, String> {
        let name = || args.str("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).ok_or_else(|| "the recording's name is needed".to_string());
        match tool {
            "voice_rec_status" => {
                let state = if self.recording { format!("recording ({}:{:02} of {}:00)", self.secs / MINUTE, self.secs % MINUTE, MAX_RECORD_SECS / MINUTE) } else { "not recording".to_string() };
                let playing = self.playing.clone().map_or("nothing playing".to_string(), |p| format!("playing {p}"));
                let list: Vec<String> = self.list.iter().map(|r| format!("{} ({} s)", r.name, r.secs)).collect();
                Ok(format!("Recorder: {state}; {playing}; {} saved: {}.", self.list.len(), if list.is_empty() { "none".to_string() } else { list.join(", ") }))
            }
            "voice_rec_start" => {
                self.record(port)?;
                Ok("Recording. Speak now; Stop saves it.".into())
            }
            "voice_rec_stop" => {
                self.stop(port)?;
                Ok("Stopped and saved.".into())
            }
            "voice_rec_play" => {
                self.select(&name()?)?;
                self.play(port)?;
                Ok(format!("Playing {}.", self.playing.clone().unwrap_or_default()))
            }
            "voice_rec_stop_play" => {
                self.stop_play(port)?;
                Ok("Stopped playing.".into())
            }
            "voice_rec_rename" => {
                let n = name()?;
                let to = args.str("to").ok_or("the new name is needed")?;
                self.select(&n)?;
                self.rename(port, &n, to)?;
                Ok(format!("Renamed {n} to {}.", to.trim()))
            }
            "voice_rec_delete" => {
                let n = name()?;
                self.select(&n)?;
                self.delete(port, &n)?;
                Ok(format!("Deleted {n}."))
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
        let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_R_BACK, false) };
        let bw = widgets::button_width(c, m, "Back").min(width);
        widgets::button_with(c, th, m, Rect::new(x, y, bw, m.control_h()), &spec);
        let big = m.size(TypeRole::Large);
        let tx = x + bw + gap;
        let t = fit(c, big, "Voice recorder", TextStyle::Bold, (x + width - tx).max(0.0));
        c.text(tx, y + (m.control_h() - m.leading(big)) / 2.0, big, th.text, &t, TextStyle::Bold);
        c.hit(Rect::new(tx, y, (x + width - tx).max(0.0), m.control_h()), Hit::new(0, "Voice recorder", Role::Text));
        y += m.control_h() + gap;
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let top = y;
            for row in wrap(c, cap, TextStyle::Regular, &text, width).iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_R_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }
        let room = Rect::new(x, y, width, (area.bottom() - y - g).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_R_SCROLL));
        scroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            self.content(&mut cc, th, m, view.w)
        });
        self.scroll = scroll;
        match &self.modal {
            Modal::Delete(d, _) => {
                d.run(self.now_ms);
                d.draw(c, th, m, area)
            }
            Modal::Rename(f, _) => {
                f.run(self.now_ms);
                f.draw(c, th, m, area)
            }
            Modal::None => {}
        }
    }

    fn content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let state = if self.recording { format!("Recording · {}:{:02} of {}:00", self.secs / MINUTE, self.secs % MINUTE, MAX_RECORD_SECS / MINUTE) } else { "Not recording".to_string() };
        for l in wrap(c, body, TextStyle::Bold, &state, w) {
            c.text(0.0, y, body, if self.recording { th.err } else { th.muted }, &l, TextStyle::Bold);
            y += m.leading(body);
        }
        y += m.gap(Space::Xs);
        let bar = Rect::new(0.0, y, w, m.gap(Space::Md));
        c.rrect(bar, bar.h / 2.0, th.well);
        let f = self.level.clamp(0.0, 1.0);
        if f > 0.0 {
            c.rrect(Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / 2.0, th.accent);
        }
        c.hit(Rect::new(bar.x, bar.y, bar.w, bar.h.max(small)), Hit::new(A_R_LEVEL, "Microphone level", Role::Text).with_value(format!("{} percent", (f * PERCENT).round())));
        y = bar.bottom() + gap;
        let rec = self.recording;
        let has = self.selected().is_some();
        let play = self.playing.is_some();
        let specs = [
            ButtonSpec { key_hint: Some("Ctrl+Enter"), ..ButtonSpec::new(if rec { "Stop" } else { "Record" }, if rec { A_R_STOP } else { A_R_RECORD }, true) },
            ButtonSpec { key_hint: Some("Enter"), enabled: has && !rec, ..ButtonSpec::new(if play { "Stop playing" } else { "Play" }, if play { A_R_STOP_PLAY } else { A_R_PLAY }, false) },
            ButtonSpec { key_hint: Some("n"), enabled: has && !rec, ..ButtonSpec::new("Rename", A_R_RENAME, false) },
            ButtonSpec { key_hint: Some("x"), enabled: has && !rec, danger: true, ..ButtonSpec::new("Delete", A_R_DELETE, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs).bottom + gap;
        if self.list.is_empty() {
            for l in wrap(c, small, TextStyle::Regular, "No recordings yet. Press Record, speak, then Stop.", w) {
                c.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
                y += m.leading(small);
            }
            return y + gap;
        }
        let row_h = m.min_target().max(m.leading(body) + m.gap(Space::Sm));
        for (i, r) in self.list.iter().enumerate() {
            let rect = Rect::new(0.0, y, w, row_h);
            if i == self.sel {
                c.rrect(rect, m.radius(Radius::Sm), th.well);
            }
            let mark = if self.playing.as_deref() == Some(r.name.as_str()) { "▶ " } else { "" };
            let label = format!("{mark}{} · {}:{:02}", r.name, r.secs / MINUTE, r.secs % MINUTE);
            let t = fit(c, body, &label, TextStyle::Regular, (w - gap).max(0.0));
            c.text(gap / 2.0, y + (row_h - m.leading(body)) / 2.0, body, if i == self.sel { th.text } else { th.muted }, &t, TextStyle::Regular);
            c.hit(rect, Hit::new(A_R_ROW + i as u32, format!("Recording {}", r.name), Role::ListItem).with_value(format!("{} seconds", r.secs)));
            y += row_h + m.gap(Space::Xs);
        }
        y + gap
    }
}

/// The longest name the rename form accepts (the port's own limit).
pub const NAME_LIMIT: usize = MAX_NAME;
