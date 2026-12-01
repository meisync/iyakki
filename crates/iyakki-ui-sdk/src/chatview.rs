//! `ChatView`: the IYAKKI assistant as a component an SDK app places in its layout (docs/development/UI-SDK.md, "Embedding the assistant").
//!
//! The app keeps a `ChatView` in its state, gives it an [`AssistantPort`] (the core's), a [`SessionConfig`] (a conversation name, the tools
//! the app offers, the context) and a rectangle to draw in. The view owns the conversation on screen: the transcript, the field, the
//! approval card, the model and role choice. It draws through [`Canvas`], so it works in the shell, in a browser or client (display
//! list) and as a WASM tile, with the colours and size class of the host.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   for inv in chat.tick() { let r = self.run_tool(&inv); chat.answer(&inv, r); }
//! event(Action): if chat.owns(a) { chat.action(a) }      event(Key/Text): chat.key(k) / chat.text(t) first
//! view:          chat.draw(c, th, &metrics, rect)         context changed: chat.set_context(items)
//! ```
//! An app tool runs in the app, never in the view: the view hands out a [`ToolInvocation`] and the app answers it. A tool that asks has
//! already been allowed by the person (through the core) when the invocation arrives.

use crate::assistant::{AssistError, AssistantPort, Choice, ChatEvent, ContextItem, SessionConfig, Speaker};
use crate::canvas::{Canvas, TextStyle};
use crate::chatmd::{self, DrawLine};
use crate::event::{Gesture, UiKey};
use crate::scrollroute::{steps, DragWheel, WHEEL_LINES};
use crate::geom::Rect;
use crate::size::{Metrics, SizeClass, TypeRole};
use crate::tokens::{Line, Radius, Space};
use crate::theme::Theme;
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// How many action numbers a chat view uses, from the base the app gave it.
pub const ACTIONS: u32 = 8;
/// The narrowest the input field may get beside Send, in text sizes; under it Send goes on a row below.
const FIELD_MIN_EM: f32 = 8.0;
const A_FIELD: u32 = 0;
const A_SEND: u32 = 1;
const A_STOP: u32 = 2;
const A_ALLOW: u32 = 3;
const A_DENY: u32 = 4;
const A_MODEL: u32 = 5;
const A_ROLE: u32 = 6;
/// Back to the newest line (drawn while the conversation is scrolled back).
const A_NEWEST: u32 = 7;
/// The lines a Page Up or Page Down moves the transcript.
const PAGE_LINES: usize = 10;
/// The longest message the field takes.
pub const MAX_INPUT: usize = 2000;
/// The transcript keeps this many entries (older ones are dropped from the screen; the core keeps the history).
const MAX_ENTRIES: usize = 200;

/// An app tool the model called and the person allowed: run it and answer with [`ChatView::answer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolInvocation {
    pub call: String,
    /// The app's plain tool name.
    pub tool: String,
    /// The arguments as JSON text, checked against the schema the app declared.
    pub args: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub call: String,
    pub tool: String,
    pub summary: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolState {
    Asked,
    Allowed,
    Denied,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    User(String),
    Assistant(String),
    Tool { call: String, tool: String, state: ToolState, text: String },
    Note(String),
    Error(String),
}

pub struct ChatView {
    port: Box<dyn AssistantPort>,
    cfg: SessionConfig,
    base: u32,
    opened: bool,
    pub entries: Vec<Entry>,
    partial: String,
    busy: bool,
    approval: Option<Approval>,
    pub input: String,
    pub focused: bool,
    error: Option<String>,
    models: Vec<Choice>,
    roles: Vec<Choice>,
    model_at: Option<usize>,
    role_at: Option<usize>,
    scroll_back: usize,
    drag: DragWheel,
    ticks: u32,
    /// App tool calls that were read and not yet handed to the app.
    ready: Vec<ToolInvocation>,
    /// Width at the right end of the input row that the host keeps for a button of its own (the on-screen keyboard's); Send stays left of it. 0: none.
    pub reserve_right: f32,
    /// Drawn as a page of its own (the CHAT screen): no panel round it, the column centred and at most 64 text sizes wide, an input field two rows high.
    pub page: bool,
    /// The app's chips at the right end of the footer line.
    pub footer_chips: Vec<FooterChip>,
    /// The action of the paste icon in the input field (the app answers it); `None`: no icon.
    pub paste_action: Option<u32>,
    /// The host's check just before a message goes (F-SDK-311): `Err(sentence)` refuses it, the sentence is shown and the text stays in the field.
    before_send: Option<BeforeSend>,
    /// How many ticks pass between two reads of the port while an answer comes and while none does; the host may change them, a port may say its own.
    poll_busy: u32,
    poll_idle: u32,
}

