//! The phone's QUESTIONS and AGENTS screens (EXPERIMENTAL, F-MOB-195): one list of the questions agents wait on over every paired computer
//! (with the computer's name and role), a reply field that sends one `agents.tell`, "only at the computer" lines for approvals and blocked
//! runs, the agents of every computer (waiting first) and an ask entry that can name a feature row. It is an SDK app at phone width over a
//! small network trait ([`QuestionsNet`]); the pure parts are in [`crate::inbox`]. Nothing here answers an approval, a vault, a key or an
//! update card: those lines have no button.
//!
//! OVERLAP with the lane that builds the phone's tile menu (`PhoneShell`, `screens.rs`): the few drawing helpers below (`header`, `rows`) are
//! a private copy of the same small shape so the two branches merge without touching each other; at the merge this app becomes a tile of
//! `PhoneShell` and the helpers can be shared. The app is not wired into `PhoneView` yet.

use crate::inbox::{ask_call, merge, pick_agents, waiting_line, Inbox, Question, Role, SharedOutbox, Target};
use crate::scope::ScopeSet;
use crate::serve::serve_agents;
use crate::wire::{fleet_role_read, waiting_read, Answer, Call, Waiting};
use iyakki_ui_sdk::agentinbox::{AgentList, MemAgents};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};
use std::collections::BTreeMap;

/// The app id.
pub const ID: &str = "questions-phone";
const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_AGENTS: u32 = 3;
const A_SEND: u32 = 4;
const A_FIELD_A: u32 = 5;
const A_FIELD_B: u32 = 6;
const A_ROW0: u32 = 16;
const MAX_ROWS: usize = 64;
/// How many ticks (about 30 a second) between two reads of the computers.
const POLL_TICKS: u32 = 90;

/// One paired computer as the screens last heard it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerSeen {
    pub name: String,
    pub role: Role,
    /// `None`: no answer yet, or the computer refused.
    pub waiting: Option<Waiting>,
    pub agents: Option<AgentList>,
}

/// What the screens need of the phone's link to its computers.
pub trait QuestionsNet {
    /// Ask every paired computer (name, fleet role, what waits, its agents).
    fn computers(&mut self) -> Vec<ComputerSeen>;
    /// Send a call to a computer; the answer is taken with [`QuestionsNet::outcome`].
    fn send(&mut self, computer: &str, call: &Call);
    /// `Some` once the computer answered the call: done, or the sentence it refused with.
    fn outcome(&mut self, call_id: u64) -> Option<Result<(), String>>;
}

/// Fake computers: each one a `MemAgents` served through the real wire and scope check of this crate.
pub struct MemQuestionsNet {
    scopes: ScopeSet,
    computers: Vec<(String, Role, MemAgents)>,
    sent: Vec<Call>,
    results: BTreeMap<u64, Result<(), String>>,
}

impl MemQuestionsNet {
    pub fn new(scopes: ScopeSet) -> MemQuestionsNet {
        MemQuestionsNet { scopes, computers: Vec::new(), sent: Vec::new(), results: BTreeMap::new() }
    }

    pub fn add(&mut self, name: &str, role: Role, mut agents: MemAgents) {
        agents.set_fleet_role(role.label());
        self.computers.push((name.to_string(), role, agents));
    }

    /// Every call the screens sent, in order.
    pub fn sent(&self) -> &[Call] {
        &self.sent
    }
}

impl QuestionsNet for MemQuestionsNet {
    fn computers(&mut self) -> Vec<ComputerSeen> {
        let scopes = self.scopes;
        self.computers
            .iter_mut()
            .map(|(name, _, m)| {
                let mut ask = |line: &str| Answer::parse(&serve_agents(m, scopes, line, &mut |_, _| {})).ok().and_then(|a| a.result.ok());
                let waiting = ask("call 1 mobile.waiting").map(|b| waiting_read(&b));
                let role = ask("call 2 mobile.fleet_role").map(|b| Role::parse(&fleet_role_read(&b))).unwrap_or(Role::Alone);
                let agents = ask("call 3 agents.agents").map(|b| crate::wire::agents_read(&b));
                ComputerSeen { name: name.clone(), role, waiting, agents }
            })
            .collect()
    }

