//! `PhoneView`: the phone's messages, calls and the person's allowed numbers as one component (F-NET-36, D-BT-PHONE-1 and 2), over a
//! [`PhonePort`]. Little text, one thing per screen: Home (which phone, unread, calls) with three buttons, Messages (grouped by number), one
//! conversation, Compose, Calls, Dial, Allowed numbers and Add number.
//!
//! The rule of the screen is the core's: nothing is sent, dialled, added or removed until the person answers a card.
//! * a listed number: the card names the person and shows the exact text; ONE tap ("Yes, send", "Yes, call") does it;
//! * a number not in the list: the card says so and offers "Send once" (or "Call once"), "Add to my list" (which sends nothing and opens the add
//!   screen with the number) and "Cancel";
//! * a change of the list (add, remove): "Allow" or "Deny".
//!
//! A card is the only thing answerable while it shows (Esc cancels it). The text of a message is untrusted data from outside: it is drawn on one
//! line and nothing in it can press a button.
//!
//! What the app does: `tick()` (or `tick_at(now_ms)`, which reads again when due), `action(a)` for `owns(a)`, `key(k)`, `text(t)` while
//! `wants_keyboard()`, `wheel(n)`, `draw(...)`. `start_add(number)` opens the add screen (the chat's "Add to my list" hands the number over).
//! HOW TO REMOVE: see `phone.rs`.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::phone::{number_key, AllowedEntry, CardKind, FlowEntry, NumberKind, PhoneCall, PhoneCard, PhoneError, PhoneMsg, PhonePort, PhoneState, MAX_TEXT_CHARS};
use crate::runlog::one_line;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets::{self, ButtonSpec};

/// How often the phone is read again by `tick_at`, in milliseconds of the host's clock.
pub const REFRESH_MS: u64 = 3000;

const A_MESSAGES: u32 = 0;
const A_CALLS: u32 = 1;
const A_NUMBERS: u32 = 2;
const A_BACK: u32 = 3;
const A_NEW: u32 = 4;
const A_REPLY: u32 = 5;
const A_CALL_THREAD: u32 = 6;
const A_SEND: u32 = 7;
const A_TO: u32 = 8;
const A_TEXT: u32 = 9;
const A_NAME: u32 = 10;
const A_NUMBER: u32 = 11;
const A_KIND: u32 = 12;
const A_ADD: u32 = 13;
const A_DIAL: u32 = 14;
const A_DIAL_GO: u32 = 15;
const A_ANSWER: u32 = 16;
const A_HANGUP: u32 = 17;
const A_YES: u32 = 18;
const A_NO: u32 = 19;
const A_LIST: u32 = 20;
const A_FLOWS: u32 = 21;
const A_ROW0: u32 = 32;
const A_RM0: u32 = 160;
const ROWS: u32 = 96;
/// How many action numbers a Phone view uses, from the base the app gave it.
pub const ACTIONS: u32 = A_RM0 + 128;

const NO_PHONE: &str = "No phone is chosen: pair a phone in Settings, Bluetooth, then choose it as my phone.";
const FIELD_CHARS: usize = 64;