/// What an app hands the view to be asked before a message goes.
pub type BeforeSend = Box<dyn FnMut(&str) -> Result<(), String>>;

/// The ticks between two reads of the port while an answer is coming (about ten a second at the shell's heartbeat).
pub const POLL_BUSY: u32 = 3;
/// The ticks between two reads of the port while nothing is coming.
pub const POLL_IDLE: u32 = 30;

impl ChatView {
    pub fn new(port: Box<dyn AssistantPort>, cfg: SessionConfig, action_base: u32) -> ChatView {
        ChatView { port, cfg, base: action_base, opened: false, entries: Vec::new(), partial: String::new(), busy: false, approval: None, input: String::new(), focused: false, error: None, models: Vec::new(), roles: Vec::new(), model_at: None, role_at: None, scroll_back: 0, drag: DragWheel::new(), ticks: 0, ready: Vec::new(), reserve_right: 0.0, page: false, footer_chips: Vec::new(), paste_action: None, before_send: None, poll_busy: POLL_BUSY, poll_idle: POLL_IDLE }
    }

    /// The action number of the Send button: an app that must do something just before a message goes (the chat desk tells its port what goes with it)
    /// sees this action first and then hands it on to [`ChatView::action`].
    pub fn send_action(&self) -> u32 {
        self.base + A_SEND
    }

    /// Ask the app before every message goes (instead of watching for [`ChatView::send_action`]): the hook gets the text and may refuse it with a sentence, which is
    /// shown like any other refusal; the text then stays in the field and nothing is sent.
    pub fn set_before_send(&mut self, hook: BeforeSend) {
        self.before_send = Some(hook);
    }

    /// The host owns how often the view reads its port: every `busy` ticks while an answer is coming and every `idle` ticks otherwise (never less than one). A
    /// port that has an opinion of its own ([`AssistantPort::refresh_ticks`]) overrides it.
    pub fn set_refresh(&mut self, busy: u32, idle: u32) {
        self.poll_busy = busy.max(1);
        self.poll_idle = idle.max(1);
    }

    /// The ticks between two reads now: (while an answer comes, otherwise).
    pub fn refresh(&self) -> (u32, u32) {
        self.port.refresh_ticks().map_or((self.poll_busy, self.poll_idle), |(b, i)| (b.max(1), i.max(1)))
    }

    /// Whether an action number belongs to this view.
    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn pending_approval(&self) -> Option<&Approval> {
        self.approval.as_ref()
    }

    /// The last refusal or failure as a sentence (also in the transcript).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// True while the field has focus: the host shows the on-screen keyboard.
    pub fn wants_keyboard(&self) -> bool {
        self.focused
    }

    fn fail(&mut self, e: AssistError) {
        let s = e.sentence();
        self.error = Some(s.clone());
        self.busy = false;
        self.entries.push(Entry::Error(s));
        self.trim();
    }

