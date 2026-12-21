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

use crate::askcard::{self, AskCard, AskQuestion, Outcome};
use crate::assistant::{AssistError, AssistantPort, Choice, ChatEvent, ContextItem, ContextKind, SessionConfig, Speaker, COST_NO_MODEL, QUESTIONS_ITEM, KEYLESS_ENABLE_TOOL, KEYLESS_GROUP, KEYLESS_PREFIX};
use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use std::collections::BTreeSet;
use crate::chatmd::{self, DrawLine};
use crate::assistant::PictureAnswer;
use crate::richtext::{self, RichEvent, RichText};
use crate::ctxmenu::{ContextMenu, MenuEvent, MenuItem};
use crate::event::{Gesture, Mods, Phase, Pointer, UiEvent, UiKey};
use crate::selecttext::{SelEvent, SelectableText};
use crate::textsearch::{self, TextSearch};
use crate::scrollroute::{steps, DragWheel, WHEEL_LINES};
use crate::geom::Rect;
use crate::size::{Metrics, SizeClass, TypeRole};
use crate::tokens::{Line, Radius, Space};
use crate::theme::Theme;
use crate::toast::{Kind, Toasts, Tooltip};
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// How many action numbers a chat view uses, from the base the app gave it.
pub const ACTIONS: u32 = 16;
/// F-SDK-624a: the answers with a link, a quote, a rule or a table are drawn with the SDK rich text; its action numbers follow this far from the base, and
/// the newest `MAX_RICH` of such answers are drawn so (an older one falls back to the chat's own lines).
/// KI-31100: two presses this close in time (milliseconds) and place (units) are a double click, and three a triple click (as `selecttext`).
const CLICK_MS: u64 = 450;
const CLICK_PX: f32 = 8.0;
const RICH_AT: u32 = 100;
const MAX_RICH: usize = 6;

/// F-SDK-624d: the most pictures of one conversation the view asks the core for (a model that writes a hundred addresses cannot make the core fetch them all).
const MAX_PICS: usize = 4;

/// KI-32003: the most pictures of tools one conversation asks the core for besides the [`MAX_PICS`] of answers (the person's own files, made by tools they allowed).
const MAX_TOOL_PICS: usize = 12;
/// KI-32003: the most pictures one tool result shows.
const MAX_PICS_PER_TOOL: usize = 4;

/// KI-32003: the absolute paths a finished tool's text names after `IMAGE: ` (one per line, no `.` or `..` part), in order, without repeats.
fn tool_pictures(text: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in text.lines() {
        let Some(p) = l.strip_prefix("IMAGE: ") else { continue };
        let p = p.trim();
        let ok = p.starts_with('/') && !p.ends_with('/') && !p.chars().any(char::is_control) && !p.split('/').skip(1).any(|c| c.is_empty() || c == "." || c == "..");
        if ok && !v.iter().any(|x| x == p) && v.len() < MAX_PICS_PER_TOOL {
            v.push(p.to_string());
        }
    }
    v
}

/// KI-32003: a path as the address of a markdown picture (a space, a bracket or a percent sign would end or change it), and back.
fn encode_path(p: &str) -> String {
    p.replace('%', "%25").replace(' ', "%20").replace('(', "%28").replace(')', "%29")
}

fn decode_path(u: &str) -> String {
    u.replace("%20", " ").replace("%28", "(").replace("%29", ")").replace("%25", "%")
}

/// F-SDK-624d: where one picture of an answer is: the core is asked, it arrived, or the ask is over (not offered, refused, unusable).
enum PicState {
    Asking,
    Have(crate::canvas::Image),
    Over,
}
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
/// F-SDK-8601: the Resume button of a run the core lost in an in-place restart.
const A_RESUME: u32 = 8;
/// Lane K2: the button of the first screen that asks the app to open the chooser at "Try without a key".
const A_TRY_FREE: u32 = 9;
/// F-NET-36 (D-BT-PHONE-2): "Add to my list" on the card of a phone tool for a number that is not in the person's list.
const A_ADD_LIST: u32 = 10;
/// KI-24401: the Search button, and the first of the search bar's own action numbers (field, Previous, Next, Close: `textsearch::ACTIONS`).
const A_SEARCH: u32 = 11;
const A_SEARCH_BAR: u32 = 12;
/// Lane M7 (owner, 2026-12-03): the Model and the Role chips take at most this share of the row; a longer name or error is cut inside the chip
/// (its full words are the tooltip).
const CHIP_MAX_FRAC: f32 = 0.5;
/// Lane M7: a chip may always take this many text sizes (a fixed token, not a share of the pane), so a normal label ("Model: default") is never cut on a
/// narrow pane at a big text size; only a name or error longer than that is cut.
const CHIP_ROOM_EM: f32 = 20.0;
/// Lane M7: the words the Model chip shows when the last model failure is in it (the full sentence is its tooltip and a toast).
pub const MODEL_ERROR_WORD: &str = "error";
/// Lane M7: the action numbers of the toasts follow the view's own (`ACTIONS`), so they never meet the chips' numbers.
const A_TOASTS: u32 = ACTIONS;
/// F-SDK-8601: the first words of the sentence the core gives a window whose session it no longer knows (`LOST_SESSION` of the core's embedded assistant). A
/// failure that starts with them is a restart, not a model error: the view offers Resume instead of only showing it.
pub const LOST_SESSION_PREFIX: &str = "The core was restarted";
/// KI-24401: a match the search scrolls to is put this share of the transcript's height below its top.
const JUMP_FRAC: f32 = 0.33;
/// The lines a Page Up or Page Down moves the transcript.
const PAGE_LINES: usize = 10;
/// The longest message the field takes.
pub const MAX_INPUT: usize = 2000;
/// The transcript keeps this many entries (older ones are dropped from the screen; the core keeps the history).
const MAX_ENTRIES: usize = 200;
/// KI-8026: the action numbers of the finished-tool lines follow this far from the base (one per tool line drawn, at most `MAX_ENTRIES`); a tap shows or folds the whole result.
const TOOL_AT: u32 = 4000;
/// F-ASK-1: the action numbers of the assistant's question card follow this far from the base (`askcard::ACTIONS` of them).
const ASK_AT: u32 = 4400;
/// KI-8026: a finished tool draws as one line, its first line cut at this many characters.
const TOOL_LINE_CHARS: usize = 160;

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
    /// F-SDK-7496: a message not sent yet (only drawn, never kept in `entries`).
    Pending(String),
}

/// KI-44902: what the latest request offered and cost, for the status line (`tools: 74 of 1272 \u{b7} request ~6.2k (system 0.9k, ...)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestBudget {
    pub offered: u32,
    pub total: u32,
    pub system: u64,
    pub tools: u64,
    pub history: u64,
    pub outputs: u64,
}

/// One thousand, for the short "12.8k" way of writing a count.
const KILO: u64 = 1000;

impl RequestBudget {
    pub fn words(&self) -> String {
        let k = |n: u64| if n >= KILO { format!("{:.1}k", n as f64 / KILO as f64) } else { n.to_string() };
        let sum = self.system + self.tools + self.history + self.outputs;
        format!("tools: {} of {} \u{b7} request ~{} (system {}, tools {}, chat {}, outputs {})", self.offered, self.total, k(sum), k(self.system), k(self.tools), k(self.history), k(self.outputs))
    }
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
    /// F-ASK-1: the typed question the assistant waits on (buttons, rows or a list), until it is answered, skipped, times out or the turn ends.
    question: Option<AskCard>,
    /// Seconds the waiting card has left before it times out (F-SDK-7501), as the port last said.
    approval_left: Option<u64>,
    pub input: String,
    /// F-SDK-7496: messages that could not be sent yet, oldest first. They are drawn after the transcript in the "not processed" colour and go together as
    /// one turn through [`ChatView::release_pending`]. To remove: this field, `hold`, `release_pending`, the `Tone::Pending` lines below.
    pub pending: Vec<String>,
    pub focused: bool,
    /// F-SDK-7500: draw the status line above the footer (off until the app asks, so the apps that did not ask keep their pictures).
    pub status_line_shown: bool,
    /// F-SDK-7500: the heartbeat count at the start and at the end of the run now or last (the elapsed time is counted in heartbeats, not read from a
    /// clock: the view has none), and whether that run ended by a Stop or a failure. To remove: these three fields and `status_line`.
    run_start: Option<u32>,
    run_end: Option<u32>,
    stopped: bool,
    /// KI-44902: the latest request's tools offered and token parts, as the core said them; the status line ends with them.
    budget: Option<RequestBudget>,
    /// F-SDK-8601: the last run ended with the core's "the core was restarted" sentence (see [`ChatView::resume`]).
    lost: bool,
    error: Option<String>,
    /// Lane M7: the last model failure as a sentence (shown as "error" in the Model chip and as its tooltip); `None` when the last try went through.
    model_error: Option<String>,
    /// Lane M7: the distinct model errors already raised as a toast (one toast per distinct error, not one per redraw).
    toasted: BTreeSet<String>,
    /// D-CHAT-PICK-1: the words of the model in use as last announced in a toast (`None`: not yet seen, so opening the chat says nothing).
    noted_model: Option<String>,
    /// Lane M7: the toasts this view raises (the SDK's own toast widget), drawn over its own pane.
    toasts: Toasts,
    /// Lane M7: the hover and keyboard-focus tooltip of the footer chips (the SDK's own tooltip widget).
    tip: Tooltip,
    /// Lane M7: where the Model chip was drawn last (its tooltip shows under it when it has the keyboard focus).
    chip_at: Option<(f32, f32)>,
    models: Vec<Choice>,
    roles: Vec<Choice>,
    model_at: Option<usize>,
    role_at: Option<usize>,
    /// Lane K2: the first-screen button was used and the app has not taken it yet; and the model the person had before a keyless pick whose consent card waits
    /// (put back when the card is denied). To remove: these two fields, `take_try_free`, the button in `draw` and the arms that read them.
    try_free: bool,
    /// F-NET-36: the number the person chose "Add to my list" for, until the app takes it (`take_phone_add`). To remove: this field, the method, the card buttons.
    phone_add: Option<String>,
    keyless_before: Option<(Option<usize>, Option<String>)>,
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
    /// KI-31001: the microphone icon in the message field (the app's own action; `None` where this window cannot dictate, then nothing is drawn) and whether it listens now.
    pub mic_action: Option<u32>,
    pub mic_on: bool,
    /// The host's check just before a message goes (F-SDK-311): `Err(sentence)` refuses it, the sentence is shown and the text stays in the field.
    before_send: Option<BeforeSend>,
    /// F-SDK-3505: the ready and after-send hooks (see [`ReadyHook`], [`AfterSend`]). To remove: these two fields, their setters and `submit`.
    ready_hook: Option<ReadyHook>,
    after_send: Option<AfterSend>,
    /// How many ticks pass between two reads of the port while an answer comes and while none does; the host may change them, a port may say its own.
    poll_busy: u32,
    poll_idle: u32,
    /// F-SDK-624a: the app puts what [`ChatView::take_copy`] gives in the person's copy slot (off: the Copy button of a code block says it cannot).
    pub copies_to_app: bool,
    link: Option<ChatLink>,
    rich: Vec<RichText>,
    copy_out: Option<String>,
    /// F-SDK-624a: how many of `rich` the last drawing used, and the menu a long press on a word of an answer opens (Copy, Select all).
    rich_used: usize,
    /// KI-31100: the last mouse presses counted for the rich answers (time, place, clicks in a row).
    rich_click: Option<(u64, f32, f32, u8)>,
    menu: ContextMenu,
    /// F-SDK-624d: the pictures of the answers by address.
    pics: Vec<(String, PicState)>,
    /// KI-8026: the calls of the finished tools whose whole result is shown (the rest draw as one short line); only the drawing changes, never `entries`.
    tool_open: BTreeSet<String>,
    /// KI-8026: the call behind each tap target of the last drawing (the action number is `TOOL_AT` plus the place in this list).
    tool_taps: Vec<String>,
    /// KI-24400: the selection of plain lines (the person's words, an answer without links, tool lines, errors), the number of entries it was made over (a shorter
    /// transcript clears it), KI-24401: the search bar, and whether the keys are the bar's (the field below has them otherwise).
    sel: SelectableText,
    sel_entries: usize,
    search: TextSearch,
    search_focus: bool,
}