    fn send(&mut self, computer: &str, call: &Call) {
        self.sent.push(call.clone());
        let scopes = self.scopes;
        let result = match self.computers.iter_mut().find(|c| c.0 == computer) {
            Some((_, _, m)) => match Answer::parse(&serve_agents(m, scopes, &call.line(), &mut |_, _| {})) {
                Ok(a) => a.result.map(|_| ()).map_err(|(_, sentence)| sentence),
                Err(e) => Err(e),
            },
            None => Err("That computer is not paired.".to_string()),
        };
        self.results.insert(call.id, result);
    }

    fn outcome(&mut self, call_id: u64) -> Option<Result<(), String>> {
        self.results.remove(&call_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    List,
    Reply(Question),
    Agents,
    Ask(Target),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Feature,
    Question,
}

pub struct QuestionsApp<N: QuestionsNet> {
    net: N,
    out: SharedOutbox,
    seen: Vec<ComputerSeen>,
    heard: bool,
    screen: Screen,
    scroll: usize,
    note: String,
    reply: String,
    feature: String,
    question: String,
    focus: Focus,
    pending: Vec<(u64, String)>,
    ticks: u32,
}

impl<N: QuestionsNet> QuestionsApp<N> {
    pub fn new(mut net: N, out: SharedOutbox) -> QuestionsApp<N> {
        let seen = net.computers();
        QuestionsApp { net, out, heard: !seen.is_empty(), seen, screen: Screen::List, scroll: 0, note: String::new(), reply: String::new(), feature: String::new(), question: String::new(), focus: Focus::Question, pending: Vec::new(), ticks: 0 }
    }

    pub fn net(&self) -> &N {
        &self.net
    }

    fn inbox(&self) -> Inbox {
        merge(&self.seen.iter().filter_map(|c| c.waiting.clone().map(|w| (c.name.clone(), w))).collect::<Vec<_>>())
    }

    fn role_of(&self, computer: &str) -> Role {
        self.seen.iter().find(|c| c.name == computer).map(|c| c.role).unwrap_or(Role::Alone)
    }

    /// `Kitchen (master)` or `Kitchen`.
    fn who(&self, computer: &str) -> String {
        match self.role_of(computer) {
            Role::Alone => computer.to_string(),
            r => format!("{computer} ({})", r.label()),
        }
    }

    fn question_line(&self, q: &Question) -> String {
        format!("{} · {}: {}", self.who(&q.computer), q.workspace, q.title)
    }

    fn targets(&self) -> Vec<Target> {
        self.seen.iter().flat_map(|c| c.agents.as_ref().map(|l| pick_agents(&c.name, c.role, l)).unwrap_or_default()).collect()
    }

    fn poll(&mut self) {
        self.seen = self.net.computers();
        self.heard = true;
    }

    fn settle_pending(&mut self) {
        let mut still = Vec::new();
        for (id, computer) in std::mem::take(&mut self.pending) {
            match self.net.outcome(id) {
                None => still.push((id, computer)),
                Some(Ok(())) => {
                    self.out.borrow_mut().settled(id, true);
                    self.note = format!("Sent to {computer}.");
                    self.reply.clear();
                    self.question.clear();
                    self.feature.clear();
                    self.screen = if matches!(self.screen, Screen::Ask(_)) { Screen::Agents } else { Screen::List };
                    self.scroll = 0;
                    self.poll();
                }
                Some(Err(words)) => {
                    self.out.borrow_mut().settled(id, false);
                    self.note = words;
                }
            }
        }
        self.pending = still;
    }

    fn send_reply(&mut self, q: &Question) {
        let text = self.reply.clone();
        let sent = self.out.borrow_mut().send(q, &text);
        match sent {
            Err(w) => self.note = w,
            Ok(None) => self.note = "That reply is already being sent.".into(),
            Ok(Some(call)) => {
                self.net.send(&q.computer, &call);
                self.pending.push((call.id, q.computer.clone()));
                self.note = "Sending...".into();
            }
        }
    }

    fn send_ask(&mut self, t: &Target) {
        if !self.pending.is_empty() {
            self.note = "That question is already being sent.".into();
            return;
        }
        let id = self.out.borrow_mut().call_id();
        let feature = self.feature.trim().to_string();
        match ask_call(id, t, (!feature.is_empty()).then_some(feature.as_str()), &self.question) {
            Err(w) => self.note = w,
            Ok(call) => {
                self.net.send(&t.computer, &call);
                self.pending.push((id, t.computer.clone()));
                self.note = "Sending...".into();
            }
        }
    }

    fn back(&mut self) -> Flow {
        self.note.clear();
        self.scroll = 0;
        match self.screen {
            Screen::List => Flow::Back,
            Screen::Agents | Screen::Reply(_) => {
                self.screen = Screen::List;
                Flow::Stay
            }
            Screen::Ask(_) => {
                self.screen = Screen::Agents;
                Flow::Stay
            }
        }
    }

    fn typed(&mut self, s: &str, backspace: bool) {
        let field = match (&self.screen, self.focus) {
            (Screen::Reply(_), _) => &mut self.reply,
            (Screen::Ask(_), Focus::Feature) => &mut self.feature,
            (Screen::Ask(_), Focus::Question) => &mut self.question,
            _ => return,
        };
        if backspace {
            field.pop();
        } else {
            field.extend(s.chars().filter(|c| !c.is_control()));
            if field.len() > crate::serve::MAX_TELL {
                field.truncate(crate::serve::MAX_TELL);
            }
        }
    }

    fn row_press(&mut self, i: usize) {
        match self.screen.clone() {
            Screen::List => {
                if let Some(q) = self.inbox().questions.get(i).cloned() {
                    self.reply.clear();
                    self.note.clear();
                    self.screen = Screen::Reply(q);
                }
            }
            Screen::Agents => {
                if let Some(t) = self.targets().get(i).cloned() {
                    self.question.clear();
                    self.feature.clear();
                    self.note.clear();
                    self.focus = Focus::Question;
                    self.screen = Screen::Ask(t);
                }
            }
            _ => {}
        }
    }
}

impl<N: QuestionsNet> UiApp for QuestionsApp<N> {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Questions".into()
    }
    fn wants_keyboard(&self) -> bool {
        matches!(self.screen, Screen::Reply(_) | Screen::Ask(_))
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => {
                self.ticks += 1;
                self.settle_pending();
                if self.ticks % POLL_TICKS == 0 {
                    self.poll();
                }
                Flow::Stay
            }
            UiEvent::Text(s) => {
                self.typed(s, false);
                Flow::Stay
            }
            UiEvent::Key(UiKey::Backspace) if self.wants_keyboard() => {
                self.typed("", true);
                Flow::Stay
            }
            UiEvent::Key(UiKey::Enter) => {
                match self.screen.clone() {
                    Screen::Reply(q) => self.send_reply(&q),
                    Screen::Ask(t) => self.send_ask(&t),
                    _ => {}
                }
                Flow::Stay
            }
            UiEvent::Key(UiKey::Esc) => self.back(),
            UiEvent::Wheel(n) => {
                self.scroll = if *n < 0 { self.scroll.saturating_sub(n.unsigned_abs() as usize) } else { self.scroll + *n as usize };
                Flow::Stay
            }
            UiEvent::Action(a) => {
                match *a {
                    A_BACK => return self.back(),
                    A_REFRESH => {
                        self.poll();
                        self.note.clear();
                    }
                    A_AGENTS => {
                        self.screen = Screen::Agents;
                        self.scroll = 0;
                        self.note.clear();
                    }
                    A_SEND => match self.screen.clone() {
                        Screen::Reply(q) => self.send_reply(&q),
                        Screen::Ask(t) => self.send_ask(&t),
                        _ => {}
                    },
                    A_FIELD_A => self.focus = Focus::Feature,
                    A_FIELD_B => self.focus = Focus::Question,
                    a if a >= A_ROW0 => self.row_press((a - A_ROW0) as usize + self.scroll),
                    _ => {}
                }
                Flow::Stay
            }
            _ => Flow::Stay,
        }
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let area = Rect::new(g, g, (w - g - g).max(0.0), (h - g - g).max(0.0));
        match self.screen.clone() {
            Screen::List => {
                let inbox = self.inbox();
                let status = if !self.heard { "Asking the computers...".to_string() } else if self.seen.is_empty() { "No computer is paired.".to_string() } else { waiting_line(&inbox) };
                let y = header(c, th, &m, area, &[ButtonSpec::new("Refresh", A_REFRESH, false), ButtonSpec::new("Agents", A_AGENTS, false)], "Questions", &status, &self.note);
                let mut rows: Vec<(String, u32)> = inbox.questions.iter().take(MAX_ROWS).enumerate().map(|(i, q)| (self.question_line(q), A_ROW0 + i as u32)).collect();
                rows.extend(inbox.machine.iter().map(|q| (format!("Only at the computer: {}", self.question_line(q)), NONE)));
                self.scroll = self.scroll.min(rows.len().saturating_sub(1));
                rows_list(c, th, &m, area, y, &rows, self.scroll);
            }
            Screen::Agents => {
                let y = header(c, th, &m, area, &[ButtonSpec::new("Back", A_BACK, false), ButtonSpec::new("Refresh", A_REFRESH, false)], "Agents", "Pick an agent to ask.", &self.note);
                let rows: Vec<(String, u32)> = self.targets().iter().take(MAX_ROWS).enumerate().map(|(i, t)| (t.label(), A_ROW0 + i as u32)).collect();
                self.scroll = self.scroll.min(rows.len().saturating_sub(1));
                rows_list(c, th, &m, area, y, &rows, self.scroll);
            }
            Screen::Reply(q) => {
                let y = header(c, th, &m, area, &[ButtonSpec::new("Back", A_BACK, false), ButtonSpec::new("Send", A_SEND, true)], &format!("Reply to {}", self.who(&q.computer)), &format!("{}: {}", q.workspace, q.title), &self.note);
                let r = Rect::new(area.x, y, area.w, m.control_h());
                widgets::field(c, th, &m, r, "Your reply", &self.reply, true, A_FIELD_B);
            }
            Screen::Ask(t) => {
                let y = header(c, th, &m, area, &[ButtonSpec::new("Back", A_BACK, false), ButtonSpec::new("Send", A_SEND, true)], &format!("Ask {}", t.label()), "", &self.note);
                let fh = m.control_h();
                widgets::field(c, th, &m, Rect::new(area.x, y, area.w, fh), "Feature (optional)", &self.feature, self.focus == Focus::Feature, A_FIELD_A);
                widgets::field(c, th, &m, Rect::new(area.x, y + fh + m.gap(Space::Xs), area.w, fh), "Your question", &self.question, self.focus == Focus::Question, A_FIELD_B);
            }
        }
    }
}