    fn trim(&mut self) {
        if self.entries.len() > MAX_ENTRIES {
            let n = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..n);
        }
    }

    /// Open the session once (the first tick, send or context change). A refusal is shown and tried again at the next message.
    fn ensure_open(&mut self) -> bool {
        if self.opened {
            return true;
        }
        let mut opened = self.port.open(&self.cfg);
        // a model or role the person chose earlier may be gone (a provider switched off): the session opens with the default instead of not at all
        if matches!(&opened, Err(AssistError::Refused(w)) if w.contains("not one of the choices")) && (self.cfg.model.is_some() || self.cfg.role.is_some()) {
            self.cfg.model = None;
            self.cfg.role = None;
            opened = self.port.open(&self.cfg);
        }
        match opened {
            Ok(resumed) => {
                self.opened = true;
                self.error = None;
                self.models = self.port.models();
                self.roles = self.port.roles();
                self.model_at = self.cfg.model.as_ref().and_then(|m| self.models.iter().position(|c| &c.id == m));
                self.role_at = self.cfg.role.as_ref().and_then(|r| self.roles.iter().position(|c| &c.id == r));
                if resumed {
                    // a conversation that is still running is followed: its answer keeps coming into the transcript
                    self.busy = self.port.running();
                    for h in self.port.history() {
                        self.entries.push(match h.who {
                            Speaker::User => Entry::User(h.text),
                            Speaker::Assistant => Entry::Assistant(h.text),
                            Speaker::Tool => Entry::Note(h.text),
                        });
                    }
                    self.trim();
                }
                true
            }
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    /// Open the session now (it is otherwise opened by the first message or choice), so the model and role buttons show at once. A refusal is
    /// shown in the transcript like any other, and the next message tries again.
    pub fn open(&mut self) -> bool {
        self.ensure_open()
    }

    /// Attach what the person is looking at now (replaces the earlier context).
    pub fn set_context(&mut self, items: Vec<ContextItem>) {
        if self.cfg.context == items {
            return;
        }
        self.cfg.context = items;
        if self.opened {
            if let Err(e) = self.port.set_context(&self.cfg.context) {
                self.fail(e);
            }
        }
    }

    /// Send a message as the person. A refusal (the assistant is busy, the core says no) is shown and the text stays in the field.
    pub fn send(&mut self, text: &str) -> bool {
        let t = text.trim();
        if t.is_empty() || self.busy || !self.ensure_open() {
            return false;
        }
        if let Some(hook) = self.before_send.as_mut() {
            if let Err(why) = hook(t) {
                self.fail(AssistError::Refused(why));
                return false;
            }
        }
        match self.port.send(t) {
            Ok(()) => {
                self.entries.push(Entry::User(t.to_string()));
                self.trim();
                self.busy = true;
                self.error = None;
                self.partial.clear();
                self.scroll_back = 0;
                self.read_events();
                true
            }
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }

    pub fn cancel(&mut self) {
        if self.busy {
            if let Err(e) = self.port.cancel() {
                self.fail(e);
            }
            self.approval = None;
            self.read_events();
        }
    }

    /// Answer an app tool call (what the app did, or why it could not).
    pub fn answer(&mut self, inv: &ToolInvocation, result: Result<String, String>) {
        let (ok, text) = match result {
            Ok(t) => (true, t),
            Err(t) => (false, t),
        };
        if let Err(e) = self.port.answer(&inv.call, ok, &text) {
            self.fail(e);
        }
        self.read_events();
    }

    /// Read what the session says now (every tick while an answer is coming, every tenth tick otherwise) and return the app tool calls.
    pub fn tick(&mut self) -> Vec<ToolInvocation> {
        self.ticks = self.ticks.wrapping_add(1);
        let (busy, idle) = self.refresh();
        let every = if self.busy { busy } else { idle };
        if self.opened && self.ticks.is_multiple_of(every) {
            self.read_events();
        }
        std::mem::take(&mut self.ready)
    }

    /// Read the events now and return the app tool calls that are ready.
    pub fn pump(&mut self) -> Vec<ToolInvocation> {
        self.read_events();
        std::mem::take(&mut self.ready)
    }

    fn read_events(&mut self) {
        if !self.opened {
            return;
        }
        for ev in self.port.poll() {
            let ends = ev.ends_turn();
            match ev {
                ChatEvent::Partial(t) => self.partial = t,
                ChatEvent::Note(t) => self.entries.push(Entry::Note(t)),
                ChatEvent::ToolRequest { call, tool, args } => self.entries.push(Entry::Tool { call, tool, state: ToolState::Asked, text: args }),
                ChatEvent::Approval { call, tool, summary, detail } => {
                    // the field gives up the focus, so `y` and `n` answer the card at once (tap the field to type again)
                    self.focused = false;
                    self.approval = Some(Approval { call, tool, summary, detail });
                }
                ChatEvent::Decision { call, approved, .. } => {
                    if self.approval.as_ref().is_some_and(|a| a.call == call) {
                        self.approval = None;
                    }
                    self.set_state(&call, if approved { ToolState::Allowed } else { ToolState::Denied }, None);
                }
                ChatEvent::ToolCall { call, tool, args } => self.ready.push(ToolInvocation { call, tool, args }),
                ChatEvent::ToolResult { call, ok, text, .. } => self.set_state(&call, if ok { ToolState::Done } else { ToolState::Failed }, Some(text)),
                ChatEvent::Final(t) => {
                    self.partial.clear();
                    self.entries.push(Entry::Assistant(t));
                }
                ChatEvent::Failed(e) => {
                    self.partial.clear();
                    self.error = Some(e.clone());
                    self.entries.push(Entry::Error(e));
                }
                ChatEvent::Stopped(r) => {
                    self.partial.clear();
                    self.entries.push(Entry::Note(r));
                }
            }
            if ends {
                self.busy = false;
                self.approval = None;
            }
        }
        self.trim();
    }

    fn set_state(&mut self, call: &str, state: ToolState, text: Option<String>) {
        if let Some(Entry::Tool { state: s, text: t, .. }) = self.entries.iter_mut().rev().find(|e| matches!(e, Entry::Tool { call: c, .. } if c == call)) {
            *s = state;
            if let Some(x) = text {
                *t = x;
            }
        }
    }

    fn decide(&mut self, approve: bool) {
        if let Some(a) = self.approval.take() {
            if let Err(e) = self.port.decide(&a.call, approve) {
                self.fail(e);
            }
            self.read_events();
        }
    }

    /// The next choice of the list after the current one (the chip of an app that has no chooser of its own).
    fn cycle(&mut self, models: bool) {
        if !self.ensure_open() {
            return;
        }
        let (list, at) = if models { (&self.models, self.model_at) } else { (&self.roles, self.role_at) };
        if list.is_empty() {
            return;
        }
        let next = at.map_or(0, |i| (i + 1) % list.len());
        let id = list[next].id.clone();
        self.choose(models, &id);
    }

    /// The models (`true`) or the roles the person may choose between, and the index of the one now chosen (the first one is the default). The
    /// session is opened first, so the lists are there.
    pub fn choices(&mut self, models: bool) -> (Vec<Choice>, usize) {
        self.ensure_open();
        if models {
            (self.models.clone(), self.model_at.unwrap_or(0))
        } else {
            (self.roles.clone(), self.role_at.unwrap_or(0))
        }
    }

    /// Choose a model (`true`) or a role by its id for the next message. A refusal is shown in the transcript and nothing changes.
    pub fn choose(&mut self, models: bool, id: &str) {
        if !self.ensure_open() {
            return;
        }
        let list = if models { &self.models } else { &self.roles };
        let Some(at) = list.iter().position(|c| c.id == id) else {
            self.fail(AssistError::Refused("that is not one of the choices".into()));
            return;
        };
        let r = if models { self.port.choose(Some(id), None) } else { self.port.choose(None, Some(id)) };
        match r {
            Ok(()) => {
                if models {
                    self.model_at = Some(at);
                    self.cfg.model = Some(id.to_string());
                } else {
                    self.role_at = Some(at);
                    self.cfg.role = Some(id.to_string());
                }
            }
            Err(e) => self.fail(e),
        }
    }

    /// The action numbers of the Model and the Role chips (an app with a chooser of its own answers them itself instead of calling [`ChatView::action`]).
    pub fn chooser_actions(&self) -> (u32, u32) {
        (self.base + A_MODEL, self.base + A_ROLE)
    }

    /// A hit region of this view was used. Returns whether the action was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_FIELD => self.focused = true,
            A_SEND => {
                let t = std::mem::take(&mut self.input);
                if !self.send(&t) {
                    self.input = t;
                }
            }
            A_STOP => self.cancel(),
            A_ALLOW => self.decide(true),
            A_DENY => self.decide(false),
            A_MODEL => self.cycle(true),
            A_ROLE => self.cycle(false),
            A_NEWEST => self.scroll_back = 0,
            _ => {}
        }
        true
    }

    /// A key. Returns whether the view used it (the app then does not). With the field focused every key is the field's; without it only
    /// `y` and `n` while an approval card is showing.
    pub fn key(&mut self, k: UiKey) -> bool {
        if self.focused {
            match k {
                UiKey::Char(c) if !c.is_control() => {
                    if self.input.chars().count() < MAX_INPUT {
                        self.input.push(c);
                    }
                }
                UiKey::Backspace => {
                    self.input.pop();
                }
                UiKey::Enter => {
                    let t = std::mem::take(&mut self.input);
                    if !self.send(&t) {
                        self.input = t;
                    }
                }
                UiKey::Esc | UiKey::Tab => self.focused = false,
                UiKey::Up => self.scroll_back = self.scroll_back.saturating_add(1),
                UiKey::Down => self.scroll_back = self.scroll_back.saturating_sub(1),
                UiKey::PageUp => self.scroll_page(true),
                UiKey::PageDown => self.scroll_page(false),
                UiKey::End => self.scroll_back = 0,
                _ => {}
            }
            return true;
        }
        if self.approval.is_some() {
            match k {
                UiKey::Char('y') | UiKey::Char('Y') => {
                    self.decide(true);
                    return true;
                }
                UiKey::Char('n') | UiKey::Char('N') => {
                    self.decide(false);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// Typed, pasted or composed text for the focused field.
    pub fn text(&mut self, t: &str) -> bool {
        if !self.focused {
            return false;
        }
        for c in t.chars().filter(|c| !c.is_control() || *c == '\n') {
            if c == '\n' {
                continue;
            }
            if self.input.chars().count() < MAX_INPUT {
                self.input.push(c);
            }
        }
        true
    }

    /// A page up (towards older lines) or down: ten lines.
    pub fn scroll_page(&mut self, up: bool) {
        self.scroll_back = if up { self.scroll_back.saturating_add(PAGE_LINES) } else { self.scroll_back.saturating_sub(PAGE_LINES) };
    }

    /// The wheel over the transcript (positive: towards older lines).
    pub fn wheel(&mut self, d: i32) {
        self.scroll_back = (self.scroll_back as i64 + WHEEL_LINES * steps(d)).max(0) as usize;
    }

    /// A finger's drag over the view scrolls it like the wheel (the content follows the finger). True when the gesture was the view's.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        match self.drag.feed(g) {
            Some(n) => {
                if n != 0 {
                    self.wheel(n);
                }
                true
            }
            None => false,
        }
    }

    /// How many lines the transcript is scrolled back from the newest (0: the newest line is shown).
    pub fn scroll_back_lines(&self) -> usize {
        self.scroll_back
    }

    /// The transcript as plain lines (for tests and a screen reader summary).
    pub fn transcript(&self) -> Vec<String> {
        let mut v: Vec<String> = self.entries.iter().map(entry_text).collect();
        if !self.partial.is_empty() {
            v.push(format!("Assistant: {}", self.partial));
        }
        v
    }

    /// The model the next message goes to, as the footer line says it (`default` until the person chooses one).
    pub fn model_word(&self) -> String {
        self.model_at.and_then(|i| self.models.get(i)).map_or("default".to_string(), |c| c.label.clone())
    }

    /// The role the next message goes with, as the Role chip says it.
    pub fn role_word(&self) -> String {
        self.role_at.and_then(|i| self.roles.get(i)).map_or("default".to_string(), |c| c.label.clone())
    }

    /// Draw the view inside `area` (never outside it). Radii, gaps, text sizes and shadows are the skin's (`m.tokens`).
    ///
    /// The look is the CHAT screen's: the person's message is an outlined box the width of the column, the assistant's words follow as plain
    /// text, tools and notes are small and quiet; under the conversation one footer line (what the model is, the Model and Role choosers, the
    /// app's own chips at the right) and the input row with its paste icon and Send. With [`ChatView::page`] the view is a page of its own: no
    /// panel round it, the column centred and at most 64 text sizes wide, and an input field two rows high.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.drag.frame(area, m.control_h());
        let t = m.control_h();
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        if !self.page {
            widgets::panel(c, th, m, area);
        }
        let inner = area.inset(md);
        let small = m.size(TypeRole::Small);
        let top = inner.y;

        // ---- the input row at the bottom: the field (with the paste icon in it) and Send or Stop; Send goes under the field when the field would
        // be left too narrow. The host may keep a corner of the pane for a button of its own (the on-screen keyboard's): nothing of the row goes
        // under it.
        let (btn_label, btn_action) = if self.busy { ("Stop", self.base + A_STOP) } else { ("Send", self.base + A_SEND) };
        let send_w = widgets::button_width(c, m, btn_label).min(inner.w);
        let row_w = (inner.w - self.reserve_right.clamp(0.0, inner.w * 0.4)).max(0.0);
        let stacked = row_w - send_w - sm < m.em(FIELD_MIN_EM);
        let field_h = if self.page { 2.0 * t } else { t };
        let input_row = if stacked {
            let by = (inner.bottom() - t).max(top);
            let fy = (by - field_h - sm).max(top);
            let fr = Rect::new(inner.x, fy, inner.w, field_h);
            widgets::field(c, th, m, fr, "Ask the assistant", &self.input, self.focused, self.base + A_FIELD);
            self.paste_icon(c, th, m, fr);
            widgets::button(c, th, m, Rect::new(inner.x, by, send_w.min(row_w), t), btn_label, btn_action, !self.busy);
            Rect::new(inner.x, fy, inner.w, by + t - fy)
        } else {
            let input_row = Rect::new(inner.x, (inner.bottom() - field_h).max(top), inner.w, field_h);
            let field_w = (row_w - send_w - sm).max(0.0);
            let fr = Rect::new(input_row.x, input_row.y, field_w, field_h);
            widgets::field(c, th, m, fr, "Ask the assistant", &self.input, self.focused, self.base + A_FIELD);
            self.paste_icon(c, th, m, fr);
            let b = Rect::new(input_row.x + field_w + sm, input_row.bottom() - t, send_w.min((row_w - field_w - sm).max(0.0)), t);
            widgets::button(c, th, m, b, btn_label, btn_action, !self.busy);
            input_row
        };
        let mut bottom = input_row.y - xs;

        // ---- the footer: the model in words and the choosers at the left, the app's chips at the right. Beside each other when they fit; when they
        // do not the chips wrap onto more rows (the words give way first), so no chooser or chip ever leaves the pane.
        let status = format!("model: {}", self.model_word());
        let mut left: Vec<ButtonSpec> = Vec::new();
        let (model_label, role_label) = (format!("Model: {}", self.model_word()), format!("Role: {}", self.role_word()));
        if !self.models.is_empty() {
            left.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new(&model_label, self.base + A_MODEL, false) });
        }
        if !self.roles.is_empty() {
            left.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new(&role_label, self.base + A_ROLE, false) });
        }
        let right: Vec<ButtonSpec> = self.footer_chips.iter().map(|k| ButtonSpec { variant: Some(if k.on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(&k.label, k.action, k.on) }).collect();
        let lw: Vec<f32> = left.iter().map(|b| widgets::button_width(c, m, b.label).min(inner.w)).collect();
        let rw: Vec<f32> = right.iter().map(|b| widgets::button_width(c, m, b.label).min(inner.w)).collect();
        let status_w = c.measure(small, &status, TextStyle::Regular) + sm;
        let chips_w = |ws: &[f32]| ws.iter().sum::<f32>() + xs * ws.len().saturating_sub(1) as f32;
        let show_status = !left.is_empty() && status_w + chips_w(&lw) <= inner.w;
        // the rows of the left group: greedy, from the left edge (the words take the start of the first row)
        let mut left_rows: Vec<Vec<usize>> = Vec::new();
        let mut x = if show_status { status_w } else { 0.0 };
        for (i, w) in lw.iter().enumerate() {
            if left_rows.is_empty() || (x > 0.0 && x + w > inner.w + 0.5) {
                left_rows.push(Vec::new());
                x = 0.0;
            }
            left_rows.last_mut().expect("a row was just made").push(i);
            x += w + xs;
        }
        let first_row_w = left_rows.first().map_or(0.0, |r| (if show_status { status_w } else { 0.0 }) + chips_w(&r.iter().map(|i| lw[*i]).collect::<Vec<_>>()));
        let beside = left_rows.len() <= 1 && first_row_w + md + chips_w(&rw) <= inner.w;
        // the rows of the right group when they do not go beside the left one
        let mut right_rows: Vec<Vec<usize>> = Vec::new();
        if !beside && !right.is_empty() {
            let mut x = 0.0;
            for (i, w) in rw.iter().enumerate() {
                if right_rows.is_empty() || (x > 0.0 && x + w > inner.w + 0.5) {
                    right_rows.push(Vec::new());
                    x = 0.0;
                }
                right_rows.last_mut().expect("a row was just made").push(i);
                x += w + xs;
            }
        }
        let rows = left_rows.len() + right_rows.len() + usize::from(left_rows.is_empty() && beside && !right.is_empty());
        let foot_h = rows as f32 * t + rows.saturating_sub(1) as f32 * xs;
        let mut y = (bottom - foot_h).max(top);
        // the right group on rows of its own, above
        for row in &right_rows {
            let mut x = if right_rows.len() == 1 { inner.right() - chips_w(&row.iter().map(|i| rw[*i]).collect::<Vec<_>>()) } else { inner.x };
            for i in row {
                widgets::button_with(c, th, m, Rect::new(x, y, rw[*i], t), &right[*i]);
                x += rw[*i] + xs;
            }
            y += t + xs;
        }
        // the left group: the words, then the choosers
        for (n, row) in left_rows.iter().enumerate() {
            let mut x = inner.x;
            if n == 0 && show_status {
                c.text(x, y + ((t - small) / 2.0).max(0.0), small, th.muted, &status, TextStyle::Regular);
                x += status_w;
            }
            for i in row {
                widgets::button_with(c, th, m, Rect::new(x, y, lw[*i], t), &left[*i]);
                x += lw[*i] + xs;
            }
            if n == 0 && beside {
                let mut rx = inner.right() - chips_w(&rw);
                for (i, b) in right.iter().enumerate() {
                    widgets::button_with(c, th, m, Rect::new(rx, y, rw[i], t), b);
                    rx += rw[i] + xs;
                }
            }
            y += t + xs;
        }
        if left_rows.is_empty() && beside && !right.is_empty() {
            let mut rx = inner.right() - chips_w(&rw);
            for (i, b) in right.iter().enumerate() {
                widgets::button_with(c, th, m, Rect::new(rx, y, rw[i], t), b);
                rx += rw[i] + xs;
            }
        }
        bottom = (bottom - foot_h).max(top) - sm;

        // a refusal
        let small_c = m.size(TypeRole::Caption);
        if let Some(e) = self.error.clone() {
            let lines = wrap(c, small_c, TextStyle::Regular, &e, inner.w);
            let lead = m.leading(small_c);
            let h = lead * lines.len().min(2) as f32;
            if bottom - h > top {
                for (i, l) in lines.iter().take(2).enumerate() {
                    c.text(inner.x, bottom - h + i as f32 * lead, small_c, th.err, l, TextStyle::Regular);
                }
                bottom -= h + m.gap(Space::Xs);
            }
        }
        // the approval card
        if let Some(a) = self.approval.clone() {
            let size = m.size(TypeRole::Body);
            let lead = m.leading(size);
            let lines = wrap(c, size, TextStyle::Bold, &format!("Allow: {}", a.summary), inner.w - 2.0 * md);
            let shown = lines.len().min(3);
            let h = shown as f32 * lead + t + 2.0 * md + sm;
            if bottom - h > top {
                let card = Rect::new(inner.x, bottom - h, inner.w, h);
                let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
                c.outline(card, rad, m.tokens.focus_width(), th.amber);
                for (i, l) in lines.iter().take(shown).enumerate() {
                    c.text(card.x + md, card.y + sm + i as f32 * lead, size, th.text, l, TextStyle::Bold);
                }
                let by = card.bottom() - t - sm;
                let bw = ((card.w - md - 2.0 * md) / 2.0).max(0.0);
                widgets::button(c, th, m, Rect::new(card.x + md, by, bw, t), "Allow", self.base + A_ALLOW, true);
                widgets::button(c, th, m, Rect::new(card.x + 2.0 * md + bw, by, bw, t), "Deny", self.base + A_DENY, false);
                bottom -= h + sm;
            }
        }

        // ---- the transcript: the person's message as an outlined box the width of the column, the assistant's words as plain text under it
        let full = Rect::new(inner.x, top, inner.w, (bottom - top).max(0.0));
        let col_w = if self.page { full.w.min(m.em(COLUMN_EM)) } else { full.w };
        let log = Rect::new(full.x + (full.w - col_w) / 2.0, full.y, col_w, full.h);
        let size = m.size(if m.class == SizeClass::Expanded { TypeRole::Large } else { TypeRole::Body });
        let lh = m.leading(size);
        let gap = m.gap(Space::Md);
        let mut blocks: Vec<Bubble> = Vec::new();
        for e in &self.entries {
            blocks.push(bubble_of(c, m, e, size, log.w));
        }
        if !self.partial.is_empty() {
            blocks.push(bubble_of(c, m, &Entry::Assistant(self.partial.clone()), size, log.w));
        } else if self.busy && self.approval.is_none() {
            blocks.push(bubble_of(c, m, &Entry::Note("Assistant is working...".into()), size, log.w));
        }
        if blocks.is_empty() && self.error.is_none() {
            let lines = wrap(c, size, TextStyle::Regular, "Ask something, or give the assistant a task in this app.", log.w);
            c.clipped(log, &mut |cc| {
                for (i, l) in lines.iter().enumerate() {
                    cc.text(log.x, log.y + i as f32 * lh, size, th.dim, l, TextStyle::Regular);
                }
            });
            return;
        }
        let total: f32 = blocks.iter().map(|b| b.h + gap).sum::<f32>() - if blocks.is_empty() { 0.0 } else { gap };
        let max_px = (total - log.h).max(0.0);
        let max_back = (max_px / lh).ceil() as usize;
        self.scroll_back = self.scroll_back.min(max_back);
        let back_px = (self.scroll_back as f32 * lh).min(max_px);
        // the newest message sits at the bottom of the pane once the conversation is longer than the pane
        let mut y = log.y - max_px + back_px;
        let (padx, pady) = (m.gap(Space::Md), m.gap(Space::Sm));
        c.clipped(log, &mut |cc| {
            for b in &blocks {
                if y + b.h >= log.y && y <= log.bottom() {
                    let x = log.x;
                    let (tx, mut ty) = match b.tone {
                        Tone::User => {
                            let r = Rect::new(x, y, log.w, b.h);
                            let rad = widgets::surface(cc, th, m, r, th.card_sel, Radius::Md, false);
                            cc.outline(r, rad, m.line(Line::Normal), th.accent);
                            (x + padx, y + pady)
                        }
                        // the assistant's words are indented a little under the person's box
                        _ => (x + padx + sm, y),
                    };
                    let ink = match b.tone {
                        Tone::Quiet => th.muted,
                        Tone::Problem => th.err,
                        _ => th.text,
                    };
                    let col_w = (log.w - (tx - x)).max(0.0);
                    for l in &b.lines {
                        chatmd::draw_line(cc, th, m, l, tx, ty, col_w, ink);
                        ty += l.before + m.leading(l.size);
                    }
                }
                y += b.h + gap;
            }
        });
        // a scroll bar when the conversation is longer than the pane (a touch screen sees where it is), and a way back to the newest line
        if max_px > 0.0 {
            let bar_w = m.line(Line::Thick);
            let thumb_h = (log.h * log.h / total.max(1.0)).max(2.0 * md).min(log.h);
            let at = 1.0 - (back_px / max_px).min(1.0);
            c.rrect(Rect::new(log.right() - bar_w, log.y + (log.h - thumb_h) * at, bar_w, thumb_h), bar_w / 2.0, th.dim);
            if self.scroll_back > 0 {
                let label = "Newest";
                let w = widgets::button_width(c, m, label).min(log.w);
                widgets::button(c, th, m, Rect::new(log.right() - w - bar_w - xs, (log.bottom() - t - xs).max(log.y), w, t), label, self.base + A_NEWEST, true);
            }
        }
    }

    /// The paste icon at the top right inside the input field (an icon button of the app's: the action is its own).
    fn paste_icon(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, field: Rect) {
        let Some(action) = self.paste_action else { return };
        let side = m.control_h();
        let r = Rect::new(field.right() - side - m.gap(Space::Xs), field.y + m.gap(Space::Xs), side, side);
        if field.w > r.w * PASTE_ROOM {
            crate::icons::icon_button(c, th, m, r, "clipboard", "Paste", action);
        }
    }
}