/// F-SDK-624a: a link of an answer that the person pressed (the view opens nothing; the app decides).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLink {
    pub url: String,
    pub text: String,
    pub web: bool,
    pub deceptive: bool,
}

/// What an app hands the view to be asked before a message goes.
pub type BeforeSend = Box<dyn FnMut(&str) -> Result<(), String>>;

/// F-SDK-3505: asked before a message typed by the person goes; `Err` means it cannot go now (no model is answering, offline, nobody signed in) and the view keeps
/// the message as pending instead of showing a red line.
pub type ReadyHook = Box<dyn FnMut() -> Result<(), String>>;

/// F-SDK-3505: told once after each message typed by the person went (its files and the reading of an earlier answer are the app's to let go).
pub type AfterSend = Box<dyn FnMut()>;

/// F-SDK-7500: heartbeats in a second (the shell beats about ten times a second), for the elapsed time of the status line.
pub const TICKS_PER_SECOND: u32 = 10;
/// The ticks between two reads of the port while an answer is coming (about ten a second at the shell's heartbeat).
pub const POLL_BUSY: u32 = 3;
/// The ticks between two reads of the port while nothing is coming.
pub const POLL_IDLE: u32 = 30;

/// F-SDK-7501: what the card says about the time left before it times out into denied.
pub fn countdown_words(left_secs: u64) -> String {
    if left_secs == 0 {
        return "Timed out: it is denied.".into();
    }
    format!("Times out in {}:{:02}, then it is denied.", left_secs / 60, left_secs % 60)
}

impl ChatView {
    pub fn new(port: Box<dyn AssistantPort>, cfg: SessionConfig, action_base: u32) -> ChatView {
        ChatView { port, cfg, base: action_base, opened: false, entries: Vec::new(), partial: String::new(), busy: false, approval: None, question: None, approval_left: None, input: String::new(), pending: Vec::new(), status_line_shown: false, run_start: None, run_end: None, stopped: false, budget: None, lost: false, focused: false, error: None, model_error: None, toasted: BTreeSet::new(), noted_model: None, toasts: Toasts::new(action_base + A_TOASTS), tip: Tooltip::new(), chip_at: None, models: Vec::new(), roles: Vec::new(), model_at: None, role_at: None, try_free: false, phone_add: None, keyless_before: None, scroll_back: 0, drag: DragWheel::new(), ticks: 0, ready: Vec::new(), reserve_right: 0.0, page: false, footer_chips: Vec::new(), paste_action: None, mic_action: None, mic_on: false, before_send: None, ready_hook: None, after_send: None, poll_busy: POLL_BUSY, poll_idle: POLL_IDLE, copies_to_app: false, link: None, rich: (0..MAX_RICH as u32).map(|i| RichText::new(action_base + RICH_AT + i * richtext::ACTIONS)).collect(), copy_out: None, rich_used: 0, rich_click: None, menu: ContextMenu::new(action_base + RICH_AT + MAX_RICH as u32 * richtext::ACTIONS), pics: Vec::new(), tool_open: BTreeSet::new(), tool_taps: Vec::new(), sel: SelectableText::new(), sel_entries: 0, search: TextSearch::new(), search_focus: false }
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

    /// F-SDK-3505: ask `hook` before every message the person sends; while it says `Err` the message is kept as pending (see [`ChatView::hold`]) and sent with
    /// the group by [`ChatView::release_pending`]. The app's own sends (`send`, `release_pending`) are never held by it.
    pub fn set_ready_hook(&mut self, hook: ReadyHook) {
        self.ready_hook = Some(hook);
    }

    /// F-SDK-3505: call `hook` once after each message the person sent went (not after a hold, a refusal or the app's own `send`).
    pub fn set_after_send(&mut self, hook: AfterSend) {
        self.after_send = Some(hook);
    }

    /// The message of the person, from the Enter key or the Send button: held when the ready hook says no, else sent and the after-send hook told. Returns
    /// whether the line is to be emptied (it went or it was held); false puts the text back in the field.
    fn submit(&mut self, text: &str) -> bool {
        // F-ASK-1: words typed while a question waits are its answer when the question takes words (a text question, or an Other... row)
        if let Some(o) = self.question.as_ref().and_then(|q| q.text_answer(text)) {
            return self.answer_question(o).is_ok();
        }
        if !text.trim().is_empty() && !self.busy {
            if let Some(ready) = self.ready_hook.as_mut() {
                if ready().is_err() {
                    self.hold(text);
                    self.clear_error();
                    return true;
                }
            }
        }
        let went = self.send(text);
        if went {
            if let Some(after) = self.after_send.as_mut() {
                after();
            }
        }
        went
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

    /// F-SDK-624a: the link of an answer the person pressed since the last call.
    pub fn take_link(&mut self) -> Option<ChatLink> {
        self.link.take()
    }

    /// F-SDK-624a: the code the person asked to copy from an answer since the last call (only when [`ChatView::copies_to_app`]).
    pub fn take_copy(&mut self) -> Option<String> {
        self.copy_out.take()
    }

    /// Whether an action number belongs to this view.
    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action) || (self.base + A_SEARCH_BAR..self.base + A_SEARCH_BAR + textsearch::ACTIONS).contains(&action) || (self.base + RICH_AT..self.base + RICH_AT + MAX_RICH as u32 * richtext::ACTIONS).contains(&action) || (self.base + TOOL_AT..self.base + TOOL_AT + MAX_ENTRIES as u32).contains(&action) || (self.base + ASK_AT..self.base + ASK_AT + askcard::ACTIONS).contains(&action) || self.menu.owns(action)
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
        self.fail_as(e, false);
    }

    /// Lane M7: a failure that is about the model (the person chose one the core refuses): it is shown in the Model chip.
    fn fail_model(&mut self, e: AssistError) {
        self.fail_as(e, true);
    }

    fn fail_as(&mut self, e: AssistError, model: bool) {
        let s = e.sentence();
        self.set_error(s.clone(), model);
        self.busy = false;
        self.run_ended(true);
        self.entries.push(Entry::Error(s));
        self.trim();
    }

    /// Lane M7: forget the last failure (the refusal line and the model error).
    fn clear_error(&mut self) {
        self.error = None;
        self.model_error = None;
    }