const NONE: u32 = u32::MAX;

/// Buttons (wrapping), a bold title, a status line and the note (wrapped, never cut), like the other phone screens. Returns where content starts.
fn header(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[ButtonSpec], title: &str, status: &str, note: &str) -> f32 {
    let (sm, size, label) = (m.gap(Space::Sm), m.size(TypeRole::Body), m.size(TypeRole::Label));
    let mut y = widgets::button_flow(c, th, m, area, buttons).bottom + m.gap(Space::Xs);
    let t = fit(c, size, title, TextStyle::Bold, area.w);
    c.text(area.x, y, size, th.text, &t, TextStyle::Bold);
    y += m.leading(size) + sm;
    for s in [status, note].into_iter().filter(|s| !s.is_empty()) {
        for l in wrap(c, label, s, area.w) {
            c.text(area.x, y, label, th.text, &l, TextStyle::Regular);
            y += m.leading(label);
        }
        y += sm;
    }
    y
}

/// Pressable rows from `scroll`, plain text for `NONE`, as many as fit above the bottom of `area`.
fn rows_list(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, rows: &[(String, u32)], scroll: usize) {
    let (h, gap) = (m.min_target(), m.gap(Space::Xs));
    let mut y = y;
    for (text, action) in rows.iter().skip(scroll) {
        if y + h > area.bottom() {
            break;
        }
        let r = Rect::new(area.x, y, area.w, h);
        if *action == NONE {
            // a plain line is wrapped, never cut: it says where the person must go
            let size = m.size(TypeRole::Label);
            let lines = wrap(c, size, text, area.w);
            let need = lines.len() as f32 * m.leading(size);
            if y + need > area.bottom() {
                break;
            }
            for l in &lines {
                c.text(area.x, y, size, th.text, l, TextStyle::Regular);
                y += m.leading(size);
            }
            y += gap;
            continue;
        } else {
            widgets::row(c, th, m, r, text, false, *action);
        }
        y += h + gap;
    }
}

fn wrap(c: &mut dyn Canvas, size: f32, text: &str, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if c.measure(size, &joined, TextStyle::Regular) <= w || line.is_empty() {
            line = joined;
        } else {
            out.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    out.push(line);
    out
}