/// The field must be this many times wider than the paste icon for the icon to show.
const PASTE_ROOM: f32 = 3.0;
/// How wide the conversation column of a page-style view is, in text sizes.
const COLUMN_EM: f32 = 64.0;

/// One chip the app puts at the right end of the footer line (the CHAT screen's Read aloud, Approvals and Agent chips live there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FooterChip {
    pub label: String,
    pub action: u32,
    /// Drawn filled (the switch is on).
    pub on: bool,
}

/// Whose words a message holds, which decides how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    User,
    Assistant,
    /// A tool, a note: small and quiet.
    Quiet,
    Problem,
}

/// One message laid out: its words broken into lines and the height it takes.
struct Bubble {
    tone: Tone,
    lines: Vec<DrawLine>,
    h: f32,
}

/// Lay one entry out in a column `avail` wide. The assistant's words are read for headings, lists, code and bold (F-SDK-311); the person's words and the
/// quiet lines are drawn as written.
fn bubble_of(c: &mut dyn Canvas, m: &Metrics, e: &Entry, body: f32, avail: f32) -> Bubble {
    let (tone, text) = match e {
        Entry::User(t) => (Tone::User, t.clone()),
        Entry::Assistant(t) => (Tone::Assistant, t.clone()),
        Entry::Error(_) => (Tone::Problem, entry_text(e)),
        Entry::Tool { state: ToolState::Failed | ToolState::Denied, .. } => (Tone::Problem, entry_text(e)),
        Entry::Tool { .. } | Entry::Note(_) => (Tone::Quiet, entry_text(e)),
    };
    let size = if tone == Tone::Quiet { m.size(TypeRole::Small).min(body) } else { body };
    let (padx, pady) = (m.gap(Space::Md), m.gap(Space::Sm));
    let inset = if tone == Tone::User { 2.0 * padx } else { 2.0 * padx + m.gap(Space::Sm) };
    let lines = chatmd::layout(c, m, &text, size, (avail - inset).max(size), tone == Tone::Assistant);
    let h = chatmd::height(m, &lines) + if tone == Tone::User { 2.0 * pady } else { 0.0 };
    Bubble { tone, lines, h }
}

