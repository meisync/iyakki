//! What every page of the area shares: a scrolling page with a status line, a selected row, a form (`ModalForm`) and a question (`Dialog`) that
//! take every event while they are open, and a list of the actions the last frame registered (a tap on a drawn control arrives as an action number).
//!
//! A panel keeps one [`Frame`], draws its controls with [`Frame::reg`] and asks [`Frame::route`] what an event meant.

use iyakki_settings_panel::Open;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::theme::Theme;

pub const A_SCROLL: u32 = 100;
pub const A_FORM: u32 = 2000;
pub const A_ASK: u32 = 2500;
pub const A_DYN: u32 = 3000;

/// What an event meant to the page.
pub enum Got<A, T> {
    /// Nothing for the page (a modal took it, or it was not for anyone).
    Nothing,
    /// Esc on the page: leave it.
    Leave,
    /// A drawn control was tapped.
    Act(A),
    /// A key the page may use (Esc is [`Got::Leave`]; an open form or question takes its own keys).
    Key(UiKey),
    /// The question was answered with its confirming button.
    Confirmed(A),
    /// The form was saved: its tag and the form (the page reads the values, then drops it or puts it back with [`Frame::refuse`]).
    Submitted(T, ModalForm),
    /// A path field asked for its picker (the page has none: it says so).
    Browse,
    /// The heartbeat.
    Tick,
}

pub struct Frame<A: Copy, T> {
    pub scroll: Option<ScrollArea>,
    acts: Vec<A>,
    form: Option<(ModalForm, T)>,
    ask: Option<(Dialog, A)>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    /// The chosen row of the list the page shows.
    pub sel: usize,
    /// The file chooser a Browse button opens (when the host gave the panels the person's files).
    pick: iyakki_settings_panel::pick::Pick,
}

impl<A: Copy, T> Default for Frame<A, T> {
    fn default() -> Self {
        Frame::new()
    }
}

impl<A: Copy, T> Frame<A, T> {
    pub fn new() -> Frame<A, T> {
        Frame { scroll: Some(ScrollArea::new(A_SCROLL)), acts: Vec::new(), form: None, ask: None, status: None, open: None, sel: 0, pick: Default::default() }
    }

    pub fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    pub fn ok(&mut self, t: impl Into<String>) {
        self.say(true, t);
    }

    pub fn fail(&mut self, t: impl Into<String>) {
        self.say(false, t);
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.status.as_ref()
    }

    pub fn status_clone(&self) -> Option<(bool, String)> {
        self.status.clone()
    }

    /// Ask the host to show a page or open an app (`SettingsPanel::take_open` hands it over once).
    pub fn request(&mut self, o: Open) {
        self.open = Some(o);
    }

    pub fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    /// A control that answers a tap with `a`; returns the action number to draw it with.
    pub fn reg(&mut self, a: A) -> u32 {
        self.acts.push(a);
        A_DYN + (self.acts.len() as u32 - 1)
    }