    /// Lane M7: keep a failure. A model failure (`model`, or a sentence that names the model) is shown in the Model chip and raised once as a
    /// toast; any other one stays the refusal line.
    fn set_error(&mut self, s: String, model: bool) {
        self.error = Some(s.clone());
        // KI-26000: the word `model` as a whole word only; `Models` (a Settings page named in a consent refusal) is not a model failure
        let names_model = s.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("model"));
        if model || names_model {
            if self.toasted.insert(s.clone()) {
                self.toasts.push(&s, Kind::Error);
            }
            self.model_error = Some(s);
        } else {
            self.model_error = None;
        }
    }

    fn trim(&mut self) {
        if self.entries.len() > MAX_ENTRIES {
            let n = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..n);
        }
    }

    /// F-ASK-1: the session config as the port gets it: the app's own, plus the reserved item that says this view draws the assistant's typed questions.
    fn port_cfg(&self) -> SessionConfig {
        let mut cfg = self.cfg.clone();
        cfg.context.retain(|c| c.name != QUESTIONS_ITEM);
        cfg.context.push(ContextItem { kind: ContextKind::Other, name: QUESTIONS_ITEM.into(), text: "on".into() });
        cfg
    }

    /// Open the session once (the first tick, send or context change). A refusal is shown and tried again at the next message.
    fn ensure_open(&mut self) -> bool {
        if self.opened {
            return true;
        }
        let mut opened = self.port.open(&self.port_cfg());
        // a model or role the person chose earlier may be gone (a provider switched off): the session opens with the default instead of not at all
        if matches!(&opened, Err(AssistError::Refused(w)) if w.contains("not one of the choices")) && (self.cfg.model.is_some() || self.cfg.role.is_some()) {
            self.cfg.model = None;
            self.cfg.role = None;
            opened = self.port.open(&self.port_cfg());
        }
        match opened {
            Ok(resumed) => {
                self.opened = true;
                self.clear_error();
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
                // KI-9998: with no model set up at all the person is told that, in words, not the transport's sentence alone
                let models = self.port.models();
                let e = if models.first().is_some_and(|c| c.cost == COST_NO_MODEL) {
                    AssistError::Refused(format!("No model is set up yet, so the chat could not start. Open Settings to add one, or try a free one without a key. ({})", e.sentence()))
                } else {
                    e
                };
                self.fail(e);
                false
            }
        }
    }

    /// F-SDK-8601: the run ended because the core restarted in place and the Resume button is offered.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// F-SDK-8601: the Resume button. Opens the conversation again by the same name; when the core kept its history it comes back into the transcript
    /// (replacing what is on screen, so nothing shows twice), and when the core kept none what the person saw stays and the sentence says so. A refusal is
    /// shown like any other and the button stays. To remove: this method, `lost` and the button in `draw`.
    pub fn resume(&mut self) {
        if !self.lost {
            return;
        }
        let seen = std::mem::take(&mut self.entries);
        self.opened = false;
        self.busy = false;
        self.approval = None;
        self.question = None;
        if !self.ensure_open() {
            // refused: put back what was on screen under the refusal, which `fail` pushed
            let refusal = std::mem::take(&mut self.entries);
            self.entries = seen;
            self.entries.extend(refusal);
            return;
        }
        if self.entries.is_empty() {
            self.entries = seen;
            self.entries.push(Entry::Note("The conversation is open again; the core did not keep its earlier lines, the ones above are what this screen still had.".into()));
        }
        self.lost = false;
        self.stopped = false;
        self.clear_error();
        self.trim();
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
            if let Err(e) = self.port.set_context(&self.port_cfg().context) {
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
                self.run_began();
                self.clear_error();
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

    /// F-SDK-7500: one line that always says what the assistant is doing: `Idle`, `Thinking, 12 s`, `Waiting for you: tool, 12 s` (a card is open) or
    /// `Stopped, 12 s` (the person pressed Stop, or the run failed). The time stops when the run ends. Heartbeats come about ten a second ([`TICKS_PER_SECOND`]).
    pub fn status_line(&self) -> String {
        let state = self.state_line();
        match self.budget.as_ref() {
            Some(b) => format!("{state} \u{b7} {}", b.words()),
            None => state,
        }
    }

    /// The core said what the latest request offered and cost (KI-44902).
    pub(crate) fn budget_event(&mut self, offered: u32, total: u32, system: u64, tools: u64, history: u64, outputs: u64) {
        self.budget = Some(RequestBudget { offered, total, system, tools, history, outputs });
    }

    fn state_line(&self) -> String {
        let secs = || {
            let start = self.run_start.unwrap_or(self.ticks);
            self.run_end.unwrap_or(self.ticks).wrapping_sub(start) / TICKS_PER_SECOND
        };
        if self.busy {
            match &self.approval {
                Some(a) => format!("Waiting for you: {}, {} s", a.tool, secs()),
                None if self.question.is_some() => format!("Waiting for your answer, {} s", secs()),
                None => format!("Thinking, {} s", secs()),
            }
        } else if self.stopped && self.run_start.is_some() {
            format!("Stopped, {} s", secs())
        } else {
            "Idle".into()
        }
    }

    /// F-SDK-7500: a run started now.
    fn run_began(&mut self) {
        self.run_start = Some(self.ticks);
        self.run_end = None;
        self.stopped = false;
    }

    /// F-SDK-7500: the run is over (the clock stops); `stopped` says it ended by Stop or a failure.
    fn run_ended(&mut self, stopped: bool) {
        if self.run_start.is_some() && self.run_end.is_none() {
            self.run_end = Some(self.ticks);
            self.stopped = stopped;
        }
    }

    /// F-SDK-7496: keep a message that cannot go now as pending (not lost, no red line). Empty text is ignored.
    pub fn hold(&mut self, text: &str) {
        let t = text.trim();
        if !t.is_empty() {
            self.pending.push(t.to_string());
        }
    }

    /// F-SDK-7496: send the whole pending group as ONE turn (the messages in order, a blank line between). True when it went; on a refusal the group is
    /// kept as it was (the refusal is shown as `send` shows it).
    pub fn release_pending(&mut self) -> bool {
        if self.pending.is_empty() || self.busy {
            return false;
        }
        let joined = self.pending.join("\n\n");
        if self.send(&joined) {
            self.pending.clear();
            true
        } else {
            false
        }
    }

    pub fn cancel(&mut self) {
        if self.busy {
            if let Err(e) = self.port.cancel() {
                self.fail(e);
            }
            self.approval = None;
            self.question = None;
            self.read_events();
            self.run_ended(true);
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
        self.toasts.tick();
        self.tip.tick();
        self.note_model_change();
        let (busy, idle) = self.refresh();
        let every = if self.busy { busy } else { idle };
        if self.opened && self.ticks.is_multiple_of(every) {
            self.read_events();
        }
        self.refresh_clock();
        // KI-24400: a drag held at the top or the bottom edge of the transcript scrolls it and the selection follows
        let edge = self.sel.edge();
        if edge != 0 {
            self.scroll_back = if edge < 0 { self.scroll_back.saturating_add(1) } else { self.scroll_back.saturating_sub(1) };
            self.sel.follow_edge();
        }
        std::mem::take(&mut self.ready)
    }

    /// Ask the port how long the waiting card has left (every tick: the line counts down by the second).
    fn refresh_clock(&mut self) {
        self.approval_left = match &self.approval {
            Some(a) => {
                let call = a.call.clone();
                self.port.approval_left(&call)
            }
            None => None,
        };
    }

    /// The sentence under the waiting card: when it times out into denied. `None`: no card, or the port does not say.
    pub fn approval_countdown(&self) -> Option<String> {
        self.approval.as_ref().and_then(|_| self.approval_left).map(countdown_words)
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
                // the tool line of ask_user is not shown: the question and the person's answer are the transcript
                ChatEvent::ToolRequest { tool, .. } if tool == "ask_user" => {}
                ChatEvent::ToolRequest { call, tool, args } => self.entries.push(Entry::Tool { call, tool, state: ToolState::Asked, text: args }),
                ChatEvent::Question { call, question } => {
                    // the question is the assistant's line; the card under it takes the keys (a text question gives them to the field)
                    self.entries.push(Entry::Assistant(question.question.clone()));
                    self.focused = question.kind == askcard::AskKind::Text;
                    // the turn goes on while the question waits (a window that came back to a running conversation shows it as running)
                    self.busy = true;
                    self.question = Some(AskCard::new(self.base + ASK_AT, &call, question));
                }
                ChatEvent::Approval { call, tool, summary, detail } => {
                    // the field gives up the focus, so `y` and `n` answer the card at once (tap the field to type again)
                    self.focused = false;
                    self.approval = Some(Approval { call, tool, summary, detail });
                }
                ChatEvent::Decision { call, tool, approved, by } => {
                    // the core ended a question nobody answered (a time-out): the card goes and the transcript says so
                    if self.question.as_ref().is_some_and(|q| q.call == call) {
                        self.question = None;
                        if by == "system" {
                            self.entries.push(Entry::Note("The question timed out.".into()));
                        }
                    }
                    if self.approval.as_ref().is_some_and(|a| a.call == call) {
                        self.approval = None;
                    }
                    if tool == KEYLESS_ENABLE_TOOL {
                        // lane K2: the consent card was answered. A no puts back the model the person had; a yes keeps the pick and the list is read again
                        // (the rows now say they are on and the service's models are listed)
                        let before = self.keyless_before.take();
                        if !approved {
                            if let Some((at, model)) = before {
                                self.model_at = at;
                                self.cfg.model = model;
                            }
                        } else {
                            self.models = self.port.models();
                            self.model_at = self.cfg.model.as_ref().and_then(|m| self.models.iter().position(|c| &c.id == m)).or(self.model_at);
                        }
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
                    self.lost = e.starts_with(LOST_SESSION_PREFIX);
                    self.stopped = true;
                    self.partial.clear();
                    self.set_error(e.clone(), false);
                    self.entries.push(Entry::Error(e));
                }
                ChatEvent::Stopped(r) => {
                    self.stopped = true;
                    self.partial.clear();
                    self.entries.push(Entry::Note(r));
                }
                ChatEvent::Budget { offered, total, system, tools, history, outputs } => self.budget_event(offered, total, system, tools, history, outputs),
            }
            if ends {
                self.busy = false;
                self.approval = None;
                self.question = None;
                let was_stopped = self.stopped;
                self.run_ended(was_stopped);
            }
        }
        self.trim();
        self.refresh_clock();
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

    /// F-ASK-1: the typed question that waits for the person, if any.
    pub fn pending_question(&self) -> Option<&AskQuestion> {
        self.question.as_ref().map(|c| &c.q)
    }

    /// F-ASK-1: answer the waiting question (a press, a key, the typed words, or the chat tool of a dev client). The answer is shown as the person's reply and sent to
    /// the core; `Err` is the sentence why it was not an answer to this question (nothing is sent then).
    pub fn answer_question(&mut self, o: Outcome) -> Result<String, String> {
        let Some(card) = self.question.as_ref() else { return Err("no question is waiting".into()) };
        if let Some(why) = card.q.refuse(&o) {
            return Err(why);
        }
        let (call, shown) = (card.call.clone(), card.q.shown(&o));
        self.question = None;
        self.entries.push(Entry::User(shown.clone()));
        if let Err(e) = self.port.answer(&call, !matches!(o, Outcome::Skip), &askcard::wire(&o)) {
            self.fail(e);
        }
        self.read_events();
        Ok(shown)
    }

    /// F-ASK-1: [`ChatView::answer_question`] from the words of a tool call: option ids, typed words, or a skip.
    pub fn answer_question_with(&mut self, ids: &[String], text: &str, skip: bool) -> Result<String, String> {
        let o = if skip { Outcome::Skip } else if !text.trim().is_empty() { Outcome::Text(text.trim().to_string()) } else { Outcome::Ids(ids.to_vec()) };
        self.answer_question(o)
    }

    /// F-NET-36: "Add to my list" on the card of an unlisted number: nothing is sent (the call is denied), the transcript says where to add the number,
    /// and the number is handed to the app ([`ChatView::take_phone_add`]), which may open its phone screen on it. The add itself is the person's own card there.
    fn add_to_list(&mut self) {
        let Some(a) = self.approval.clone() else { return };
        let Some((_, number)) = phone_unlisted(&a) else { return };
        self.decide(false);
        let n = if number.is_empty() { "the number".to_string() } else { number.clone() };
        self.entries.push(Entry::Note(format!("Not sent. To add {n} to your list: Settings, Bluetooth, Phone, Allowed numbers.")));
        self.phone_add = Some(number);
    }

    /// F-NET-36: the number of the card the person answered "Add to my list" to, once (the app opens its phone screen on it).
    pub fn take_phone_add(&mut self) -> Option<String> {
        self.phone_add.take()
    }

    /// Lane K2: no model is set up on this computer at all and none is chosen: the first screen offers a free one.
    fn no_model_set_up(&self) -> bool {
        self.opened && self.model_at.unwrap_or(0) == 0 && self.models.first().is_some_and(|c| c.cost == COST_NO_MODEL) && self.models.iter().any(|c| c.provider == KEYLESS_GROUP)
    }

    /// Lane K2: did the person use the first screen's "Try a free model" button since the last call? The app then opens its chooser at the group
    /// (`ModelPicker::open_at_group`). True once per use. The button sends nothing and stores nothing.
    pub fn take_try_free(&mut self) -> bool {
        std::mem::take(&mut self.try_free)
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

    /// F-SDK-7490o: ask the core for its models again (something was set up in the Manage models dialog); the model in use keeps its place when it is still listed.
    pub fn reload_models(&mut self) {
        if self.opened {
            self.models = self.port.models();
            self.model_at = self.cfg.model.as_ref().and_then(|m| self.models.iter().position(|c| &c.id == m)).or(self.model_at.filter(|i| *i < self.models.len()));
        }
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
            if models {
                self.fail_model(AssistError::Refused("that is not one of the choices".into()));
            } else {
                self.fail(AssistError::Refused("that is not one of the choices".into()));
            }
            return;
        };
        let r = if models { self.port.choose(Some(id), None) } else { self.port.choose(None, Some(id)) };
        match r {
            Ok(()) => {
                if models {
                    // lane K2: a keyless pick may open the consent card; what was in use is put back if the person says no
                    if id.starts_with(KEYLESS_PREFIX) {
                        self.keyless_before = Some((self.model_at, self.cfg.model.clone()));
                    }
                    self.model_at = Some(at);
                    self.cfg.model = Some(id.to_string());
                    if id.starts_with(KEYLESS_PREFIX) {
                        self.read_events();
                    }
                } else {
                    self.role_at = Some(at);
                    self.cfg.role = Some(id.to_string());
                }
            }
            Err(e) => self.fail_model(e),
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
        if self.menu.owns(a) {
            let ev = self.menu.action(a);
            self.menu_event(ev);
            return true;
        }
        if self.question.as_ref().is_some_and(|q| q.owns(a)) {
            let o = self.question.as_mut().and_then(|q| q.action(a));
            if let Some(o) = o {
                let _ = self.answer_question(o);
            } else if self.question.as_mut().is_some_and(|q| q.take_wants_text()) {
                self.focused = true;
            }
            return true;
        }
        if (self.base + TOOL_AT..self.base + TOOL_AT + MAX_ENTRIES as u32).contains(&a) {
            if let Some(call) = self.tool_taps.get((a - self.base - TOOL_AT) as usize).cloned() {
                if !self.tool_open.remove(&call) {
                    self.tool_open.insert(call);
                }
                // the lines move: a selection of lines by number would point at others
                self.sel.clear();
            }
            return true;
        }
        if a >= self.base + RICH_AT {
            let slot = ((a - self.base - RICH_AT) / richtext::ACTIONS) as usize;
            let ev = self.rich.get_mut(slot).map_or(RichEvent::None, |r| r.action(a));
            match ev {
                RichEvent::Link { url, text, web, deceptive } => {
                    self.toasts.push(&format!("The link goes to {url}. This window does not open addresses."), Kind::Info);
                    self.link = Some(ChatLink { url, text, web, deceptive });
                }
                RichEvent::CopyCode(t) | RichEvent::Copy(t) => self.deliver_copy(t),
                _ => {}
            }
            return true;
        }
        match a - self.base {
            A_FIELD => {
                self.focused = true;
                self.search_focus = false;
            }
            A_SEARCH => self.open_search(),
            n if (A_SEARCH_BAR..A_SEARCH_BAR + textsearch::ACTIONS).contains(&n) => match n - A_SEARCH_BAR {
                0 => {
                    self.search_focus = true;
                    self.focused = false;
                }
                1 => self.search.prev(),
                2 => self.search.next(),
                _ => {
                    self.search.close();
                    self.search_focus = false;
                }
            },
            A_SEND => {
                let t = std::mem::take(&mut self.input);
                if !self.submit(&t) {
                    self.input = t;
                }
            }
            A_STOP => self.cancel(),
            A_ALLOW => self.decide(true),
            A_DENY => self.decide(false),
            A_ADD_LIST => self.add_to_list(),
            A_MODEL => self.cycle(true),
            A_ROLE => self.cycle(false),
            A_NEWEST => self.scroll_back = 0,
            A_RESUME => self.resume(),
            A_TRY_FREE => self.try_free = true,
            _ => {}
        }
        true
    }

    /// A key. Returns whether the view used it (the app then does not). With the field focused every key is the field's; without it only
    /// `y` and `n` while an approval card is showing.
    pub fn key(&mut self, k: UiKey) -> bool {
        if self.menu.is_open() {
            let ev = self.menu.key(k);
            self.menu_event(ev);
            return true;
        }
        if self.search.is_open() && self.search_focus && self.search.key(k, false) {
            return true;
        }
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
                    if !self.submit(&t) {
                        self.input = t;
                    }
                }
                // F-SDK-7495: Tab is not the field's (the app has it); the field keeps the keyboard, as its tests say (TAB-BEHAVIOUR-2026-12-03.md)
                UiKey::Tab => return false,
                UiKey::Esc => self.focused = false,
                UiKey::Up => self.scroll_back = self.scroll_back.saturating_add(1),
                UiKey::Down => self.scroll_back = self.scroll_back.saturating_sub(1),
                UiKey::PageUp => self.scroll_page(true),
                UiKey::PageDown => self.scroll_page(false),
                UiKey::End => self.scroll_back = 0,
                _ => {}
            }
            return true;
        }
        // F-ASK-1: the keys of the assistant's question (arrows, Space, Enter, y and n, Esc skips, letters search a long list)
        if let Some(card) = self.question.as_mut() {
            let (used, o) = card.key(k);
            let wants = card.take_wants_text();
            if wants {
                self.focused = true;
            }
            if let Some(o) = o {
                let _ = self.answer_question(o);
                return true;
            }
            if used || wants {
                return true;
            }
        }
        if self.approval.is_some() {
            match k {
                // the card of a number that is not in the list asks for the button "Send once": a key is not that answer
                UiKey::Char('y') | UiKey::Char('Y') if self.approval.as_ref().is_some_and(|a| phone_unlisted(a).is_some()) => return false,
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

    /// A key with a modifier (F-SDK-624a: Ctrl+C copies the words selected in an answer). Returns whether the view used it.
    pub fn key_mod(&mut self, k: UiKey, m: Mods) -> bool {
        // KI-24401: Ctrl+F opens the search; Shift+Enter is Previous while it is open
        if m.ctrl && !m.alt && matches!(k, UiKey::Char(c) if c.eq_ignore_ascii_case(&'f')) {
            self.open_search();
            return true;
        }
        if self.search.is_open() && self.search_focus && k == UiKey::Enter && m.shift && !m.ctrl && !m.alt {
            self.search.prev();
            return true;
        }
        if m.ctrl && !m.alt && matches!(k, UiKey::Char(c) if c.eq_ignore_ascii_case(&'c')) {
            if let Some(t) = self.selected_in_answer() {
                self.deliver_copy(t);
                return true;
            }
        }
        false
    }

    /// KI-31101: whether any words of the conversation are selected (the right-click menu offers Copy then).
    pub fn has_selection(&self) -> bool {
        self.selected_in_answer().is_some()
    }

    /// The words selected in an answer drawn by the rich text (the one answer that holds a selection).
    fn selected_in_answer(&self) -> Option<String> {
        self.rich.iter().take(self.rich_used).find_map(|r| r.selected_text().filter(|t| !t.is_empty())).or_else(|| self.sel.selected_text().filter(|t| !t.is_empty()))
    }

    /// KI-24400: the raw pointer of the mouse (the app forwards it): counts the clicks of a double or triple click and tells which button is held. True when the
    /// press selected something.
    pub fn pointer(&mut self, p: &Pointer) -> bool {
        // KI-31000: a right click over the conversation opens the menu (Copy where something is selected, and Select all) where the pointer is
        if p.id == crate::event::SECONDARY {
            if p.phase == Phase::Up && !self.menu.is_open() {
                let mut items = Vec::new();
                if self.selected_in_answer().is_some() {
                    items.push(MenuItem::new("copy", "Copy"));
                }
                items.push(MenuItem::new("all", "Select all"));
                self.menu.open_at(p.x, p.y, items);
            }
            return false;
        }
        // KI-31100: the clicks of the mouse are counted here for the answers drawn by the rich text too (the plain lines count their own)
        let rich_n = if p.id == 0 && p.phase == Phase::Down {
            let n = match self.rich_click {
                Some((t, lx, ly, n)) if p.t_ms.saturating_sub(t) <= CLICK_MS && (p.x - lx).abs() <= CLICK_PX && (p.y - ly).abs() <= CLICK_PX => (n + 1).min(3),
                _ => 1,
            };
            self.rich_click = Some((p.t_ms, p.x, p.y, n));
            n
        } else {
            1
        };
        if rich_n >= 2 {
            for k in 0..self.rich_used.min(self.rich.len()) {
                if self.rich[k].select_click(p.x, p.y, rich_n) {
                    self.sel.clear();
                    for (j, r) in self.rich.iter_mut().enumerate() {
                        if j != k {
                            r.clear_selection();
                        }
                    }
                    return true;
                }
            }
        }
        if self.sel.event(&UiEvent::Pointer(*p)) == SelEvent::Changed {
            self.clear_rich_selections();
            return true;
        }
        false
    }

    /// A press of the primary mouse button at a place at a time (for a test or an app that holds no `Pointer`).
    pub fn pointer_down(&mut self, x: f32, y: f32, t_ms: u64) -> bool {
        self.pointer(&Pointer { id: 0, x, y, phase: Phase::Down, t_ms })
    }

    fn clear_rich_selections(&mut self) {
        for r in self.rich.iter_mut() {
            r.clear_selection();
        }
    }

    /// KI-40301: close the search bar when it is open (the app's Esc closes it before it leaves the chat). Returns whether there was a bar to close.
    pub fn close_search(&mut self) -> bool {
        if !self.search.is_open() {
            return false;
        }
        self.search.close();
        self.search_focus = false;
        true
    }

    /// KI-24401: open the search bar (Ctrl+F, the Search button, the chat tool); the keys are its until the field below is pressed.
    pub fn open_search(&mut self) {
        self.search.open();
        self.search_focus = true;
        self.focused = false;
    }

    pub fn search_open(&self) -> bool {
        self.search.is_open()
    }

    /// "2 of 5", "No matches" or "" (a closed bar, an empty query).
    pub fn search_label(&self) -> String {
        self.search.label()
    }

    /// Open the search with these words (the chat tool `chat_search`).
    pub fn search_for(&mut self, q: &str) {
        self.open_search();
        self.search.set_query(q);
    }

    /// The entries of the transcript that hold `q` (case ignored), each as its words cut to one short line (at most twenty). Needs no screen.
    pub fn search_entries(&self, q: &str) -> Vec<String> {
        let q = q.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.entries
            .iter()
            .map(entry_text)
            .filter(|t| t.to_lowercase().contains(&q))
            .take(20)
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect())
            .collect()
    }

    /// Put words in the app's copy slot, or say that this window cannot (never a dead key).
    fn deliver_copy(&mut self, t: String) {
        if self.copies_to_app {
            self.copy_out = Some(t);
        } else {
            self.toasts.push("This window cannot copy text to your copy slot.", Kind::Error);
        }
    }

    fn menu_event(&mut self, ev: MenuEvent) {
        if let MenuEvent::Picked(id) = ev {
            match id.as_str() {
                "copy" => {
                    if let Some(t) = self.selected_in_answer() {
                        self.deliver_copy(t);
                    }
                }
                "all" => {
                    if let Some(r) = self.rich.iter_mut().take(self.rich_used).find(|r| r.selection_words().is_some()) {
                        r.select_all();
                    } else {
                        self.sel.select_all();
                    }
                }
                _ => {}
            }
        }
    }

    /// Typed, pasted or composed text for the focused field.
    pub fn text(&mut self, t: &str) -> bool {
        if self.search.is_open() && self.search_focus {
            self.search.push_str(t);
            return true;
        }
        if !self.focused {
            return self.question.as_mut().is_some_and(|q| q.text(t));
        }
        // KI-32002: a pasted text keeps its line breaks (a copied list pasted back was "1. Apple2. Banana"): carriage returns become line breaks, none starts the message, and the
        // ones at the end are dropped (a text that comes as a lone Enter is not a line break of the message)
        let t = t.replace("\r\n", "\n").replace('\r', "\n");
        for c in t.chars().filter(|c| !c.is_control() || *c == '\n') {
            if c == '\n' && self.input.is_empty() {
                continue;
            }
            if self.input.chars().count() < MAX_INPUT {
                self.input.push(c);
            }
        }
        while self.input.ends_with('\n') {
            self.input.pop();
        }
        true
    }

    /// A page up (towards older lines) or down: ten lines.
    pub fn scroll_page(&mut self, up: bool) {
        self.scroll_back = if up { self.scroll_back.saturating_add(PAGE_LINES) } else { self.scroll_back.saturating_sub(PAGE_LINES) };
    }

    /// The wheel over the transcript (positive: towards older lines).
    pub fn wheel(&mut self, d: i32) {
        // a long list of a waiting question takes the wheel; every other question leaves it to the transcript
        if self.question.as_ref().is_some_and(|q| q.q.kind == askcard::AskKind::List) && self.question.as_mut().is_some_and(|q| q.wheel(d)) {
            return;
        }
        self.scroll_back = (self.scroll_back as i64 + WHEEL_LINES * steps(d)).max(0) as usize;
    }

    /// A finger's drag over the view scrolls it like the wheel (the content follows the finger). True when the gesture was the view's.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        if self.menu.is_open() && self.menu.gesture(g) {
            return true;
        }
        // F-SDK-624a: a mouse drag selects words of an answer drawn by the rich text, a long press selects one and opens the menu
        for k in 0..self.rich_used.min(self.rich.len()) {
            match self.rich[k].gesture(g) {
                RichEvent::Selected { x, y } => {
                    self.sel.clear();
                    for (j, r) in self.rich.iter_mut().enumerate() {
                        if j != k {
                            r.clear_selection();
                        }
                    }
                    self.menu.open_at(x, y, vec![MenuItem::new("copy", "Copy"), MenuItem::new("all", "Select all")]);
                    return true;
                }
                RichEvent::Changed => {
                    self.sel.clear();
                    for (j, r) in self.rich.iter_mut().enumerate() {
                        if j != k {
                            r.clear_selection();
                        }
                    }
                    return true;
                }
                _ => {}
            }
        }
        // KI-24400: the same for the plain lines (a mouse drag selects, a long press selects a word and opens the menu, a held finger grows it)
        match self.sel.event(&UiEvent::Gesture(*g)) {
            SelEvent::Selected { x, y } => {
                self.clear_rich_selections();
                self.menu.open_at(x, y, vec![MenuItem::new("copy", "Copy"), MenuItem::new("all", "Select all")]);
                return true;
            }
            SelEvent::Changed => {
                self.clear_rich_selections();
                return true;
            }
            _ => {}
        }
        if self.question.as_mut().is_some_and(|q| q.gesture(g)) {
            return true;
        }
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
        v.extend(self.pending.iter().map(|p| format!("Not sent yet: {p}")));
        v
    }

    /// The model the next message goes to, as the footer line says it (`default` until the person chooses one).
    pub fn model_word(&self) -> String {
        // Lane M7: a model failure is shown in the placeholder (its sentence is the tooltip and was raised as a toast)
        if self.model_error.is_some() {
            return MODEL_ERROR_WORD.to_string();
        }
        // Lane CT1: with no model set up the words say so ("none"), the chip still opens the chooser
        if self.models.is_empty() {
            return "none".to_string();
        }
        self.model_at.and_then(|i| self.models.get(i)).map_or("default".to_string(), ChatView::short_model)
    }

    /// D-CHAT-PICK-1: the full words of the model in use (provider, name, limits), the text of the one-time toast; `None` while no model is set up.
    pub fn model_full(&self) -> Option<String> {
        self.model_at.and_then(|i| self.models.get(i)).map(|c| c.label.clone())
    }

    /// D-CHAT-PICK-1: the short words of a model for the Model chip: `provider · name` when the choice says both, else the first two parts of its label
    /// (never the limits and prices, which are said once in a toast). To remove: return `c.label.clone()`.
    pub fn short_model(c: &Choice) -> String {
        if c.provider == KEYLESS_GROUP && !c.name.is_empty() {
            return c.name.clone();
        }
        if !c.provider.is_empty() && !c.name.is_empty() {
            return format!("{} \u{b7} {}", c.provider, c.name);
        }
        c.label.split(" \u{b7} ").take(2).collect::<Vec<_>>().join(" \u{b7} ")
    }

    /// D-CHAT-PICK-1: raise a toast for the model in use, once per change (a pick, or the core moving to another model by itself, such as when a
    /// limit is reached). The first sight of a model after the chat opened says nothing. Never called per frame: it compares with the last words said.
    fn note_model_change(&mut self) {
        if !self.opened {
            return;
        }
        let now = self.model_full();
        match (&self.noted_model, &now) {
            (None, _) => self.noted_model = Some(now.unwrap_or_default()),
            (Some(before), Some(n)) if before != n => {
                let words = format!("Model: {n}");
                self.toasts.push(&words, Kind::Info);
                self.noted_model = Some(n.clone());
            }
            _ => {}
        }
    }

    /// D-CHAT-PICK-1: a toast from the app that holds this view (a state sentence that is said once instead of staying on the screen).
    pub fn toast(&mut self, text: &str, kind: Kind) {
        self.toasts.push(text, kind);
    }

    /// The role the next message goes with, as the Role chip says it.
    pub fn role_word(&self) -> String {
        self.role_at.and_then(|i| self.roles.get(i)).map_or("default".to_string(), |c| c.label.clone())
    }

    /// Lane M7: the pointer is over the control with this action (`None`: over nothing) at `at`. Its tooltip shows after a short rest.
    pub fn hover(&mut self, over: Option<u32>, at: Option<(f32, f32)>) {
        self.tip.update(over, at);
    }

    /// KI-37600: the words of a tooltip for a control the app draws itself (`action` is the app's own number; empty words take the tip away). The pointer
    /// is told through [`ChatView::hover`], and the bubble is drawn with the view.
    pub fn set_tip(&mut self, action: u32, text: &str) {
        self.tip.tip(action, text);
    }

    /// Lane M7: the keyboard focus is on the control with this action (`None`: on nothing). The Model chip's tooltip shows under the chip.
    pub fn focus_tip(&mut self, action: Option<u32>) {
        let at = if action == Some(self.base + A_MODEL) { self.chip_at } else { None };
        self.tip.focus(action, at);
    }

    /// Lane M7: the words of the tooltip that shows now (the whole text, even when the drawn tooltip is cut to a few lines).
    pub fn tip_shown(&self) -> Option<String> {
        self.tip.shown().map(|(t, _)| t.to_string())
    }

    /// Lane M7: the toasts this view has raised and not yet put away, as their words.
    pub fn toasts(&self) -> Vec<String> {
        self.toasts.texts()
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
        let mut top = inner.y;
        // KI-24400: the plain lines drawn this frame are registered again below
        self.sel.begin_window((0.0, 0.0), m, 0, area);
        if self.entries.len() < self.sel_entries {
            self.sel.clear();
        }
        self.sel_entries = self.entries.len();
        // KI-24401: the search bar takes the first row
        let bar_at = self.search.is_open().then(|| Rect::new(inner.x, top, inner.w, t));
        if bar_at.is_some() {
            top += t + xs;
        }

        // ---- the input row at the bottom: the field (with the paste icon in it) and Send or Stop; Send goes under the field when the field would
        // be left too narrow. The host may keep a corner of the pane for a button of its own (the on-screen keyboard's): nothing of the row goes
        // under it.
        let (btn_label, btn_action) = if self.busy { ("Stop", self.base + A_STOP) } else { ("Send", self.base + A_SEND) };
        // F-SDK-7500: Send and Stop share one width (the wider of the two words), so the button and the field never move when the assistant starts or ends
        // lane chaticons: the button wears its line icon (send, stop) before its word; Send goes under the field (as before) when the field would lose room
        // for its hint and the paste icon in it
        let icon_of = |l: &'static str| ButtonSpec { icon: crate::chaticons::icon_for(l), ..ButtonSpec::new(l, 0, false) };
        let (send_spec, stop_spec) = (icon_of("Send"), icon_of("Stop"));
        let row_w = (inner.w - self.reserve_right.clamp(0.0, inner.w * 0.4)).max(0.0);
        let send_w = widgets::spec_width(c, m, &send_spec).max(widgets::spec_width(c, m, &stop_spec)).min(inner.w);
        let hint_w = c.measure(m.size(TypeRole::Body), "Ask the assistant", TextStyle::Regular) + 2.0 * md + t;
        let stacked = row_w - send_w - sm < m.em(FIELD_MIN_EM).max(hint_w);
        let face = ButtonSpec { icon: crate::chaticons::icon_for(btn_label), ..ButtonSpec::new(btn_label, btn_action, !self.busy) };
        let field_h = if self.page { 2.0 * t } else { t };
        // KI-32002: the field is one line: the line breaks of a pasted text show as a pilcrow (the text itself keeps them)
        let shown = self.input.replace('\n', " \u{b6} ");
        let input_row = if stacked {
            let by = (inner.bottom() - t).max(top);
            let fy = (by - field_h - sm).max(top);
            let fr = Rect::new(inner.x, fy, inner.w, field_h);
            widgets::field(c, th, m, fr, "Ask the assistant", &shown, self.focused, self.base + A_FIELD);
            self.paste_icon(c, th, m, fr);
            self.mic_icon(c, th, m, fr);
            widgets::button_with(c, th, m, Rect::new(inner.x, by, send_w.min(row_w), t), &face);
            Rect::new(inner.x, fy, inner.w, by + t - fy)
        } else {
            let input_row = Rect::new(inner.x, (inner.bottom() - field_h).max(top), inner.w, field_h);
            let field_w = (row_w - send_w - sm).max(0.0);
            let fr = Rect::new(input_row.x, input_row.y, field_w, field_h);
            widgets::field(c, th, m, fr, "Ask the assistant", &shown, self.focused, self.base + A_FIELD);
            self.paste_icon(c, th, m, fr);
            self.mic_icon(c, th, m, fr);
            let b = Rect::new(input_row.x + field_w + sm, input_row.bottom() - t, send_w.min((row_w - field_w - sm).max(0.0)), t);
            widgets::button_with(c, th, m, b, &face);
            input_row
        };
        let mut bottom = input_row.y - xs;

        // ---- the footer: the model in words and the choosers at the left, the app's chips at the right. Beside each other when they fit; when they
        // do not the chips wrap onto more rows (the words give way first), so no chooser or chip ever leaves the pane.
        let chip_cap = (inner.w * CHIP_MAX_FRAC).max(m.em(CHIP_ROOM_EM)).min(inner.w);
        let status = String::new();
        // D-CHAT-PICK-1: no second "model: X" line beside the chip (the chip says it); the full words are a toast and the chip's tooltip
        let mut left: Vec<ButtonSpec> = Vec::new();
        let (model_label, role_label) = (format!("Model: {}", self.model_word()), format!("Role: {}", self.role_word()));
        // Lane CT1: the Model chip is always there (the owner, on a Lenovo with no model set up: no chip at all was the bug); with no model it says "none"
        left.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), icon: crate::chaticons::icon_for("Model"), ..ButtonSpec::new(&model_label, self.base + A_MODEL, false) });
        if !self.roles.is_empty() {
            left.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), icon: crate::chaticons::icon_for("Role"), ..ButtonSpec::new(&role_label, self.base + A_ROLE, false) });
        }
        if self.lost {
            left.insert(0, ButtonSpec { variant: Some(ButtonVariant::Filled), icon: crate::chaticons::icon_for("Resume"), ..ButtonSpec::new("Resume", self.base + A_RESUME, false) });
        }
        let right: Vec<ButtonSpec> = self.footer_chips.iter().map(|k| ButtonSpec { variant: Some(if k.on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec { icon: crate::chaticons::icon_for(&k.label), ..ButtonSpec::new(&k.label, k.action, k.on) } }).collect();
        // Lane M7: the choosers take at most half the row; a longer name or error is cut inside the chip, never pushes the others out
        // lane chaticons: a chip wears its icon only where its words still fit whole beside it (an icon never costs a word its end)
        let mut left = left;
        let mut right = right;
        for (b, cap) in left.iter_mut().map(|b| (b, chip_cap)).chain(right.iter_mut().map(|b| (b, inner.w))) {
            if b.icon.is_some() && widgets::spec_width(c, m, b) > cap && widgets::button_width(c, m, b.label) <= cap {
                b.icon = None;
            }
        }
        let lw: Vec<f32> = left.iter().map(|b| widgets::spec_width(c, m, b).min(chip_cap)).collect();
        let rw: Vec<f32> = right.iter().map(|b| widgets::spec_width(c, m, b).min(inner.w)).collect();
        let status_w = 0.0;
        let chips_w = |ws: &[f32]| ws.iter().sum::<f32>() + xs * ws.len().saturating_sub(1) as f32;
        let show_status = false;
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
                let r = Rect::new(x, y, lw[*i], t);
                if left[*i].action == self.base + A_MODEL {
                    self.chip_at = Some((r.x, r.bottom()));
                }
                widgets::button_with(c, th, m, r, &left[*i]);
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

        // Lane M7: the Model chip's tooltip is its full words, or the full sentence of a model error
        let tip_words = match &self.model_error {
            Some(e) => e.clone(),
            None => self.model_full().map_or_else(|| model_label.clone(), |f| format!("Model: {f}")),
        };
        self.tip.tip(self.base + A_MODEL, &tip_words);

        // F-SDK-7500: the status line, one quiet line above the footer; skipped when the pane is too low for it (the transcript has first claim)
        if self.status_line_shown {
            let cap = m.size(TypeRole::Caption);
            let lead = m.leading(cap);
            if bottom - lead > top + t {
                let ink = if self.busy && self.approval.is_some() { th.amber } else { th.muted };
                c.text(inner.x, bottom - lead, cap, ink, &self.status_line(), TextStyle::Regular);
                bottom -= lead + m.gap(Space::Xs);
            }
        }

        // a refusal
        let small_c = m.size(TypeRole::Caption);
        if let Some(e) = self.error.clone().filter(|_| self.model_error.is_none()) {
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
        // F-ASK-1: the assistant's question: its card is the person's to answer, at most MAX_CARD_FRAC of the pane
        if let Some(mut card) = self.question.take() {
            let room = ((bottom - top) * askcard::MAX_CARD_FRAC).max(0.0);
            let h = card.draw(c, th, m, inner.x, bottom, inner.w, room);
            bottom -= h + sm;
            self.question = Some(card);
        }
        // the approval card
        if let Some(a) = self.approval.clone() {
            let size = m.size(TypeRole::Body);
            let lead = m.leading(size);
            let lines = wrap(c, size, TextStyle::Bold, &format!("Allow: {}", a.summary), inner.w - 2.0 * md);
            let shown = lines.len().min(3);
            let clock = self.approval_countdown();
            let clock_lead = if clock.is_some() { m.leading(small_c) } else { 0.0 };
            let h = shown as f32 * lead + clock_lead + t + 2.0 * md + sm;
            if bottom - h > top {
                let card = Rect::new(inner.x, bottom - h, inner.w, h);
                let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
                c.outline(card, rad, m.tokens.focus_width(), th.amber);
                for (i, l) in lines.iter().take(shown).enumerate() {
                    c.text(card.x + md, card.y + sm + i as f32 * lead, size, th.text, l, TextStyle::Bold);
                }
                if let Some(line) = &clock {
                    let line = fit(c, small_c, line, TextStyle::Regular, card.w - 2.0 * md);
                    c.text(card.x + md, card.y + sm + shown as f32 * lead, small_c, th.dim, &line, TextStyle::Regular);
                }
                let by = card.bottom() - t - sm;
                if let Some((call, _)) = phone_unlisted(&a) {
                    // F-NET-36: a number that is not in the person's list: the stronger "once", the way to add it, and no
                    let once = if call { "Call once" } else { "Send once" };
                    widgets::button_flow(c, th, m, Rect::new(card.x + md, by, card.w - 2.0 * md, t), &[ButtonSpec::new(once, self.base + A_ALLOW, true), ButtonSpec::new("Add to my list", self.base + A_ADD_LIST, false), ButtonSpec::new("Deny", self.base + A_DENY, false)]);
                } else {
                    let bw = ((card.w - md - 2.0 * md) / 2.0).max(0.0);
                    widgets::button(c, th, m, Rect::new(card.x + md, by, bw, t), "Allow", self.base + A_ALLOW, true);
                    widgets::button(c, th, m, Rect::new(card.x + 2.0 * md + bw, by, bw, t), "Deny", self.base + A_DENY, false);
                }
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
        // the words of each block that go to the rich text widget when they hold more than plain words (index as `blocks`)
        let mut srcs: Vec<Option<String>> = Vec::new();
        self.tool_taps.clear();
        for e in &self.entries {
            let open = matches!(e, Entry::Tool { call, .. } if self.tool_open.contains(call));
            let mut b = bubble_of(c, m, e, size, log.w, open);
            if let Entry::Tool { call, tool, state: ToolState::Done | ToolState::Failed, text } = e {
                if tool_foldable(text) && self.tool_taps.len() < MAX_ENTRIES {
                    b.tap = Some((self.base + TOOL_AT + self.tool_taps.len() as u32, format!("{tool} result"), open));
                    self.tool_taps.push(call.clone());
                }
            }
            blocks.push(b);
            srcs.push(if let Entry::Assistant(t) | Entry::User(t) = e { Some(t.clone()) } else { None });
            // KI-32003: the pictures a finished tool names (`IMAGE: <path>`) are drawn under its line, each as a block of its own that the rich text widget draws
            if let Entry::Tool { state: ToolState::Done, text, .. } = e {
                for path in tool_pictures(text) {
                    let name = path.rsplit('/').next().unwrap_or("picture").to_string();
                    blocks.push(bubble_of(c, m, &Entry::Note(format!("Picture: {name}")), size, log.w, false));
                    srcs.push(Some(format!("![{}]({})", name.replace(['[', ']'], ""), encode_path(&path))));
                }
            }
        }
        for p in &self.pending {
            blocks.push(bubble_of(c, m, &Entry::Pending(p.clone()), size, log.w, false));
            srcs.push(None);
        }
        if !self.partial.is_empty() {
            blocks.push(bubble_of(c, m, &Entry::Assistant(self.partial.clone()), size, log.w, false));
        } else if self.busy && self.approval.is_none() && self.question.is_none() {
            blocks.push(bubble_of(c, m, &Entry::Note("Assistant is working...".into()), size, log.w, false));
        }
        if blocks.is_empty() && self.error.is_none() {
            let lines = wrap(c, size, TextStyle::Regular, "Ask something, or give the assistant a task in this app.", log.w);
            // lane K2: with no model at all, one sentence and one button; the button only asks the app to open the chooser at the free group
            let note = if self.no_model_set_up() { wrap(c, size, TextStyle::Regular, "No model is set up yet. You can try a free one without a key or an account; you are asked before anything is sent.", log.w) } else { Vec::new() };
            // a small pane (800x480 at the largest text, 2026-12-04): the first line, the sentence and the button must not run down over the
            // input row. When all of it does not fit, the first line gives way (the sentence and the button are what the person can act on).
            let note_h = if note.is_empty() { 0.0 } else { note.len() as f32 * lh + lh * 0.25 + t };
            let intro_h = (lines.len() as f32 + if note.is_empty() { 0.0 } else { 0.5 }) * lh;
            let show_intro = note.is_empty() || intro_h + note_h <= log.h + 0.5;
            let mut y = log.y;
            if show_intro {
                c.clipped(log, &mut |cc| {
                    for (i, l) in lines.iter().enumerate() {
                        cc.text(log.x, log.y + i as f32 * lh, size, th.dim, l, TextStyle::Regular);
                    }
                });
                y = log.y + intro_h;
            }
            if !note.is_empty() {
                for l in &note {
                    if y + lh <= log.bottom() + 0.5 {
                        c.text(log.x, y, size, th.text, l, TextStyle::Regular);
                    }
                    y += lh;
                }
                let label = "Try a free model";
                let w = widgets::button_width(c, m, label).min(log.w);
                let by = y + lh * 0.25;
                if by + t <= log.bottom() + 0.5 {
                    widgets::button(c, th, m, Rect::new(log.x, by, w, t), label, self.base + A_TRY_FREE, true);
                }
            }
            // D-CHAT-PICK-1: the toasts and the tooltip are drawn on the first screen too (a toast raised before the first message was never seen)
            if let Some(r) = bar_at {
                self.search.draw(c, th, m, r, self.base + A_SEARCH_BAR);
            }
            self.toasts.draw(c, th, m, area);
            self.tip.draw(c, th, m, area);
            return;
        }
        // F-SDK-624a: the newest answers with a link, a quote, a rule or a table go to the rich text widget
        let mut rich_src: Vec<Option<String>> = vec![None; blocks.len()];
        {
            // F-SDK-624d: the person's own messages go to the rich text too when they hold a link, a quote, a rule or a table
            let mut texts: Vec<Option<&str>> = srcs.iter().map(|t| t.as_deref()).collect();
            if !self.partial.is_empty() {
                texts.push(Some(self.partial.as_str()));
            } else if blocks.len() > texts.len() {
                texts.push(None);
            }
            let (padx, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
            let inner_w = (log.w - 2.0 * padx - sm + padx).max(size);
            let (user_w, user_pad) = ((log.w - 2.0 * padx).max(size), m.gap(Space::Sm));
            let mut slot = 0;
            for (i, t) in texts.iter().enumerate().rev() {
                if slot >= MAX_RICH {
                    break;
                }
                let Some(t) = t.filter(|t| needs_rich(t)) else { continue };
                self.rich[slot].set_text(t);
                // F-SDK-624d: the pictures of this answer come from the core by address; the widget draws what it is handed
                let wanted: Vec<(usize, String, String)> = {
                    let r = &self.rich[slot];
                    r.images().into_iter().filter_map(|n| r.links().get(n).map(|l| (n, l.url.clone(), l.text.clone()))).collect()
                };
                for (n, url, name) in wanted {
                    if self.rich[slot].has_picture(n) {
                        continue;
                    }
                    if let Some(img) = want_picture(self.port.as_mut(), &mut self.pics, &mut self.toasts, &decode_path(&url), &name) {
                        self.rich[slot].set_picture(n, img);
                    }
                }
                let mine = blocks[i].tone == Tone::User;
                let r = &mut self.rich[slot];
                blocks[i].h = if mine { r.layout_height(c, m, user_w) + 2.0 * user_pad } else { r.layout_height(c, m, inner_w) };
                blocks[i].rich = Some(slot);
                if let Some(src) = rich_src.get_mut(i) {
                    *src = Some(t.to_string());
                }
                slot += 1;
            }
            self.rich_used = slot;
        }
        let total: f32 = blocks.iter().map(|b| b.h + gap).sum::<f32>() - if blocks.is_empty() { 0.0 } else { gap };
        let max_px = (total - log.h).max(0.0);
        // the number of the first plain line of each message (the selection and the marks count the plain lines of the whole transcript)
        let mut first_plain = Vec::with_capacity(blocks.len());
        let mut plain_n = 0usize;
        for b in &blocks {
            first_plain.push(plain_n);
            if b.rich.is_none() {
                plain_n += b.lines.len();
            }
        }
        // KI-24401: find the words in the lines as drawn (the words of an answer with links in its own text), mark the plain ones, and scroll to the current one
        let mut marks: Vec<(usize, usize, usize)> = Vec::new();
        let mut mark_cur = None;
        if self.search.is_open() {
            let mut slines: Vec<String> = Vec::new();
            let mut smap: Vec<(usize, Option<usize>, f32)> = Vec::new();
            let mut off = 0.0f32;
            for (i, b) in blocks.iter().enumerate() {
                match (&b.rich, rich_src.get(i).and_then(|s| s.as_ref())) {
                    (Some(_), Some(src)) => {
                        for l in src.lines() {
                            slines.push(l.to_string());
                            smap.push((i, None, off));
                        }
                    }
                    _ => {
                        let mut ly = off;
                        for (k, l) in b.lines.iter().enumerate() {
                            slines.push(l.text());
                            smap.push((i, Some(first_plain[i] + k), ly + l.before));
                            ly += l.before + m.leading(l.size);
                        }
                    }
                }
                off += b.h + gap;
            }
            self.search.find(&slines);
            let cur = self.search.current_index();
            for (n, mt) in self.search.matches().iter().enumerate() {
                if let Some((_, Some(g), _)) = smap.get(mt.line) {
                    if cur == Some(n) {
                        mark_cur = Some(marks.len());
                    }
                    marks.push((*g, mt.col, mt.len));
                }
            }
            if let Some(mt) = self.search.take_jump() {
                if let Some((_, _, at)) = smap.get(mt.line) {
                    let want = (at - log.h * JUMP_FRAC).clamp(0.0, max_px);
                    self.scroll_back = ((max_px - want) / lh).round().max(0.0) as usize;
                }
            }
        }
        self.sel.set_marks(marks, mark_cur);
        // the bar is drawn once the matches are known, so its count is this frame's
        if let Some(r) = bar_at {
            self.search.draw(c, th, m, r, self.base + A_SEARCH_BAR);
        }
        let max_back = (max_px / lh).ceil() as usize;
        self.scroll_back = self.scroll_back.min(max_back);
        let back_px = (self.scroll_back as f32 * lh).min(max_px);
        // the newest message sits at the bottom of the pane once the conversation is longer than the pane
        let mut y = log.y - max_px + back_px;
        let (padx, pady) = (m.gap(Space::Md), m.gap(Space::Sm));
        let rich = &mut self.rich;
        let sel = &mut self.sel;
        sel.begin_window((0.0, 0.0), m, 0, log);
        let mut bi = 0usize;
        c.clipped(log, &mut |cc| {
            for b in &blocks {
                let at = bi;
                bi += 1;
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
                        Tone::Pending => th.amber,
                        _ => th.text,
                    };
                    let col_w = (log.w - (tx - x)).max(0.0);
                    if let Some(k) = b.rich {
                        if b.tone == Tone::User {
                            rich[k].draw(cc, th, m, Rect::new(tx, ty, (log.w - 2.0 * padx).max(0.0), b.h - 2.0 * pady));
                        } else {
                            rich[k].draw(cc, th, m, Rect::new(tx, ty, col_w, b.h));
                        }
                        y += b.h + gap;
                        continue;
                    }
                    // KI-24400: each line is registered with the selection (its highlight is drawn under the words), then drawn
                    for (k, l) in b.lines.iter().enumerate() {
                        let lead = m.leading(l.size);
                        chatmd::draw_band(cc, th, m, l, tx, ty, col_w);
                        if ty + l.before + lead >= log.y && ty + l.before <= log.bottom() {
                            sel.first_line(first_plain[at] + k);
                            let spans: Vec<(&str, TextStyle)> = l.spans.iter().map(|sp| (sp.text.as_str(), sp.style)).collect();
                            sel.line_marked(cc, th, (tx + l.x, ty + l.before), l.size, l.marker.as_ref().map_or("", |(m, _)| m.as_str()), &spans, l.soft);
                        }
                        chatmd::draw_text(cc, th, l, tx, ty, ink);
                        ty += l.before + lead;
                    }
                    if let Some((action, name, open)) = &b.tap {
                        // the same chevron icons the tree rows use: right when folded, down when open
                        let side = m.size(TypeRole::Small).min(b.h);
                        let first = b.lines.first().map(|l| m.leading(l.size)).unwrap_or(side);
                        let mark = Rect::new(x + sm / 2.0, y + ((first - side) / 2.0).max(0.0), side, side);
                        crate::icons::draw(cc, if *open { "chevron-down" } else { "chevron-right" }, mark, th.muted);
                        let mut hit = Hit::new(*action, name.clone(), Role::Button);
                        if *open {
                            hit.state |= Hit::EXPANDED;
                        }
                        cc.hit(Rect::new(x, y, log.w, b.h), hit);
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
        // KI-24401: the Search button floats at the top right of the transcript while the bar is closed (like Newest at the bottom)
        if !self.search.is_open() && !blocks.is_empty() {
            let bar_w = if max_px > 0.0 { m.line(Line::Thick) } else { 0.0 };
            crate::icons::icon_button(c, th, m, Rect::new((log.right() - t - bar_w - xs).max(log.x), log.y, t, t), "search", "Search", self.base + A_SEARCH);
        }
        // Lane M7: the toasts and the chip tooltip are drawn last, over the view (they take no room, so nothing moves when they show)
        self.toasts.draw(c, th, m, area);
        self.tip.draw(c, th, m, area);
        self.menu.draw(c, th, m, area);
    }

    /// KI-31001: the microphone inside the input field, left of the paste icon (or in its place without one): one press starts or stops dictation, through the
    /// app's own action. It wears the error colour while it listens and says so as a checked state. Nothing is drawn without `mic_action` or in a field too narrow.
    fn mic_icon(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, field: Rect) {
        let Some(action) = self.mic_action else { return };
        let side = m.control_h();
        let slots = if self.paste_action.is_some() { 2.0 } else { 1.0 };
        let r = Rect::new(field.right() - slots * (side + m.gap(Space::Xs)), field.y + m.gap(Space::Xs), side, side);
        if field.w <= side * (PASTE_ROOM + slots - 1.0) {
            return;
        }
        crate::widgets::surface(c, th, m, r, th.button, crate::tokens::Radius::Md, false);
        let g = m.font(m.tokens.glyph()).min(r.w).min(r.h);
        c.icon_weighted("mic", Rect::new(r.x + (r.w - g) / 2.0, r.y + (r.h - g) / 2.0, g, g), if self.mic_on { th.err } else { th.text }, m.skin.icon_weight);
        c.hit(r, Hit::new(action, MIC_NAME, Role::Button).with_state(if self.mic_on { Hit::CHECKED } else { 0 }));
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

/// The name of the microphone button in the message field (the switch of the top row keeps the name "Dictate").
pub const MIC_NAME: &str = "Dictate by voice";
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
    /// F-SDK-7496: a message not sent yet, in the "not processed" colour.
    Pending,
}

/// F-SDK-624d: the picture of an address in an answer, asked of the core once it is wanted and kept: `Some` when it is there; a refusal or an unusable picture is said once
/// (a toast that names the picture), a port that offers no pictures is not an error (the named box is the picture), and no more than [`MAX_PICS`] addresses are asked.
fn want_picture(port: &mut dyn AssistantPort, pics: &mut Vec<(String, PicState)>, toasts: &mut Toasts, url: &str, name: &str) -> Option<crate::canvas::Image> {
    let i = match pics.iter().position(|(u, _)| u == url) {
        Some(i) => i,
        None if pics.len() >= if url.starts_with('/') { MAX_PICS + MAX_TOOL_PICS } else { MAX_PICS } => return None,
        None => {
            pics.push((url.to_string(), PicState::Asking));
            pics.len() - 1
        }
    };
    match &pics[i].1 {
        PicState::Have(img) => return Some(img.clone()),
        PicState::Over => return None,
        PicState::Asking => {}
    }
    let why = match port.picture(url) {
        PictureAnswer::NotOffered => {
            pics[i].1 = PicState::Over;
            return None;
        }
        PictureAnswer::Pending => return None,
        PictureAnswer::Ready(img) => match img.check() {
            Ok(()) => {
                pics[i].1 = PicState::Have(img.clone());
                return Some(img);
            }
            Err(e) => e,
        },
        PictureAnswer::Failed(w) => w,
    };
    pics[i].1 = PicState::Over;
    toasts.push(&format!("The picture \"{name}\" could not be shown: {why}"), Kind::Warn);
    None
}

/// F-SDK-624a: whether an answer holds something only the rich text widget draws: a link (written or a bare address), a quote, a rule or a table.
fn needs_rich(t: &str) -> bool {
    t.contains("](") || t.contains("http://") || t.contains("https://") || t.lines().any(|l| {
        let l = l.trim_start();
        let rule = l.len() >= 3 && l.trim().chars().all(|c| c == '-' || c == '*' || c == '_') && l.trim().chars().all(|c| c == l.trim().chars().next().unwrap_or('-'));
        l.starts_with("> ") || l.starts_with('|') || rule
    })
}

/// One message laid out: its words broken into lines and the height it takes.
struct Bubble {
    tone: Tone,
    lines: Vec<DrawLine>,
    h: f32,
    /// F-SDK-624a: the rich text drawing this answer (a slot of `ChatView::rich`).
    rich: Option<usize>,
    /// KI-8026: a finished tool line that can be opened: its action number, its name for a screen reader and whether the whole result is shown.
    tap: Option<(u32, String, bool)>,
}

/// Lay one entry out in a column `avail` wide. The assistant's words are read for headings, lists, code and bold (F-SDK-311); the person's words and the
/// quiet lines are drawn as written.
fn bubble_of(c: &mut dyn Canvas, m: &Metrics, e: &Entry, body: f32, avail: f32, open: bool) -> Bubble {
    let (tone, text) = match e {
        Entry::User(t) => (Tone::User, t.clone()),
        Entry::Assistant(t) => (Tone::Assistant, t.clone()),
        Entry::Error(_) => (Tone::Problem, entry_text(e)),
        Entry::Pending(_) => (Tone::Pending, entry_text(e)),
        Entry::Tool { state: ToolState::Failed | ToolState::Denied, .. } => (Tone::Problem, entry_drawn(e, open)),
        Entry::Tool { .. } => (Tone::Quiet, entry_drawn(e, open)),
        Entry::Note(_) => (Tone::Quiet, entry_text(e)),
    };
    let size = if tone == Tone::Quiet { m.size(TypeRole::Small).min(body) } else { body };
    let (padx, pady) = (m.gap(Space::Md), m.gap(Space::Sm));
    let inset = if tone == Tone::User { 2.0 * padx } else { 2.0 * padx + m.gap(Space::Sm) };
    let lines = chatmd::layout(c, m, &text, size, (avail - inset).max(size), tone == Tone::Assistant);
    let h = chatmd::height(m, &lines) + if tone == Tone::User { 2.0 * pady } else { 0.0 };
    Bubble { tone, lines, h, rich: None, tap: None }
}

/// KI-8026: whether a finished tool's text is more than one short line (so the drawing folds it and a tap opens it).
fn tool_foldable(text: &str) -> bool {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next().unwrap_or("");
    lines.next().is_some() || first.trim().chars().count() > TOOL_LINE_CHARS
}

/// KI-8026: what the view draws for an entry: like `entry_text`, but a finished tool whose text is long shows only its first line (cut at
/// `TOOL_LINE_CHARS` with an ellipsis) until the person opens it. Only the drawing is short; `entry_text` (the transcript, Copy, File) stays whole.
fn entry_drawn(e: &Entry, open: bool) -> String {
    if let Entry::Tool { tool, state: state @ (ToolState::Done | ToolState::Failed), text, .. } = e {
        if !open && tool_foldable(text) {
            let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            let cut: String = first.chars().take(TOOL_LINE_CHARS).collect();
            let word = if *state == ToolState::Done { "done" } else { "failed" };
            return format!("Tool {tool} {word}: {cut}\u{2026}");
        }
    }
    entry_text(e)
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
        Entry::Pending(t) => format!("Not sent yet: {t}"),
        Entry::Error(t) => format!("Problem: {t}"),
    }
}

/// Break `s` into lines that each measure at most `max_w` (on words; a word longer than a line is cut). Empty lines of the text stay.
/// F-NET-36: the card of a phone tool (`phone_send`, `phone_call`) for a number that is not in the person's list: (is it a call, the number from the call's
/// arguments, empty when they do not say). Only the two tools count: the words of a card alone never change the buttons.
fn phone_unlisted<'a>(a: &'a Approval) -> Option<(bool, String)> {
    let call = match a.tool.rsplit([':', '.']).next().unwrap_or(&a.tool) {
        "phone_send" => false,
        "phone_call" => true,
        _ => return None,
    };
    const MARK: &str = "? This number is not in your list";
    if !a.summary.contains("not in your list") {
        return None;
    }
    // F-NET-40: what the real agent writes is the card itself: "Send this text message to +1555...? This number is not in your list." or "Call Name (+1555...)? ...".
    // The detail is the whole card and the summary its first line (with the always-asks words after it); the arguments are not in the event.
    let first = |t: &'a str| t.lines().next().unwrap_or("");
    let number = [first(&a.detail), first(&a.summary)]
        .into_iter()
        .filter_map(|l| l.find(MARK).map(|i| &l[..i]))
        .find_map(|head| {
            let who = ["Send this text message to ", "Send to ", "Call "].iter().find_map(|p| head.strip_prefix(p))?;
            let n = match (who.ends_with(')'), who.rfind('(')) {
                (true, Some(i)) => &who[i + 1..who.len() - 1],
                _ => who,
            };
            (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '+')).then(|| n.to_string())
        })
        // an older card that carried the arguments: the value of "to" (a plain scan)
        .or_else(|| a.detail.split("\"to\"").nth(1).and_then(|r| r.split('"').nth(1)).filter(|n| n.chars().all(|c| c.is_ascii_digit() || c == '+')).map(str::to_string))
        .unwrap_or_default();
    Some((call, number))
}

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