fn entry_text(e: &Entry) -> String {
    match e {
        Entry::User(t) => format!("You: {t}"),
        Entry::Assistant(t) => format!("Assistant: {t}"),
        Entry::Tool { tool, state, text, .. } => {
            let s = match state {
                ToolState::Asked => "asked",
                ToolState::Allowed => "allowed",
                ToolState::Denied => "not allowed",
                ToolState::Done => "done",
                ToolState::Failed => "failed",
            };
            if matches!(state, ToolState::Done | ToolState::Failed) { format!("Tool {tool} {s}: {text}") } else { format!("Tool {tool} {s}") }
        }
        Entry::Note(t) => format!("Note: {t}"),
        Entry::Error(t) => format!("Problem: {t}"),
    }
}

/// Break `s` into lines that each measure at most `max_w` (on words; a word longer than a line is cut). Empty lines of the text stay.
pub fn wrap(c: &mut dyn Canvas, size: f32, style: TextStyle, s: &str, max_w: f32) -> Vec<String> {
    let max_w = max_w.max(size);
    let mut out = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if c.measure(size, &cand, style) <= max_w {
                line = cand;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // a word longer than the line is cut by characters
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if c.measure(size, &piece, style) > max_w && piece.chars().count() > 1 {
                    piece.pop();
                    out.push(std::mem::take(&mut piece));
                    piece.push(ch);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}