type Ink = [u8; 4];
/// A row of a list: its title, its quiet line and the name its tap has for a screen reader.
type Row = (String, String, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneScreen {
    Home,
    Threads,
    Thread,
    Compose,
    Calls,
    Dial,
    Allowed,
    AddNumber,
    /// F-NET-40: the flows approved to use the phone.
    Flows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    To,
    Text,
    Name,
    Number,
}

struct Thread {
    number: String,
    who: String,
    last: String,
    unread: usize,
}

pub struct PhoneView {
    port: Box<dyn PhonePort>,
    base: u32,
    screen: PhoneScreen,
    stack: Vec<PhoneScreen>,
    state: Option<PhoneState>,
    state_err: Option<String>,
    msgs: Result<Vec<PhoneMsg>, String>,
    calls: Result<Vec<PhoneCall>, String>,
    allowed: Vec<AllowedEntry>,
    flows: Result<Vec<FlowEntry>, String>,
    open: String,
    to: String,
    text: String,
    name: String,
    number: String,
    kind: NumberKind,
    focus: Focus,
    card: Option<PhoneCard>,
    note: Option<String>,
    error: Option<String>,
    scroll: usize,
    due: Option<u64>,
    /// Placed inside another page: Home has a Back button and Esc, which close the view (`take_closed`).
    closable: bool,
    closed: bool,
}

impl PhoneView {
    pub fn new(port: Box<dyn PhonePort>, action_base: u32) -> PhoneView {
        PhoneView {
            port,
            base: action_base,
            screen: PhoneScreen::Home,
            stack: Vec::new(),
            state: None,
            state_err: None,
            msgs: Ok(Vec::new()),
            calls: Ok(Vec::new()),
            allowed: Vec::new(),
            flows: Ok(Vec::new()),
            open: String::new(),
            to: String::new(),
            text: String::new(),
            name: String::new(),
            number: String::new(),
            kind: NumberKind::Family,
            focus: Focus::None,
            card: None,
            note: None,
            error: None,
            scroll: 0,
            due: None,
            closable: false,
            closed: false,
        }
    }

    /// The view sits inside another page (Settings, Bluetooth): its Home has a Back button, and Back or Esc there ends the view (`take_closed`).
    pub fn closable(mut self) -> PhoneView {
        self.closable = true;
        self
    }

    /// The person closed the view from its Home, once.
    pub fn take_closed(&mut self) -> bool {
        std::mem::take(&mut self.closed)
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    pub fn screen(&self) -> PhoneScreen {
        self.screen
    }
    /// The question waiting for the person, if any.
    pub fn card(&self) -> Option<&PhoneCard> {
        self.card.as_ref()
    }
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn wants_keyboard(&self) -> bool {
        self.card.is_none() && self.focus != Focus::None
    }

    /// Read the phone now (the state, and what the screen shows).
    pub fn tick(&mut self) {
        self.load();
    }

    /// The host's heartbeat: read again when due (the first call reads at once). The view has no clock of its own.
    pub fn tick_at(&mut self, now_ms: u64) {
        if self.due.is_some_and(|d| now_ms < d) {
            return;
        }
        self.due = Some(now_ms + REFRESH_MS);
        self.load();
    }

    fn load(&mut self) {
        match self.port.state() {
            Ok(s) => {
                self.state = Some(s);
                self.state_err = None;
            }
            Err(e) => {
                self.state = None;
                self.state_err = Some(e.sentence());
            }
        }
        match self.screen {
            PhoneScreen::Threads | PhoneScreen::Thread => self.msgs = self.port.messages().map_err(|e| e.sentence()),
            PhoneScreen::Calls => self.calls = self.port.calls().map_err(|e| e.sentence()),
            PhoneScreen::Flows => self.flows = self.port.flows().map_err(|e| e.sentence()),
            _ => {}
        }
        if let Ok(a) = self.port.allowed() {
            self.allowed = a;
        }
    }

    fn go(&mut self, to: PhoneScreen) {
        self.stack.push(self.screen);
        self.screen = to;
        self.scroll = 0;
        self.focus = Focus::None;
        self.error = None;
        self.note = None;
        self.load();
    }

    fn back(&mut self) {
        if self.stack.is_empty() && self.screen == PhoneScreen::Home {
            self.closed = self.closable;
            return;
        }
        self.screen = self.stack.pop().unwrap_or(PhoneScreen::Home);
        self.scroll = 0;
        self.focus = Focus::None;
        self.error = None;
        self.load();
    }

    /// Open the add screen with a number filled in (the chat's "Add to my list" hands the number over). Adds nothing.
    pub fn start_add(&mut self, number: &str) {
        self.card = None;
        self.stack = vec![PhoneScreen::Home, PhoneScreen::Allowed];
        self.screen = PhoneScreen::AddNumber;
        self.number = number.to_string();
        self.name.clear();
        self.kind = NumberKind::Family;
        self.focus = Focus::None;
        self.error = None;
        self.note = None;
        self.scroll = 0;
        self.load();
    }

    fn threads(&self) -> Vec<Thread> {
        let mut out: Vec<Thread> = Vec::new();
        for m in self.msgs.as_deref().unwrap_or(&[]) {
            let key = number_key(&m.number);
            match out.iter_mut().find(|t| number_key(&t.number) == key) {
                Some(t) => {
                    if t.who == t.number && !m.name.is_empty() {
                        t.who = m.name.clone();
                    }
                    if m.incoming && !m.read {
                        t.unread += 1;
                    }
                }
                None => out.push(Thread { number: m.number.clone(), who: if m.name.is_empty() { m.number.clone() } else { m.name.clone() }, last: one_line(&m.text, 120), unread: usize::from(m.incoming && !m.read) }),
            }
        }
        out
    }

    fn thread_who(&self) -> String {
        self.threads().into_iter().find(|t| number_key(&t.number) == number_key(&self.open)).map_or_else(|| self.open.clone(), |t| t.who)
    }

    fn plan(&mut self, r: Result<PhoneCard, PhoneError>) {
        match r {
            Ok(c) => {
                self.card = Some(c);
                self.error = None;
                self.note = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    fn answer_card(&mut self, yes: bool) {
        let Some(c) = self.card.take() else { return };
        match self.port.decide(&c.id, yes) {
            Ok(t) => {
                self.error = None;
                if yes {
                    match c.what {
                        CardKind::Send => {
                            self.text.clear();
                            self.back();
                        }
                        CardKind::Add => {
                            self.stack = vec![PhoneScreen::Home];
                            self.screen = PhoneScreen::Allowed;
                            self.focus = Focus::None;
                        }
                        CardKind::Call | CardKind::Remove | CardKind::Revoke => {}
                    }
                }
                self.load();
                self.note = Some(t);
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let i = a - self.base;
        // a question that waits is the only thing that can be answered
        if self.card.is_some() {
            match i {
                A_YES => self.answer_card(true),
                A_NO => self.answer_card(false),
                A_LIST => {
                    if let Some(c) = self.card.take() {
                        // nothing is sent: the question is dropped and the add screen opens with the number
                        let _ = self.port.decide(&c.id, false);
                        self.start_add(&c.number);
                    }
                }
                _ => {}
            }
            return true;
        }
        self.note = None;
        match i {
            A_MESSAGES => self.go(PhoneScreen::Threads),
            A_CALLS => self.go(PhoneScreen::Calls),
            A_NUMBERS => self.go(PhoneScreen::Allowed),
            A_FLOWS => self.go(PhoneScreen::Flows),
            A_BACK => self.back(),
            A_NEW => match self.screen {
                PhoneScreen::Threads => {
                    self.to.clear();
                    self.text.clear();
                    self.go(PhoneScreen::Compose);
                }
                PhoneScreen::Allowed => {
                    self.number.clear();
                    self.name.clear();
                    self.kind = NumberKind::Family;
                    self.go(PhoneScreen::AddNumber);
                }
                _ => {}
            },
            A_REPLY => {
                self.to = self.open.clone();
                self.text.clear();
                self.go(PhoneScreen::Compose);
            }
            A_CALL_THREAD => {
                let r = self.port.plan_call(&self.open.clone());
                self.plan(r);
            }
            A_SEND => {
                let r = self.port.plan_send(&self.to.clone(), &self.text.clone());
                self.plan(r);
            }
            A_TO => self.focus = Focus::To,
            A_TEXT => self.focus = Focus::Text,
            A_NAME => self.focus = Focus::Name,
            A_NUMBER => self.focus = Focus::Number,
            A_KIND => self.kind = self.kind.next(),
            A_ADD => {
                let r = self.port.plan_allow_add(&self.name.clone(), &self.number.clone(), self.kind);
                self.plan(r);
            }
            A_DIAL => {
                self.to.clear();
                self.go(PhoneScreen::Dial);
            }
            A_DIAL_GO => {
                let r = self.port.plan_call(&self.to.clone());
                self.plan(r);
            }
            A_ANSWER => {
                if let Err(e) = self.port.answer() {
                    self.error = Some(e.sentence());
                }
                self.load();
            }
            A_HANGUP => {
                if let Err(e) = self.port.hangup() {
                    self.error = Some(e.sentence());
                }
                self.load();
            }
            i if (A_ROW0..A_ROW0 + ROWS).contains(&i) => {
                let idx = self.scroll + (i - A_ROW0) as usize;
                if self.screen == PhoneScreen::Threads {
                    if let Some(t) = self.threads().get(idx) {
                        self.open = t.number.clone();
                        self.go(PhoneScreen::Thread);
                    }
                }
            }
            i if i >= A_RM0 => {
                let idx = self.scroll + (i - A_RM0) as usize;
                if self.screen == PhoneScreen::Flows {
                    if let Some(f) = self.flows.as_ref().ok().and_then(|f| f.get(idx)).cloned() {
                        let r = self.port.plan_flow_revoke(&f.flow);
                        self.plan(r);
                    }
                } else if let Some(e) = self.allowed.get(idx).cloned() {
                    let r = self.port.plan_allow_remove(&e.number);
                    self.plan(r);
                }
            }
            _ => {}
        }
        true
    }

    fn field(&mut self) -> Option<(&mut String, usize)> {
        match self.focus {
            Focus::None => None,
            Focus::To => Some((&mut self.to, FIELD_CHARS)),
            Focus::Text => Some((&mut self.text, MAX_TEXT_CHARS)),
            Focus::Name => Some((&mut self.name, FIELD_CHARS)),
            Focus::Number => Some((&mut self.number, FIELD_CHARS)),
        }
    }

    pub fn key(&mut self, k: UiKey) -> bool {
        if self.card.is_some() {
            if matches!(k, UiKey::Esc) {
                self.answer_card(false);
                return true;
            }
            return false;
        }
        if self.focus != Focus::None {
            match k {
                UiKey::Char(c) if !c.is_control() => {
                    if let Some((f, cap)) = self.field() {
                        if f.chars().count() < cap {
                            f.push(c);
                        }
                    }
                }
                UiKey::Backspace => {
                    if let Some((f, _)) = self.field() {
                        f.pop();
                    }
                }
                UiKey::Enter | UiKey::Esc => self.focus = Focus::None,
                _ => return false,
            }
            return true;
        }
        if matches!(k, UiKey::Esc) && (self.screen != PhoneScreen::Home || self.closable) {
            self.back();
            return true;
        }
        false
    }

    pub fn text(&mut self, t: &str) -> bool {
        if !self.wants_keyboard() {
            return false;
        }
        if let Some((f, cap)) = self.field() {
            for c in t.chars().filter(|c| !c.is_control()) {
                if f.chars().count() < cap {
                    f.push(c);
                }
            }
        }
        true
    }

    pub fn wheel(&mut self, n: i32) {
        self.scroll = (self.scroll as i64 - n as i64).clamp(0, 200) as usize;
    }

    // ---- drawing

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        // the first frame reads the phone once, so a pane shown before any tick is not empty
        if self.state.is_none() && self.state_err.is_none() {
            self.load();
        }
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let t = m.control_h().max(m.min_target());
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let mut bottom = inner.bottom();

        // the question at the bottom: it is the only thing answerable
        if let Some(card) = self.card.clone() {
            bottom = self.draw_card(c, th, m, inner, &card, bottom);
        }
        let mut y = inner.y;
        // the header row: Back (not on Home) and the title
        let title = match self.screen {
            PhoneScreen::Home => "Phone".to_string(),
            PhoneScreen::Threads => "Messages".to_string(),
            PhoneScreen::Thread => self.thread_who(),
            PhoneScreen::Compose => "New message".to_string(),
            PhoneScreen::Calls => "Calls".to_string(),
            PhoneScreen::Dial => "Call a number".to_string(),
            PhoneScreen::Allowed => "Allowed numbers".to_string(),
            PhoneScreen::AddNumber => "Add number".to_string(),
            PhoneScreen::Flows => "Flow approvals".to_string(),
        };
        let mut x = inner.x;
        if (self.screen != PhoneScreen::Home || self.closable) && y + t <= bottom + 0.5 {
            let w = widgets::button_width(c, m, "Back").min(inner.w);
            widgets::button_with(c, th, m, Rect::new(x, y, w, t), &ButtonSpec { enabled: self.card.is_none(), ..ButtonSpec::new("Back", self.base + A_BACK, false) });
            x += w + sm;
        }
        let head = fit(c, body, &title, TextStyle::Bold, (inner.right() - x).max(0.0));
        c.text(x, y + ((t - body) / 2.0).max(0.0), body, th.text, &head, TextStyle::Bold);
        y += t + xs;
        // a refusal or a note, one line each
        for (text, col) in [(self.error.clone(), th.err), (self.note.clone().filter(|_| self.error.is_none()), th.ok)] {
            if let Some(e) = text {
                if y + m.leading(cap) <= bottom + 0.5 {
                    let tx = fit(c, cap, &e, TextStyle::Regular, inner.w);
                    c.text(inner.x, y, cap, col, &tx, TextStyle::Regular);
                    y += m.leading(cap) + xs;
                }
            }
        }
        let area = Rect::new(inner.x, y, inner.w, (bottom - y).max(0.0));
        match self.screen {
            PhoneScreen::Home => self.draw_home(c, th, m, area),
            PhoneScreen::Threads => self.draw_threads(c, th, m, area),
            PhoneScreen::Thread => self.draw_thread(c, th, m, area),
            PhoneScreen::Compose => self.draw_compose(c, th, m, area),
            PhoneScreen::Calls => self.draw_calls(c, th, m, area),
            PhoneScreen::Dial => self.draw_dial(c, th, m, area),
            PhoneScreen::Allowed => self.draw_allowed(c, th, m, area),
            PhoneScreen::AddNumber => self.draw_add(c, th, m, area),
            PhoneScreen::Flows => self.draw_flows(c, th, m, area),
        }
    }

    fn line(&self, c: &mut dyn Canvas, m: &Metrics, area: Rect, y: &mut f32, text: &str, role: TypeRole, ink: Ink) {
        let size = m.size(role);
        if *y + m.leading(size) > area.bottom() + 0.5 {
            return;
        }
        let tx = fit(c, size, text, TextStyle::Regular, area.w);
        c.text(area.x, *y, size, ink, &tx, TextStyle::Regular);
        *y += m.leading(size) + m.gap(Space::Xs);
    }

    fn buttons(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: &mut f32, specs: &[ButtonSpec]) {
        let t = m.control_h().max(m.min_target());
        if *y + t > area.bottom() + 0.5 {
            return;
        }
        let end = widgets::button_flow(c, th, m, Rect::new(area.x, *y, area.w, area.bottom() - *y), specs);
        *y = end.bottom + m.gap(Space::Sm);
    }

    fn draw_home(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        if let Some(e) = self.state_err.clone() {
            self.line(c, m, area, &mut y, &e, TypeRole::Body, th.amber);
            return;
        }
        let Some(s) = self.state.clone() else { return };
        match &s.phone {
            None => {
                let size = m.size(TypeRole::Body);
                for l in crate::chatview::wrap(c, size, TextStyle::Regular, NO_PHONE, area.w).into_iter().take(3) {
                    self.line(c, m, area, &mut y, &l, TypeRole::Body, th.amber);
                }
            }
            Some(p) => {
                let w = if s.connected { "connected" } else { "not connected" };
                self.line(c, m, area, &mut y, &format!("{p}, {w}"), TypeRole::Body, th.text);
                let unread = match s.unread {
                    0 => "No unread messages".to_string(),
                    1 => "1 unread message".to_string(),
                    n => format!("{n} unread messages"),
                };
                self.line(c, m, area, &mut y, &unread, TypeRole::Caption, th.muted);
                if let Some(call) = &s.call {
                    let who = if call.name.is_empty() { &call.number } else { &call.name };
                    self.line(c, m, area, &mut y, &format!("Call: {who}, {}", call.state), TypeRole::Caption, th.amber);
                }
            }
        }
        let b = self.base;
        let mut specs = Vec::new();
        if s.phone.is_some() {
            specs.push(ButtonSpec::new("Messages", b + A_MESSAGES, true));
            specs.push(ButtonSpec::new("Calls", b + A_CALLS, false));
        }
        specs.push(ButtonSpec::new("Allowed numbers", b + A_NUMBERS, false));
        specs.push(ButtonSpec::new("Flow approvals", b + A_FLOWS, false));
        self.buttons(c, th, m, area, &mut y, &specs);
    }

    /// Rows of two lines each (a title and a quiet line), from `scroll`, as many as fit. `rm`: the action base of a Remove button on each row.
    fn rows(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, items: &[Row], row_action: Option<u32>, rm: Option<u32>) {
        let (xxs, md) = (m.gap(Space::Xxs), m.gap(Space::Md));
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let t = m.control_h().max(m.min_target());
        let rh = (m.leading(body) + m.leading(cap) + xxs * 2.0).max(t);
        let mut y = y;
        for (n, (title, sub, hit_name)) in items.iter().enumerate().skip(self.scroll) {
            let k = (n - self.scroll) as u32;
            if y + rh > area.bottom() + 0.5 || k >= ROWS {
                break;
            }
            let r = Rect::new(area.x, y, area.w, rh);
            widgets::surface(c, th, m, r, th.card, Radius::Sm, false);
            let mut text_w = r.w - 2.0 * md;
            if let Some(a) = rm {
                let label = format!("{} {title}", if self.screen == PhoneScreen::Flows { "Revoke" } else { "Remove" });
                let bw = widgets::button_width(c, m, &label).min(r.w * 0.5);
                text_w = (r.w - md - md - md - bw).max(0.0);
                widgets::button(c, th, m, Rect::new(r.right() - bw - xxs, r.y, bw, rh), &label, self.base + a + k, false);
            }
            let tt = fit(c, body, title, TextStyle::Bold, text_w);
            c.text(r.x + md, r.y + xxs, body, th.text, &tt, TextStyle::Bold);
            let st = fit(c, cap, sub, TextStyle::Regular, text_w);
            c.text(r.x + md, r.y + xxs + m.leading(body), cap, th.muted, &st, TextStyle::Regular);
            if let Some(a) = row_action {
                c.hit(r, Hit { action: self.base + a + k, name: hit_name.clone(), role: Role::ListItem, ..Default::default() });
            }
            y += rh + xxs;
        }
    }

    fn draw_threads(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new("New message", b + A_NEW, true)]);
        match &self.msgs {
            Err(e) => self.line(c, m, area, &mut y, e, TypeRole::Body, th.amber),
            Ok(v) if v.is_empty() => self.line(c, m, area, &mut y, "No messages.", TypeRole::Body, th.muted),
            Ok(_) => {
                let items: Vec<Row> = self.threads().into_iter().map(|t| (t.who.clone(), t.last, if t.unread > 0 { format!("{}, {} unread", t.who, t.unread) } else { t.who })).collect();
                self.rows(c, th, m, area, y, &items, Some(A_ROW0), None);
            }
        }
    }

    fn draw_thread(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new("Reply", b + A_REPLY, true), ButtonSpec::new("Call", b + A_CALL_THREAD, false)]);
        let who = self.thread_who();
        let lines: Vec<(String, String)> = self
            .msgs
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|x| number_key(&x.number) == number_key(&self.open))
            .map(|x| (format!("{}: {}", if x.incoming { who.as_str() } else { "You" }, one_line(&x.text, 400)), x.when.clone()))
            .collect();
        let (body, cap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption));
        for (text, when) in lines.iter().skip(self.scroll) {
            if y + m.leading(body) + m.leading(cap) > area.bottom() + 0.5 {
                break;
            }
            let tx = fit(c, body, text, TextStyle::Regular, area.w);
            c.text(area.x, y, body, th.text, &tx, TextStyle::Regular);
            y += m.leading(body);
            c.text(area.x, y, cap, th.dim, when, TextStyle::Regular);
            y += m.leading(cap) + m.gap(Space::Xs);
        }
    }

    fn fields(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: &mut f32, list: &[(&str, &str, Focus, u32)]) {
        let t = m.control_h().max(m.min_target());
        for (label, value, f, a) in list {
            if *y + t > area.bottom() + 0.5 {
                return;
            }
            widgets::field(c, th, m, Rect::new(area.x, *y, area.w, t), label, value, self.focus == *f && self.card.is_none(), self.base + a);
            *y += t + m.gap(Space::Sm);
        }
    }

    fn draw_compose(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.fields(c, th, m, area, &mut y, &[("To", &self.to, Focus::To, A_TO), ("Message", &self.text, Focus::Text, A_TEXT)]);
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new("Send", b + A_SEND, true)]);
    }

    fn draw_dial(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.fields(c, th, m, area, &mut y, &[("To", &self.to, Focus::To, A_TO)]);
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new("Call", b + A_DIAL_GO, true)]);
    }

    fn draw_calls(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        let mut specs = vec![ButtonSpec::new("Call a number", b + A_DIAL, true)];
        if let Some(call) = self.state.as_ref().and_then(|s| s.call.clone()) {
            let who = if call.name.is_empty() { call.number.clone() } else { call.name.clone() };
            if call.incoming && call.state == "ringing" {
                specs.push(ButtonSpec::new("Answer", b + A_ANSWER, true));
            }
            specs.push(ButtonSpec::new("Hang up", b + A_HANGUP, false));
            self.line(c, m, area, &mut y, &format!("Now: {who}, {}", call.state), TypeRole::Body, th.amber);
        }
        self.buttons(c, th, m, area, &mut y, &specs);
        match &self.calls {
            Err(e) => self.line(c, m, area, &mut y, e, TypeRole::Body, th.amber),
            Ok(v) if v.is_empty() => self.line(c, m, area, &mut y, "No calls.", TypeRole::Body, th.muted),
            Ok(v) => {
                let items: Vec<Row> = v.iter().map(|k| (if k.name.is_empty() { k.number.clone() } else { k.name.clone() }, format!("{}, {}", if k.incoming { "in" } else { "out" }, k.state), String::new())).collect();
                self.rows(c, th, m, area, y, &items, None, None);
            }
        }
    }

    fn draw_allowed(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new("Add number", b + A_NEW, true)]);
        if self.allowed.is_empty() {
            self.line(c, m, area, &mut y, "No numbers yet. A listed number needs one tap.", TypeRole::Body, th.muted);
            return;
        }
        let items: Vec<Row> = self.allowed.iter().map(|a| (a.name.clone(), format!("{}, {}", a.kind.word(), a.number), String::new())).collect();
        self.rows(c, th, m, area, y, &items, None, Some(A_RM0));
    }

    fn draw_flows(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        match &self.flows {
            Err(e) => self.line(c, m, area, &mut y, e, TypeRole::Body, th.amber),
            Ok(v) if v.is_empty() => self.line(c, m, area, &mut y, "No flow may use the phone. You approve one in the chat or in the flow's own page.", TypeRole::Body, th.muted),
            Ok(v) => {
                let items: Vec<Row> = v.iter().map(|f| (f.flow.clone(), format!("{}, {}", f.does(), f.numbers.join(", ")), String::new())).collect();
                self.rows(c, th, m, area, y, &items, None, Some(A_RM0));
            }
        }
    }

    fn draw_add(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut y = area.y;
        let b = self.base;
        self.fields(c, th, m, area, &mut y, &[("Name", &self.name, Focus::Name, A_NAME), ("Number", &self.number, Focus::Number, A_NUMBER)]);
        let kind = format!("Kind: {}", self.kind.word());
        self.buttons(c, th, m, area, &mut y, &[ButtonSpec::new(&kind, b + A_KIND, false), ButtonSpec::new("Add", b + A_ADD, true)]);
    }

    /// The card, at the bottom of `inner`; returns the new bottom for the screen above it.
    fn draw_card(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, inner: Rect, card: &PhoneCard, bottom: f32) -> f32 {
        let (sm, md, xs) = (m.gap(Space::Sm), m.gap(Space::Md), m.gap(Space::Xs));
        let t = m.control_h().max(m.min_target());
        let size = m.size(TypeRole::Body);
        let lead = m.leading(size);
        let b = self.base;
        let call = card.what == CardKind::Call;
        let specs: Vec<(String, u32, bool)> = match (card.what, card.on_list) {
            (CardKind::Send | CardKind::Call, true) => vec![((if call { "Yes, call" } else { "Yes, send" }).to_string(), A_YES, true), ("Cancel".into(), A_NO, false)],
            (CardKind::Send | CardKind::Call, false) => vec![((if call { "Call once" } else { "Send once" }).to_string(), A_YES, true), ("Add to my list".into(), A_LIST, false), ("Cancel".into(), A_NO, false)],
            (CardKind::Revoke, _) => vec![("Take back".into(), A_YES, true), ("Keep".into(), A_NO, false)],
            _ => vec![("Allow".into(), A_YES, true), ("Deny".into(), A_NO, false)],
        };
        // how many rows of buttons this width needs
        let avail = inner.w - 2.0 * sm;
        let mut rows = 1usize;
        let mut x = 0.0f32;
        for (l, _, _) in &specs {
            let w = widgets::button_width(c, m, l).min(avail);
            if x > 0.0 && x + w > avail {
                rows += 1;
                x = 0.0;
            }
            x += w + xs;
        }
        let lines = crate::chatview::wrap(c, size, TextStyle::Bold, &card.text, inner.w - 2.0 * md);
        let btn_h = rows as f32 * t + (rows as f32 - 1.0) * xs;
        let room = ((bottom - inner.y) * 0.9 - btn_h - 2.0 * md).max(0.0);
        let shown = ((room / lead).floor() as usize).min(lines.len()).min(6);
        let h = shown as f32 * lead + btn_h + 2.0 * md + if shown > 0 { sm } else { 0.0 };
        let r = Rect::new(inner.x, bottom - h, inner.w, h);
        let rad = widgets::surface(c, th, m, r, th.card_sel, Radius::Md, true);
        c.outline(r, rad, m.tokens.focus_width(), th.amber);
        for (i, l) in lines.iter().take(shown).enumerate() {
            let tx = if i + 1 == shown && lines.len() > shown { fit(c, size, &format!("{l} ..."), TextStyle::Bold, r.w - 2.0 * md) } else { l.clone() };
            c.text(r.x + md, r.y + md + i as f32 * lead, size, th.text, &tx, TextStyle::Bold);
        }
        let flow: Vec<ButtonSpec> = specs.iter().map(|(l, a, p)| ButtonSpec::new(l, b + a, *p)).collect();
        widgets::button_flow(c, th, m, Rect::new(r.x + sm, r.bottom() - md - btn_h, avail, btn_h), &flow);
        r.y - sm
    }
}