    /// Ask first: the change, the title, the words and the label of the confirming button.
    pub fn ask(&mut self, a: A, title: &str, msg: &str, confirm: &str, danger: bool) {
        self.ask = Some((Dialog::ask(A_ASK, title, msg, confirm, danger), a));
    }

    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }

    /// The title and the words of the open question.
    pub fn ask_text(&self) -> Option<String> {
        self.ask.as_ref().map(|(d, _)| format!("{} {}", d.title, d.message))
    }

    pub fn open_form(&mut self, f: ModalForm, t: T) {
        self.form = Some((f, t));
    }

    pub fn form_open(&self) -> bool {
        self.form.is_some()
    }

    pub fn form_ref(&self) -> Option<&ModalForm> {
        self.form.as_ref().map(|(f, _)| f)
    }

    /// Put a form back after its values were refused: the reason is shown in it and on the status line.
    pub fn refuse(&mut self, tag: T, mut f: ModalForm, why: &str) {
        f.set_error(Some(why));
        self.fail(why.to_string());
        self.form = Some((f, tag));
    }

    pub fn move_sel(&mut self, d: i32, len: usize) {
        if len == 0 {
            self.sel = 0;
        } else {
            self.sel = (self.sel as i64 + i64::from(d)).clamp(0, len as i64 - 1) as usize;
        }
    }

    pub fn clamp_sel(&mut self, len: usize) {
        self.sel = self.sel.min(len.saturating_sub(1));
    }

    pub fn scroll_key(&mut self, k: UiKey) {
        if let Some(s) = self.scroll.as_mut() {
            s.key(k);
        }
    }

    /// Say what an event meant.
    pub fn route(&mut self, ev: &UiEvent) -> Got<A, T> {
        if self.pick.active() {
            if let iyakki_settings_panel::pick::PickOut::Chosen(i, path) = self.pick.feed(ev) {
                if let Some((f, _)) = self.form.as_mut() {
                    f.set_value(i, &path);
                }
            }
            return Got::Nothing;
        }
        if let Some((mut d, a)) = self.ask.take() {
            let r = match ev {
                UiEvent::Key(k) => d.key(*k),
                UiEvent::Action(x) if d.owns(*x) => d.action(*x),
                // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                UiEvent::Gesture(g) => {
                    d.gesture(g);
                    DialogEvent::None
                }
                UiEvent::Pointer(p) => {
                    d.pointer(p);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            return match r {
                // the buttons are Cancel (0) and the confirming one (1)
                DialogEvent::Answer(ans) if ans == "confirm" => Got::Confirmed(a),
                DialogEvent::Answer(_) | DialogEvent::Cancel => Got::Nothing,
                DialogEvent::None | DialogEvent::Button(_) => {
                    self.ask = Some((d, a));
                    Got::Nothing
                }
            };
        }
        if let Some((mut f, t)) = self.form.take() {
            let r = match ev {
                UiEvent::Key(k) => f.key(*k),
                UiEvent::Text(x) => f.text_in(x),
                UiEvent::Wheel(n) => {
                    f.wheel(*n);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                // F-SDK-870: a finger's drag and the bar of a long form scroll it, as they scroll a dialog's body
                UiEvent::Gesture(g) => {
                    f.gesture(g);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                UiEvent::Pointer(p) => {
                    f.pointer(p);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                UiEvent::Action(x) if f.owns(*x) => f.action(*x),
                _ => FormEvent::None,
            };
            return match r {
                FormEvent::Submit => Got::Submitted(t, f),
                FormEvent::Cancel => {
                    f.clear_secrets();
                    Got::Nothing
                }
                FormEvent::Browse(i) => {
                    // the chooser when the host gave the person's files; else the page says to type the path
                    let opened = self.pick.begin(&f.label_of(i), &f.value(i), i);
                    self.form = Some((f, t));
                    if opened {
                        Got::Nothing
                    } else {
                        Got::Browse
                    }
                }
                _ => {
                    self.form = Some((f, t));
                    Got::Nothing
                }
            };
        }
        match ev {
            UiEvent::Tick => Got::Tick,
            UiEvent::Key(UiKey::Esc) => Got::Leave,
            UiEvent::Key(k) => Got::Key(*k),
            UiEvent::Action(a) => {
                let a = *a;
                if self.scroll.as_ref().is_some_and(|s| s.owns(a)) {
                    if let Some(s) = self.scroll.as_mut() {
                        s.action(a);
                    }
                    Got::Nothing
                } else if a >= A_DYN {
                    match self.acts.get((a - A_DYN) as usize).copied() {
                        Some(x) => Got::Act(x),
                        None => Got::Nothing,
                    }
                } else {
                    Got::Nothing
                }
            }
            other => {
                if let Some(s) = self.scroll.as_mut() {
                    s.event(other);
                }
                Got::Nothing
            }
        }
    }

    /// Start a frame: forget the controls of the last one and take the scroll area out to draw into.
    pub fn begin(&mut self) -> ScrollArea {
        self.acts.clear();
        self.scroll.take().unwrap_or_else(|| ScrollArea::new(A_SCROLL))
    }

    pub fn end(&mut self, sc: ScrollArea) {
        self.scroll = Some(sc);
    }

    /// The form and the question over the page.
    pub fn overlays(&self, canvas: &mut dyn Canvas, th: &Theme, m: &Metrics) {
        let (w, h) = canvas.size();
        let full = Rect::new(0.0, 0.0, w, h);
        if let Some((d, _)) = &self.ask {
            d.draw(canvas, th, m, full);
        }
        if let Some((f, _)) = &self.form {
            f.draw(canvas, th, m, full);
        }
        self.pick.draw(canvas, th, m);
    }
}
