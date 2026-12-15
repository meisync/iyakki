//! `AgentInboxView`: the AI IDE's agent inbox on the screen (F-IDE-130..135; owner 2026-12-06). One pane with three faces:
//!
//! * **The list**: a filter bar (Waiting for me, Working, Done, Failed, All; a count on each), a search box, the Workspaces button, the last day in
//!   one line, and the runs of ALL the person's workspaces as rows of one rounded group (the Settings row look of `settingrows`: bold title, grey
//!   line under it, hair dividers, a chevron). A run that waits has its answer in the row: Allow and Deny for an approval card, Reply for a question.
//! * **An agent** (any row opens it): its progress strip, its conversation, a reply box, and Pause or Resume, Stop (asks first), Summarise, Pin,
//!   Snooze and Open workspace.
//! * **The workspace switcher**: type a few letters, the workspaces the person went to last first, each with its rolled-up progress; picking one
//!   hands its folder to the host (`take_open`), which opens it or switches to it.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   inbox.tick()                       (reads the core every REFRESH_TICKS ticks)
//! event(Action): if inbox.owns(a) { inbox.action(a) }      event(Key/Text/Wheel): inbox.key(k) / inbox.text(t) / inbox.wheel(n)
//! view:          inbox.draw(c, th, &metrics, area);  then  inbox.take_open() and inbox.take_notice() for the host
//! ```
//!
//! THE APPROVAL RULE: `AgentsPort::answer` is called from exactly one place, [`AgentInboxView::answer`], which runs only for the action of a card's
//! own Allow or Deny button: a pointer press on it, or Enter while that button has the keyboard's focus ring. The keyboard never STARTS on those
//! buttons (it starts in the reply box, where Enter with no words does nothing), they are the LAST stops, and the stops do not wrap round. No timer,
//! no default key and nothing in the model answers a card.
//!
//! Sizes and colours come from the theme and the tokens. Nothing is drawn outside the area: what does not fit is left out and the wheel (or the
//! arrow keys) brings it in. HOW TO REMOVE: see `agentinbox.rs`.

use crate::agentinbox::{AgentRun, AgentsPort, Bucket, Filter, Inbox, Notice, StartTemplate, TalkLine, Wait};
use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::cards;
use crate::chatview::wrap;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::settingrows::{self, Control, Group, Row};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets::{self, ButtonSpec};
use crate::work::WorkError;

/// The most rows of the list drawn at once (each has four action numbers: open, Allow, Deny, Reply).
pub const MAX_ROWS: usize = 24;
/// The most workspaces the switcher draws at once.
pub const MAX_SPACES: usize = 12;
const A_FILTER: u32 = 0;
const A_CYCLE: u32 = 5;
const A_SEARCH: u32 = 6;
const A_SPACES: u32 = 7;
const A_BACK: u32 = 8;
const A_REPLY_BOX: u32 = 9;
const A_SEND: u32 = 10;
const A_ALLOW: u32 = 11;
const A_DENY: u32 = 12;
const A_PAUSE: u32 = 13;
const A_RESUME: u32 = 14;
const A_STOP: u32 = 15;
const A_YES: u32 = 16;
const A_NO: u32 = 17;
const A_SUMMARISE: u32 = 18;
const A_PIN: u32 = 19;
const A_SNOOZE: u32 = 20;
const A_OPEN_WS: u32 = 21;
const A_SPACE_BOX: u32 = 22;
const A_ROW: u32 = 24;
const A_ROW_ALLOW: u32 = A_ROW + MAX_ROWS as u32;
const A_ROW_DENY: u32 = A_ROW_ALLOW + MAX_ROWS as u32;
const A_ROW_REPLY: u32 = A_ROW_DENY + MAX_ROWS as u32;
const A_SPACE: u32 = A_ROW_REPLY + MAX_ROWS as u32;
/// How many action numbers the view uses, from the base the app gave it.
const A_SNOOZE_15: u32 = A_SPACE + MAX_SPACES as u32;
const A_SNOOZE_DAY: u32 = A_SNOOZE_15 + 1;
const A_TEMPLATES: u32 = A_SNOOZE_DAY + 1;
const A_TPL: u32 = A_TEMPLATES + 1;
/// The most saved starts the page draws at once.
pub const MAX_TEMPLATE_ROWS: usize = 12;
const A_TPL_ADD: u32 = A_TPL + MAX_TEMPLATE_ROWS as u32;
const A_TPL_SAVE: u32 = A_TPL_ADD + 1;
const A_TPL_CANCEL: u32 = A_TPL_SAVE + 1;
const A_TPL_FIELD: u32 = A_TPL_CANCEL + 1;
/// F-IDE-151: Other model (hand a stopped run to another model).
const A_MODEL: u32 = A_TPL_FIELD + 3;
pub const ACTIONS: u32 = A_MODEL + 1;
/// The core is read on the first tick and then every this many ticks (a tick comes about 30 times a second), and at once after every change.
pub const REFRESH_TICKS: u32 = 60;
/// What Summarise sends the agent.
pub const SUMMARISE: &str = "Summarise where you are: what is done, what is left, and what you need from me. Keep it short.";
/// How long Snooze hides a waiting run, in minutes.
pub const SNOOZE_MINUTES: i64 = 60;
/// The two other lengths (F-IDE-138a): 15 minutes and one day.
pub const SNOOZE_SHORT_MINUTES: i64 = 15;
pub const SNOOZE_DAY_MINUTES: i64 = 24 * 60;
/// The most characters of a reply (the core's own limit).
const MAX_REPLY: usize = 4000;
/// The most lines of a row's title and of its grey line; of a conversation in a pane too small to pin the controls.
const TITLE_LINES: usize = 2;
const SUB_LINES: usize = 3;
const TALK_LINES_SMALL: usize = 3;
/// A row of the list offers Allow and Deny only when the WHOLE request of its card fits in this many lines (else the person opens the agent to read it).
const CARD_LINES: usize = 6;
/// A box narrower than this many text sizes gets a row of its own.
const EM_BOX: f32 = 9.0;
/// The digest line is drawn only while this many controls of height (they grow with the text size) are left for the rows.
const DIGEST_ROOM: f32 = 8.0;

/// Which face the pane shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    List,
    /// The open agent (its work id).
    Agent(String),
    Spaces,
    /// F-IDE-141: the saved starts.
    Templates,
}

/// The form that adds a saved start (F-IDE-141a).
#[derive(Clone, Debug, Default)]
struct TplForm {
    fields: [String; 3],
    focus: usize,
    error: Option<String>,
}

/// The most characters each field of the form takes: workspace, title, goal (the core's own limits).
const TPL_LIMITS: [usize; 3] = [128, 120, 2000];

/// A block of the open agent's page (they are drawn top to bottom; in a small pane the wheel moves through them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Header,
    Strip,
    Talk,
    Card,
    Reply,
    Buttons,
}

pub struct AgentInboxView {
    port: Box<dyn AgentsPort>,
    base: u32,
    inbox: Inbox,
    mode: Mode,
    /// The chosen row of the list and the first row drawn.
    sel: usize,
    top: usize,
    search_focus: bool,
    /// The open agent: what is typed, which control has the keyboard (0: the reply box), the stop question, its conversation, the first block drawn.
    reply: String,
    focus: usize,
    focus_moved: bool,
    stop_ask: bool,
    /// F-IDE-151: the box asks for a model name (the typed text is the name), and the model the person was asked about (the Yes hands the run on).
    model_entry: bool,
    hand_ask: Option<String>,
    talk: Vec<TalkLine>,
    atop: usize,
    /// The switcher: what is typed and the chosen row.
    space_query: String,
    space_sel: usize,
    note: Option<String>,
    error: Option<String>,
    unavailable: bool,
    open_folder: Option<String>,
    loaded: bool,
    /// F-IDE-138: the pins, snoozes and recents were asked of the core (once; a port that keeps none is asked no more).
    prefs_read: bool,
    /// F-IDE-139: the core searches conversations (false once it said it cannot) and the text it last searched for.
    core_search: bool,
    /// F-IDE-141: the saved starts as last read, the chosen one, the question waiting for the person's yes (the row it is for, the words) and a note.
    templates: Vec<StartTemplate>,
    tpl_sel: usize,
    tpl_ask: Option<(usize, String)>,
    tpl_note: Option<String>,
    /// F-IDE-141a: the form that adds a saved start: workspace, title, goal, and which of the three has the keyboard.
    tpl_form: Option<TplForm>,
    searched: String,
    ticks: u32,
    /// What the last frame drew: the run and the card of each row, and the session of each switcher row (a press acts on what was SEEN).
    page: Vec<(String, Option<String>)>,
    space_page: Vec<String>,
    /// The sentence in `error` came from reading the runs (not from something the person did): the next read that works takes it away.
    read_failed: bool,
}

/// Where the buttons of a wrapping row go: each rectangle relative to (0, 0), and the height of the rows.
fn flow(c: &mut dyn Canvas, m: &Metrics, labels: &[&str], w: f32) -> (Vec<Rect>, f32) {
    let (h, gap) = (m.control_h(), m.gap(Space::Xs));
    let (mut x, mut y) = (0.0, 0.0);
    let mut out = Vec::new();
    for l in labels {
        let bw = widgets::button_width(c, m, l).min(w);
        if x > 0.0 && x + bw > w {
            x = 0.0;
            y += h + gap;
        }
        out.push(Rect::new(x, y, bw, h));
        x += bw + gap;
    }
    let total = if out.is_empty() { 0.0 } else { y + h };
    (out, total)
}

/// The words wrapped to `w`, at most `max` lines, each cut to the width (a word longer than a line never leaves it).
fn lines(c: &mut dyn Canvas, size: f32, style: TextStyle, s: &str, w: f32, max: usize) -> Vec<String> {
    wrap(c, size, style, s, w).into_iter().take(max).map(|l| fit(c, size, &l, style, w)).collect()
}

/// The words of an approval card wrapped to `w` with NOTHING left out: a word longer than a line is broken over lines, never cut with an ellipsis
/// (what the person allows must be what the person read).
fn whole(c: &mut dyn Canvas, size: f32, style: TextStyle, s: &str, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for l in wrap(c, size, style, s, w) {
        if c.measure(size, &l, style) <= w {
            out.push(l);
            continue;
        }
        let mut cur = String::new();
        for ch in l.chars() {
            let mut cand = cur.clone();
            cand.push(ch);
            if !cur.is_empty() && c.measure(size, &cand, style) > w {
                out.push(std::mem::take(&mut cur));
                cur.push(ch);
            } else {
                cur = cand;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

impl AgentInboxView {
    pub fn new(port: Box<dyn AgentsPort>, base: u32) -> AgentInboxView {
        AgentInboxView { port, base, inbox: Inbox::new(), mode: Mode::List, sel: 0, top: 0, search_focus: false, reply: String::new(), focus: 0, focus_moved: false, stop_ask: false, model_entry: false, hand_ask: None, talk: vec![], atop: 0, space_query: String::new(), space_sel: 0, note: None, error: None, read_failed: false, unavailable: false, open_folder: None, loaded: false, prefs_read: false, core_search: true, templates: vec![], tpl_sel: 0, tpl_ask: None, tpl_note: None, tpl_form: None, searched: String::new(), ticks: 0, page: vec![], space_page: vec![] }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// The model (filter, search, pins, snoozes, the switcher's roll-ups).
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    pub fn mode(&self) -> Mode {
        self.mode.clone()
    }

    /// How many runs wait for the person, for the tab, the tile and the Home chip (empty: none).
    pub fn badge(&self) -> String {
        self.inbox.badge()
    }

    /// The folder of the workspace the person asked to go to, once: the host opens it in the AI IDE or switches to it.
    pub fn take_open(&mut self) -> Option<String> {
        self.open_folder.take()
    }

    /// "Something waits for you", once per new wait: the host shows it and may play the attention sound.
    pub fn take_notice(&mut self) -> Option<Notice> {
        self.inbox.take_notice()
    }

    /// Does the pane take typed text now (the search box, the reply box, the switcher)?
    pub fn wants_keyboard(&self) -> bool {
        match self.mode {
            Mode::List => self.search_focus,
            Mode::Agent(_) => self.focus == 0,
            Mode::Spaces => true,
            Mode::Templates => self.tpl_form.is_some(),
        }
    }

    /// One tick: read the core on the first and then every [`REFRESH_TICKS`].
    pub fn tick(&mut self) {
        if self.loaded {
            self.ticks += 1;
            if self.ticks < REFRESH_TICKS {
                return;
            }
        }
        self.reload();
        self.keep_prefs();
    }

    /// Read the core now (the runs, the workspaces, the open agent's conversation).
    pub fn reload(&mut self) {
        self.ticks = 0;
        self.loaded = true;
        if !self.prefs_read {
            match self.port.prefs() {
                Ok(p) => {
                    self.inbox.set_prefs(p);
                    self.prefs_read = true;
                }
                Err(WorkError::Unavailable) => self.prefs_read = true,
                // a refusal is asked again at the next read; the inbox goes on with what it has
                Err(_) => {}
            }
        }
        match self.port.agents() {
            Ok(l) => {
                self.unavailable = false;
                // F-MOB-46: a read that failed before and works now takes its own sentence away (a port that answers "asking" first, then the list)
                if std::mem::take(&mut self.read_failed) {
                    self.error = None;
                }
                let spaces = self.port.workspaces().unwrap_or_default();
                self.inbox.load(l.runs, spaces, l.now);
            }
            Err(WorkError::Unavailable) => {
                self.unavailable = true;
                self.inbox.load(vec![], vec![], self.inbox.now());
            }
            Err(e) => {
                self.error = Some(e.words());
                self.read_failed = true;
            }
        }
        if let Mode::Agent(id) = self.mode.clone() {
            if self.inbox.get(&id).is_none() {
                self.mode = Mode::List;
                self.note = Some(format!("{id} is no longer in the ledger."));
            } else {
                self.read_talk(&id);
            }
        }
        self.sel = self.sel.min(self.inbox.rows().len().saturating_sub(1));
    }

    fn read_talk(&mut self, id: &str) {
        self.talk = self.port.talk(id).unwrap_or_default();
        self.inbox.remember_talk(id, &self.talk);
    }

    /// Show this filter.
    pub fn set_filter(&mut self, f: Filter) {
        self.inbox.set_filter(f);
        self.sel = 0;
        self.top = 0;
    }

    /// Open an agent: its conversation, with the keyboard in the reply box.
    pub fn open(&mut self, id: &str) {
        if self.inbox.get(id).is_none() {
            return;
        }
        self.mode = Mode::Agent(id.to_string());
        self.search_focus = false;
        self.reply.clear();
        self.focus = 0;
        self.focus_moved = true;
        self.atop = 0;
        self.stop_ask = false;
        self.model_entry = false;
        self.hand_ask = None;
        self.read_talk(id);
    }

    /// Ask "Stop this run?" on the open agent (the Stop button does this).
    pub fn ask_stop(&mut self) {
        if matches!(self.mode, Mode::Agent(_)) {
            self.hand_on_cancel();
            self.stop_ask = true;
        }
    }

    fn current(&self) -> Option<AgentRun> {
        match &self.mode {
            Mode::Agent(id) => self.inbox.get(id).cloned(),
            _ => None,
        }
    }

    /// The controls of the open agent in the order the keyboard walks them: the reply box first, the card's own buttons last.
    fn stops(&self, r: &AgentRun) -> Vec<(&'static str, u32)> {
        let mut v = vec![("Reply", A_REPLY_BOX), (if self.model_entry { "Hand on" } else { "Send" }, A_SEND)];
        v.extend(self.tools(r));
        v.push(("Back", A_BACK));
        if r.wait() == Wait::Approval {
            v.push(("Deny", A_DENY));
            v.push(("Allow", A_ALLOW));
        }
        v
    }

    /// The buttons under the reply box: what can be asked of this run now (or the answer to the stop question).
    fn tools(&self, r: &AgentRun) -> Vec<(&'static str, u32)> {
        if self.stop_ask || self.hand_ask.is_some() {
            return vec![("No", A_NO), ("Yes", A_YES)];
        }
        let mut v = vec![];
        if !r.over() {
            v.push(if r.paused { ("Resume", A_RESUME) } else { ("Pause", A_PAUSE) });
            v.push(("Stop", A_STOP));
        } else if r.bucket() == Bucket::Failed {
            v.push(("Resume", A_RESUME));
        }
        v.push(("Summarise", A_SUMMARISE));
        if r.paused || r.over() {
            v.push(("Other model", A_MODEL));
        }
        v.push(if self.inbox.pinned(&r.id) { ("Unpin", A_PIN) } else { ("Pin", A_PIN) });
        if r.bucket() == Bucket::Waiting {
            if self.inbox.snoozed_until(&r.id).is_some() {
                v.push(("Wake", A_SNOOZE));
            } else {
                v.push(("Snooze 15 min", A_SNOOZE_15));
                v.push(("Snooze 1 h", A_SNOOZE));
                v.push(("Snooze 1 day", A_SNOOZE_DAY));
            }
        }
        if !r.folder.is_empty() {
            v.push(("Open workspace", A_OPEN_WS));
        }
        v
    }

    /// The name of the control that has the keyboard on the open agent (empty elsewhere).
    pub fn focused(&self) -> String {
        self.current().and_then(|r| self.stops(&r).get(self.focus).map(|s| s.0.to_string())).unwrap_or_default()
    }

    fn said(&mut self, r: Result<String, WorkError>) {
        match r {
            Ok(w) => self.note = Some(w),
            Err(e) => self.error = Some(e.words()),
        }
        self.reload();
    }

    /// THE one place a card is answered: the action of the card's own Allow or Deny button (see the file's head).
    fn answer(&mut self, id: &str, card: Option<String>, allow: bool) {
        match card {
            Some(c) => {
                let r = self.port.answer(id, &c, allow);
                self.said(r);
            }
            None => self.error = Some("that approval is not waiting any more".into()),
        }
    }

    fn send(&mut self) {
        let Mode::Agent(id) = self.mode.clone() else { return };
        if self.reply.trim().is_empty() {
            return;
        }
        if self.model_entry {
            self.ask_hand_on(&id);
            return;
        }
        let text = std::mem::take(&mut self.reply);
        match self.port.tell(&id, &text) {
            Ok(w) => self.note = Some(w),
            Err(e) => {
                // what was typed is kept when it could not be sent
                self.reply = text;
                self.error = Some(e.words());
            }
        }
        self.reload();
    }

    /// F-IDE-151: the name is typed: the core checks the run and the model (a refusal is a sentence); then the person is asked.
    fn ask_hand_on(&mut self, id: &str) {
        let model = self.reply.trim().to_string();
        match self.port.hand_on_model(id, &model, false) {
            Ok(_) => self.hand_ask = Some(model),
            Err(e) => self.error = Some(e.words()),
        }
    }

    /// F-IDE-151: the person said Yes to the question: the run goes to the model.
    fn hand_on_yes(&mut self, id: &str) {
        let Some(model) = self.hand_ask.take() else { return };
        self.model_entry = false;
        self.reply.clear();
        match self.port.hand_on_model(id, &model, true) {
            Ok((_, w)) => self.note = Some(w),
            Err(e) => self.error = Some(e.words()),
        }
        self.reload();
    }

    /// F-IDE-151: leave the model entry and its question without handing anything on.
    fn hand_on_cancel(&mut self) {
        if self.model_entry {
            self.reply.clear();
        }
        self.model_entry = false;
        self.hand_ask = None;
    }

    /// F-IDE-141: read the saved starts and show them.
    fn open_templates(&mut self) {
        self.mode = Mode::Templates;
        self.tpl_sel = 0;
        self.tpl_ask = None;
        self.tpl_note = None;
        match self.port.templates() {
            Ok(t) => self.templates = t,
            Err(e) => {
                self.templates.clear();
                self.tpl_note = Some(e.words());
            }
        }
    }

    /// F-IDE-141a: open the form that adds a start; the workspace is the one the person went to last.
    fn open_tpl_form(&mut self) {
        let ws = self.inbox.spaces("").first().map(|s| s.session.clone()).unwrap_or_default();
        self.tpl_ask = None;
        self.tpl_note = None;
        self.tpl_form = Some(TplForm { fields: [ws, String::new(), String::new()], focus: 1, error: None });
    }

    /// F-IDE-141a: keep the new start through the core. A start that is not fit says why and stays in the form.
    fn save_tpl_form(&mut self) {
        let Some(mut f) = self.tpl_form.take() else { return };
        let (ws, title, goal) = (f.fields[0].trim().to_string(), f.fields[1].trim().to_string(), f.fields[2].trim().to_string());
        if ws.is_empty() || title.is_empty() {
            f.error = Some(if ws.is_empty() { "Name the workspace." } else { "Give the start a title." }.into());
            self.tpl_form = Some(f);
            return;
        }
        let n = self.templates.iter().filter_map(|t| t.id.strip_prefix('t').and_then(|x| x.parse::<u32>().ok())).max().unwrap_or(0) + 1;
        if self.templates.len() >= MAX_TEMPLATE_ROWS * 4 {
            f.error = Some("Too many saved starts: ask the assistant to remove one first.".into());
            self.tpl_form = Some(f);
            return;
        }
        let mut all = self.templates.clone();
        all.push(StartTemplate { id: format!("t{n}"), workspace: ws, title: title.clone(), goal });
        match self.port.set_templates(&all) {
            Ok(()) => {
                self.templates = all;
                self.tpl_note = Some(format!("Saved the start \"{title}\"."));
            }
            Err(e) => {
                f.error = Some(e.words());
                self.tpl_form = Some(f);
            }
        }
    }

    /// A press on a saved start: ask the person first (nothing starts); the question is the core's own words.
    fn ask_template(&mut self, i: usize) {
        let Some(t) = self.templates.get(i).cloned() else { return };
        self.tpl_sel = i;
        self.tpl_note = None;
        match self.port.start_template(&t.workspace, &t.title, &t.goal, false) {
            Ok((_, q)) => self.tpl_ask = Some((i, q)),
            Err(e) => self.tpl_note = Some(e.words()),
        }
    }

    /// The person said yes on the question of a saved start: it starts in its workspace.
    fn start_asked_template(&mut self) {
        let Some((i, _)) = self.tpl_ask.take() else { return };
        let Some(t) = self.templates.get(i).cloned() else { return };
        self.tpl_note = Some(match self.port.start_template(&t.workspace, &t.title, &t.goal, true) {
            Ok((_, said)) => said,
            Err(e) => e.words(),
        });
    }

    fn open_spaces(&mut self) {
        self.mode = Mode::Spaces;
        self.search_focus = false;
        self.space_query.clear();
        self.space_sel = 0;
    }

    fn pick_space(&mut self, session: &str) {
        let Some(s) = self.inbox.spaces("").into_iter().find(|s| s.session == session) else { return };
        self.mode = Mode::List;
        if s.folder.is_empty() {
            self.error = Some(format!("The core gave no folder for {session}."));
            return;
        }
        self.inbox.note_switch(session);
        self.open_folder = Some(s.folder);
    }

    /// A press on one of this view's controls. A pin, a snooze or a switch of workspace is then kept by the core (F-IDE-138).
    pub fn action(&mut self, a: u32) -> bool {
        let r = self.do_action(a);
        self.keep_prefs();
        self.search_core();
        r
    }

    /// F-IDE-139: when the search text changed and has three letters or more, ask the core which of the person's runs said it (also the ones never
    /// opened here). A core that cannot is not asked again.
    fn search_core(&mut self) {
        let q = self.inbox.query().trim().to_lowercase();
        if !self.core_search || q == self.searched {
            return;
        }
        self.searched = q.clone();
        if q.chars().count() < 3 {
            self.inbox.set_core_hits("", vec![]);
            return;
        }
        match self.port.search_talk(&q) {
            Ok(h) => self.inbox.set_core_hits(&q, h.into_iter().map(|x| x.id).collect()),
            Err(WorkError::Unavailable) => self.core_search = false,
            Err(_) => self.inbox.set_core_hits("", vec![]),
        }
    }

    /// Tell the core what changed in the pins, snoozes and recents; a core that keeps none is not asked again.
    fn keep_prefs(&mut self) {
        if self.prefs_read && self.inbox.take_dirty() {
            let _ = self.port.set_prefs(&self.inbox.prefs());
        }
    }

    fn do_action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        self.error = None;
        self.note = None;
        let n = a - self.base;
        let cur = self.current();
        if self.mode == Mode::Templates {
            match n {
                A_TPL_ADD => {
                    self.open_tpl_form();
                    return true;
                }
                A_TPL_SAVE if self.tpl_form.is_some() => {
                    self.save_tpl_form();
                    return true;
                }
                A_TPL_CANCEL if self.tpl_form.is_some() => {
                    self.tpl_form = None;
                    return true;
                }
                _ if (A_TPL_FIELD..A_TPL_FIELD + 3).contains(&n) && self.tpl_form.is_some() => {
                    if let Some(f) = self.tpl_form.as_mut() {
                        f.focus = (n - A_TPL_FIELD) as usize;
                    }
                    return true;
                }
                A_YES if self.tpl_ask.is_some() => {
                    self.start_asked_template();
                    return true;
                }
                A_NO if self.tpl_ask.is_some() => {
                    self.tpl_ask = None;
                    return true;
                }
                _ if (A_TPL..A_TPL + MAX_TEMPLATE_ROWS as u32).contains(&n) => {
                    self.ask_template((n - A_TPL) as usize);
                    return true;
                }
                _ => {}
            }
        }
        match n {
            _ if n < A_CYCLE => self.set_filter(Filter::ALL[n as usize]),
            A_CYCLE => self.step_filter(1),
            A_SEARCH => self.search_focus = true,
            A_SPACES => self.open_spaces(),
            A_TEMPLATES => self.open_templates(),
            A_BACK => {
                self.mode = Mode::List;
                self.stop_ask = false;
                self.hand_on_cancel();
            }
            A_MODEL => {
                let Some(r) = cur else { return false };
                if r.paused || r.over() {
                    self.stop_ask = false;
                    self.model_entry = true;
                    self.hand_ask = None;
                    self.reply.clear();
                    self.focus = 0;
                    self.focus_moved = true;
                }
            }
            A_YES if self.hand_ask.is_some() => {
                let Some(r) = cur else { return false };
                self.hand_on_yes(&r.id);
            }
            A_NO if self.hand_ask.is_some() => self.hand_on_cancel(),
            A_SPACE_BOX => {}
            A_REPLY_BOX => self.focus = 0,
            A_SEND => self.send(),
            A_ALLOW | A_DENY => match cur {
                Some(r) => self.answer(&r.id, r.card.map(|c| c.0), n == A_ALLOW),
                None => return false,
            },
            A_PAUSE | A_RESUME | A_YES | A_SUMMARISE => {
                let Some(r) = cur else { return false };
                let out = match n {
                    A_PAUSE => self.port.pause(&r.id),
                    A_RESUME => self.port.resume(&r.id),
                    A_YES => {
                        self.stop_ask = false;
                        self.port.cancel(&r.id)
                    }
                    _ => self.port.tell(&r.id, SUMMARISE),
                };
                self.said(out);
            }
            A_STOP => self.ask_stop(),
            A_NO => self.stop_ask = false,
            A_PIN => {
                let Some(r) = cur else { return false };
                self.inbox.pin(&r.id);
            }
            A_SNOOZE => {
                let Some(r) = cur else { return false };
                if self.inbox.snoozed_until(&r.id).is_some() {
                    self.inbox.unsnooze(&r.id);
                } else {
                    self.inbox.snooze(&r.id, SNOOZE_MINUTES);
                }
            }
            A_SNOOZE_15 | A_SNOOZE_DAY => {
                let Some(r) = cur else { return false };
                self.inbox.snooze(&r.id, if n == A_SNOOZE_15 { SNOOZE_SHORT_MINUTES } else { SNOOZE_DAY_MINUTES });
            }
            A_OPEN_WS => {
                let Some(r) = cur else { return false };
                self.inbox.note_switch(&r.workspace);
                self.open_folder = Some(r.folder);
            }
            _ if n >= A_SPACE => match self.space_page.get((n - A_SPACE) as usize).cloned() {
                Some(s) => self.pick_space(&s),
                None => return false,
            },
            _ if n < A_ROW => return false,
            _ => {
                // a row of the list: open it, or answer its card, as the last frame showed it
                let (kind, i) = ((n - A_ROW) / MAX_ROWS as u32, ((n - A_ROW) % MAX_ROWS as u32) as usize);
                let Some((id, card)) = self.page.get(i).cloned() else { return false };
                match kind {
                    0 => self.open(&id),
                    1 => self.answer(&id, card, true),
                    2 => self.answer(&id, card, false),
                    _ => self.open(&id),
                }
            }
        }
        // the stops of the open agent may have changed (Pause became Resume): keep the focus on a control that exists
        if let Some(r) = self.current() {
            self.focus = self.focus.min(self.stops(&r).len().saturating_sub(1));
        }
        true
    }

    fn step_filter(&mut self, by: i32) {
        let i = Filter::ALL.iter().position(|f| *f == self.inbox.filter()).unwrap_or(0) as i32;
        let n = Filter::ALL.len() as i32;
        self.set_filter(Filter::ALL[((i + by).rem_euclid(n)) as usize]);
    }

    /// Typed, pasted or composed text for the box that has the keyboard.
    pub fn text(&mut self, t: &str) {
        self.text_in(t);
        self.search_core();
    }

    fn text_in(&mut self, t: &str) {
        let clean: String = t.chars().filter(|c| !c.is_control()).collect();
        match self.mode {
            Mode::List if self.search_focus => {
                let q = format!("{}{clean}", self.inbox.query());
                self.inbox.set_query(&q);
                self.sel = 0;
                self.top = 0;
            }
            Mode::Agent(_) if self.focus == 0 => {
                if self.reply.chars().count() + clean.chars().count() <= MAX_REPLY {
                    self.reply.push_str(&clean);
                }
            }
            Mode::Spaces => {
                self.space_query.push_str(&clean);
                self.space_sel = 0;
            }
            Mode::Templates => {
                if let Some(f) = self.tpl_form.as_mut() {
                    let at = f.focus.min(2);
                    if f.fields[at].chars().count() + clean.chars().count() <= TPL_LIMITS[at] {
                        f.fields[at].push_str(&clean);
                    }
                    f.error = None;
                }
            }
            _ => {}
        }
    }

    /// A key; true when the pane used it. No key answers an approval card unless that card's own button has the focus ring (see the file's head).
    pub fn key(&mut self, k: UiKey) -> bool {
        let r = self.key_in(k);
        self.search_core();
        r
    }

    fn key_in(&mut self, k: UiKey) -> bool {
        match self.mode.clone() {
            Mode::List if self.search_focus => {
                match k {
                    UiKey::Backspace => {
                        let mut q = self.inbox.query().to_string();
                        q.pop();
                        self.inbox.set_query(&q);
                    }
                    UiKey::Esc => {
                        self.inbox.set_query("");
                        self.search_focus = false;
                    }
                    UiKey::Enter | UiKey::Down | UiKey::Tab => self.search_focus = false,
                    _ => {}
                }
                self.sel = 0;
                self.top = 0;
                true
            }
            Mode::List => {
                let rows = self.inbox.rows();
                match k {
                    UiKey::Down => self.sel = (self.sel + 1).min(rows.len().saturating_sub(1)),
                    UiKey::Up => self.sel = self.sel.saturating_sub(1),
                    UiKey::Right => self.step_filter(1),
                    UiKey::Left => self.step_filter(-1),
                    UiKey::Enter => match rows.get(self.sel) {
                        Some(r) => self.open(&r.id),
                        None => return false,
                    },
                    UiKey::Char('/') => self.search_focus = true,
                    UiKey::Char('w') => self.open_spaces(),
                    UiKey::Esc if !self.inbox.query().is_empty() => self.inbox.set_query(""),
                    _ => return false,
                }
                true
            }
            Mode::Agent(_) => {
                let Some(r) = self.current() else { return false };
                let stops = self.stops(&r);
                match k {
                    UiKey::Esc if self.stop_ask => self.stop_ask = false,
                    UiKey::Esc if self.hand_ask.is_some() || self.model_entry => self.hand_on_cancel(),
                    UiKey::Esc => self.mode = Mode::List,
                    UiKey::Down | UiKey::Tab => {
                        self.focus = (self.focus + 1).min(stops.len().saturating_sub(1));
                        self.focus_moved = true;
                    }
                    UiKey::Up => {
                        self.focus = self.focus.saturating_sub(1);
                        self.focus_moved = true;
                    }
                    UiKey::Backspace if self.focus == 0 => {
                        self.reply.pop();
                    }
                    UiKey::Enter if self.focus == 0 => self.send(),
                    UiKey::Enter => match stops.get(self.focus) {
                        Some((_, a)) => return self.action(self.base + a),
                        None => return false,
                    },
                    // typing belongs to the reply box while it has the keyboard
                    UiKey::Char(_) => return self.focus == 0,
                    _ => return false,
                }
                true
            }
            Mode::Templates if self.tpl_form.is_some() => {
                match k {
                    UiKey::Esc => self.tpl_form = None,
                    UiKey::Tab => {
                        if let Some(f) = self.tpl_form.as_mut() {
                            f.focus = (f.focus + 1) % 3;
                        }
                    }
                    UiKey::Backspace => {
                        if let Some(f) = self.tpl_form.as_mut() {
                            let at = f.focus.min(2);
                            f.fields[at].pop();
                        }
                    }
                    UiKey::Enter => {
                        let last = self.tpl_form.as_ref().is_some_and(|f| f.focus >= 2);
                        if last {
                            self.save_tpl_form();
                        } else if let Some(f) = self.tpl_form.as_mut() {
                            f.focus += 1;
                        }
                    }
                    _ => {}
                }
                true
            }
            Mode::Templates => {
                let n = self.templates.len().min(MAX_TEMPLATE_ROWS);
                match k {
                    UiKey::Esc if self.tpl_ask.is_some() => self.tpl_ask = None,
                    UiKey::Esc => self.mode = Mode::List,
                    UiKey::Down => self.tpl_sel = (self.tpl_sel + 1).min(n.saturating_sub(1)),
                    UiKey::Up => self.tpl_sel = self.tpl_sel.saturating_sub(1),
                    UiKey::Enter if self.tpl_ask.is_some() => self.start_asked_template(),
                    UiKey::Enter => self.ask_template(self.tpl_sel),
                    _ => {}
                }
                true
            }
            Mode::Spaces => {
                let n = self.inbox.spaces(&self.space_query).len();
                match k {
                    UiKey::Esc => self.mode = Mode::List,
                    UiKey::Down => self.space_sel = (self.space_sel + 1).min(n.saturating_sub(1)),
                    UiKey::Up => self.space_sel = self.space_sel.saturating_sub(1),
                    UiKey::Backspace => {
                        self.space_query.pop();
                        self.space_sel = 0;
                    }
                    UiKey::Enter => {
                        if let Some(s) = self.inbox.spaces(&self.space_query).get(self.space_sel).map(|s| s.session.clone()) {
                            self.pick_space(&s);
                        }
                    }
                    _ => {}
                }
                true
            }
        }
    }

    /// The wheel: positive = towards older content (the start of the list).
    pub fn wheel(&mut self, d: i32) {
        let step = |v: usize, max: usize| (v as i64 - i64::from(d)).clamp(0, max as i64) as usize;
        match self.mode {
            Mode::List => {
                self.top = step(self.top, self.inbox.rows().len().saturating_sub(1));
                // the chosen row follows the part of the list that is shown
                self.sel = self.sel.max(self.top);
            }
            Mode::Agent(_) => {
                self.atop = step(self.atop, Block::Buttons as usize);
                self.focus_moved = false;
            }
            Mode::Spaces => self.space_sel = step(self.space_sel, self.inbox.spaces(&self.space_query).len().saturating_sub(1)),
            Mode::Templates => self.tpl_sel = step(self.tpl_sel, self.templates.len().min(MAX_TEMPLATE_ROWS).saturating_sub(1)),
        }
    }

    // ------------------------------------------------------------------------------------------------------------------ drawing

    /// One line of small words (a note, a refusal, "and 3 more"), cut to the width. Returns the height used (0 when it does not fit).
    fn small(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, s: &str, err: bool) -> f32 {
        let size = m.size(TypeRole::Small);
        let lead = m.leading(size);
        if s.is_empty() || lead > r.h {
            return 0.0;
        }
        let t = fit(c, size, s, TextStyle::Regular, r.w);
        c.text(r.x, r.y, size, if err { th.err } else { th.muted }, &t, TextStyle::Regular);
        c.hit(Rect::new(r.x, r.y, r.w, lead), Hit::new(0, s, Role::Text));
        lead + m.gap(Space::Xs)
    }

    /// The refusal or the note of the last change, under the bar. Returns the height used.
    fn said_line(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> f32 {
        match (&self.error, &self.note) {
            (Some(e), _) => self.small(c, th, m, r, e, true),
            (None, Some(n)) => self.small(c, th, m, r, n, false),
            _ => 0.0,
        }
    }

    /// A text box with a button at its right; in a narrow pane the button goes under the box. Returns the height used (0: it did not fit).
    #[allow(clippy::too_many_arguments)]
    fn box_and_button(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, hint: &str, value: &str, focused: bool, box_action: u32, button: Option<(&str, u32, bool)>) -> f32 {
        let (h, gap) = (m.control_h(), m.gap(Space::Sm));
        let bw = button.map(|b| widgets::button_width(c, m, b.0).min(r.w)).unwrap_or(0.0);
        let side = button.is_some() && r.w - bw - gap >= m.em(EM_BOX);
        let total = if button.is_some() && !side { 2.0 * h + m.gap(Space::Xs) } else { h };
        if total > r.h {
            return 0.0;
        }
        let fw = if side { r.w - bw - gap } else { r.w };
        widgets::field(c, th, m, Rect::new(r.x, r.y, fw, h), hint, value, focused, self.base + box_action);
        if let Some((label, a, ring)) = button {
            let br = if side { Rect::new(r.x + fw + gap, r.y, bw, h) } else { Rect::new(r.x, r.y + h + m.gap(Space::Xs), bw, h) };
            widgets::button(c, th, m, br, label, self.base + a, false);
            if ring {
                c.outline(br, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
            }
        }
        total + m.gap(Space::Sm)
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.page.clear();
        self.space_page.clear();
        if area.w < m.min_target() || area.h < m.min_target() {
            return;
        }
        if self.unavailable {
            self.small(c, th, m, area, &WorkError::Unavailable.words(), false);
            return;
        }
        match self.mode.clone() {
            Mode::List => self.draw_list(c, th, m, area),
            Mode::Agent(id) => match self.inbox.get(&id).cloned() {
                Some(r) => self.draw_agent(c, th, m, area, &r),
                None => self.draw_list(c, th, m, area),
            },
            Mode::Spaces => self.draw_spaces(c, th, m, area),
            Mode::Templates => self.draw_templates(c, th, m, area),
        }
    }

    /// The filter bar: a chip per filter with its count; in a pane too narrow for them in two rows, ONE chip that steps to the next filter.
    fn draw_filters(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> f32 {
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let size = m.size(TypeRole::Label);
        let texts: Vec<String> = Filter::ALL.iter().map(|f| self.inbox.chip(*f)).collect();
        let widths: Vec<f32> = texts.iter().map(|t| c.measure(size, t, TextStyle::Regular) + 2.0 * m.gap(Space::Lg)).collect();
        // where each chip goes when they wrap
        let (mut x, mut row) = (0.0, 0usize);
        let mut at = Vec::new();
        for w in &widths {
            if x > 0.0 && x + w > r.w {
                x = 0.0;
                row += 1;
            }
            at.push((x, row));
            x += w + gap;
        }
        if row >= 2 || widths.iter().any(|w| *w > r.w) {
            let f = self.inbox.filter();
            let text = format!("{} \u{203a}", self.inbox.chip(f));
            cards::chip(c, th, m, (r.x, r.y), r.w, &text, true, self.base + A_CYCLE);
            return h + m.gap(Space::Sm);
        }
        for (i, ((x, row), t)) in at.iter().zip(texts.iter()).enumerate() {
            cards::chip(c, th, m, (r.x + x, r.y + *row as f32 * (h + gap)), r.w - x, t, Filter::ALL[i] == self.inbox.filter(), self.base + A_FILTER + i as u32);
        }
        (row as f32 + 1.0) * (h + gap) - gap + m.gap(Space::Sm)
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let bottom = area.bottom();
        let mut y = area.y;
        y += self.draw_filters(c, th, m, Rect::new(area.x, y, area.w, bottom - y));
        let query = self.inbox.query().to_string();
        y += self.box_and_button(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), "Search agents", &query, self.search_focus, A_SEARCH, Some(("Workspaces", A_SPACES, false)));
        if bottom - y >= DIGEST_ROOM * m.control_h() {
            let d = self.inbox.digest();
            y += self.small(c, th, m, Rect::new(area.x, y, area.w, bottom - y), &d, false);
        }
        y += self.said_line(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)));
        let rows = self.inbox.rows();
        if rows.is_empty() {
            let words = if !query.trim().is_empty() {
                format!("No agent matches \"{}\".", query.trim())
            } else if self.inbox.filter() == Filter::Waiting {
                "No agent waits for you.".to_string()
            } else {
                "No agent here.".to_string()
            };
            self.small(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), &words, false);
            return;
        }
        self.sel = self.sel.min(rows.len() - 1);
        self.top = self.top.min(rows.len() - 1).min(self.sel);
        let more_h = m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs);
        let pad = m.gap(Space::Md);
        let inner = (area.w - 2.0 * pad).max(0.0);
        // measure the rows from the first one shown until the pane is full; if the chosen row is not among them, start one row later
        let now = self.inbox.now();
        let mut lays: Vec<RowLay>;
        loop {
            lays = Vec::new();
            let mut used = 0.0;
            for r in rows.iter().skip(self.top).take(MAX_ROWS) {
                let l = RowLay::measure(c, m, r, now, inner);
                let rest = rows.len() - self.top - lays.len() - 1;
                let keep = if rest > 0 || self.top > 0 { more_h } else { 0.0 };
                if y + used + l.h + keep > bottom {
                    // the first row is taller than what is left (a phone with text three times as large): its name alone, so it can be opened
                    let small_row = RowLay::name_only(c, m, r, inner);
                    if lays.is_empty() && y + small_row.h + keep <= bottom {
                        lays.push(small_row);
                    }
                    break;
                }
                used += l.h;
                lays.push(l);
            }
            if self.sel >= self.top + lays.len().max(1) && self.top < self.sel {
                self.top += 1;
            } else {
                break;
            }
        }
        let total: f32 = lays.iter().map(|l| l.h).sum();
        if !lays.is_empty() {
            widgets::surface(c, th, m, Rect::new(area.x, y, area.w, total), th.card, Radius::Md, false);
        }
        let mut ry = y;
        for (i, l) in lays.iter().enumerate() {
            let r = &rows[self.top + i];
            if i > 0 {
                c.rect(Rect::new(area.x + pad, ry, inner, m.line(Line::Hair)), th.border);
            }
            l.draw(c, th, m, Rect::new(area.x, ry, area.w, l.h), r, self.base, i as u32, self.top + i == self.sel, self.inbox.pinned(&r.id));
            self.page.push((r.id.clone(), r.card.as_ref().map(|c| c.0.clone())));
            ry += l.h;
        }
        let (above, below) = (self.top, rows.len() - self.top - lays.len());
        let words = match (above, below) {
            (0, 0) => String::new(),
            (0, b) => format!("and {b} more below"),
            (a, 0) => format!("{a} more above"),
            (a, b) => format!("{a} more above, {b} more below"),
        };
        self.small(c, th, m, Rect::new(area.x, ry + m.gap(Space::Xxs), area.w, (bottom - ry - m.gap(Space::Xxs)).max(0.0)), &words, false);
    }

    fn draw_agent(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, r: &AgentRun) {
        let (label, small) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        let (lead, slead) = (m.leading(label), m.leading(small));
        let (h, gap) = (m.control_h(), m.gap(Space::Sm));
        let stops = self.stops(r);
        self.focus = self.focus.min(stops.len() - 1);
        // the action of the control that has the keyboard: its button gets the ring
        let focus_action = stops.get(self.focus).map(|s| s.1);
        let ring = |a: u32| focus_action == Some(a);
        // measure every block
        let back_w = widgets::button_width(c, m, "Back").min(area.w);
        let title_side = area.w - back_w - gap >= m.em(EM_BOX);
        let title_w = if title_side { area.w - back_w - gap } else { area.w };
        let title = lines(c, label, TextStyle::Bold, &r.name(), title_w, if title_side { 1 } else { TITLE_LINES });
        let head_h = if title_side { h } else { h + m.gap(Space::Xs) + title.len() as f32 * lead } + gap;
        let strip = lines(c, small, TextStyle::Regular, &r.strip(self.inbox.now()), area.w, SUB_LINES);
        let rail_h = if r.fraction().is_some() && !r.over() { m.gap(Space::Xs) + m.gap(Space::Sm) } else { 0.0 };
        let said = usize::from(self.error.is_some() || self.note.is_some()) as f32 * (slead + m.gap(Space::Xs));
        let strip_h = strip.len() as f32 * slead + rail_h + said + gap;
        let card: Option<(Vec<String>, Vec<Rect>, f32)> = (r.wait() == Wait::Approval).then(|| {
            // the whole request, however many lines it takes: the block is drawn whole or not at all, so Allow is never beside half a request
            let words = whole(c, small, TextStyle::Bold, &format!("Asks to: {}", r.card.as_ref().map(|c| c.1.as_str()).unwrap_or("")), area.w);
            let (rects, fh) = flow(c, m, &["Deny", "Allow"], area.w);
            (words, rects, fh)
        });
        let card_h = card.as_ref().map(|(w, _, fh)| w.len() as f32 * slead + m.gap(Space::Xs) + fh + gap).unwrap_or(0.0);
        let send_w = widgets::button_width(c, m, if self.model_entry { "Hand on" } else { "Send" }).min(area.w);
        let reply_h = if area.w - send_w - gap >= m.em(EM_BOX) { h } else { 2.0 * h + m.gap(Space::Xs) } + gap;
        let tools = self.tools(r);
        let tool_labels: Vec<&str> = tools.iter().map(|t| t.0).collect();
        let ask = if self.stop_ask {
            lines(c, small, TextStyle::Bold, &format!("Stop {}? It keeps what it did and you can resume it.", r.name()), area.w, SUB_LINES)
        } else if let Some(model) = &self.hand_ask {
            lines(c, small, TextStyle::Bold, &format!("Hand {} to {model}? Its goal and the changes in its working copy move with it; its conversation does not.", r.name()), area.w, SUB_LINES)
        } else {
            vec![]
        };
        let (tool_rects, tool_fh) = flow(c, m, &tool_labels, area.w);
        let tools_h = ask.len() as f32 * slead + tool_fh;
        // the conversation: its lines wrapped; all the room that is left when the controls can be pinned, else its last few lines as a block
        let mut talk: Vec<(String, bool)> = Vec::new();
        for t in &self.talk {
            let who = match t.who.as_str() {
                "you" => "You",
                "agent" => "Agent",
                "tool" => "Tool",
                _ => "Note",
            };
            for (i, l) in wrap(c, small, TextStyle::Regular, &format!("{who}: {}", t.text), area.w).into_iter().enumerate() {
                talk.push((fit(c, small, &l, TextStyle::Regular, area.w), i == 0 && t.who == "you"));
            }
        }
        let fixed = head_h + strip_h + card_h + reply_h + tools_h;
        let roomy = fixed + TALK_LINES_SMALL as f32 * slead + gap <= area.h;
        let talk_lines = if roomy { (((area.h - fixed - gap) / slead).floor().max(0.0) as usize).min(talk.len()) } else { TALK_LINES_SMALL.min(talk.len()) };
        let talk_h = if roomy { area.h - fixed } else if talk_lines > 0 { talk_lines as f32 * slead + gap } else { 0.0 };
        let blocks = [(Block::Header, head_h), (Block::Strip, strip_h), (Block::Talk, talk_h), (Block::Card, card_h), (Block::Reply, reply_h), (Block::Buttons, tools_h)];
        // a small pane: start at the block the wheel chose, or bring the block of the focused control in
        let fits_from = |from: usize, want: usize| {
            let mut used = 0.0;
            for (i, b) in blocks.iter().enumerate().skip(from) {
                used += b.1;
                if used > area.h + 0.5 {
                    return false;
                }
                if i == want {
                    return true;
                }
            }
            false
        };
        if roomy {
            self.atop = 0;
        } else {
            self.atop = self.atop.min(blocks.len() - 1);
            if self.focus_moved {
                let want = match focus_action {
                    Some(A_REPLY_BOX) | Some(A_SEND) => Block::Reply,
                    Some(A_ALLOW) | Some(A_DENY) => Block::Card,
                    Some(A_BACK) => Block::Header,
                    _ => Block::Buttons,
                } as usize;
                self.atop = self.atop.min(want);
                while self.atop < want && !fits_from(self.atop, want) {
                    self.atop += 1;
                }
            }
        }
        self.focus_moved = false;
        let mut y = area.y;
        for (b, bh) in blocks.iter().skip(self.atop) {
            if *bh <= 0.0 {
                continue;
            }
            if y + bh > area.bottom() + 0.5 {
                break;
            }
            match b {
                Block::Header => {
                    let br = widgets::button(c, th, m, Rect::new(area.x, y, back_w, h), "Back", self.base + A_BACK, false);
                    if ring(A_BACK) {
                        c.outline(br, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
                    }
                    let (tx, mut ty) = if title_side { (area.x + back_w + gap, y + ((h - lead) / 2.0).max(0.0)) } else { (area.x, y + h + m.gap(Space::Xs)) };
                    for l in &title {
                        c.text(tx, ty, label, th.text, l, TextStyle::Bold);
                        ty += lead;
                    }
                }
                Block::Strip => {
                    let mut ty = y;
                    for l in &strip {
                        c.text(area.x, ty, small, th.muted, l, TextStyle::Regular);
                        ty += slead;
                    }
                    c.hit(Rect::new(area.x, y, area.w, (ty - y).max(slead)), Hit::new(0, "Progress", Role::Text).with_value(r.strip(self.inbox.now())));
                    if rail_h > 0.0 {
                        rail(c, th, Rect::new(area.x, ty + m.gap(Space::Xs), area.w, m.gap(Space::Sm)), r.fraction().unwrap_or(0.0));
                        ty += rail_h;
                    }
                    self.said_line(c, th, m, Rect::new(area.x, ty, area.w, slead + m.gap(Space::Xs)));
                }
                Block::Talk => {
                    let mut ty = y;
                    for (l, mine) in talk.iter().skip(talk.len() - talk_lines) {
                        c.text(area.x, ty, small, if *mine { th.accent } else { th.text }, l, TextStyle::Regular);
                        ty += slead;
                    }
                    if talk_lines > 0 {
                        c.hit(Rect::new(area.x, y, area.w, talk_lines as f32 * slead), Hit::new(0, "Conversation", Role::Text));
                    }
                }
                Block::Card => {
                    if let Some((words, rects, _)) = &card {
                        let mut ty = y;
                        for l in words {
                            c.text(area.x, ty, small, th.amber, l, TextStyle::Bold);
                            ty += slead;
                        }
                        ty += m.gap(Space::Xs);
                        // neither button is the "default": both are drawn the same, and the keyboard's ring is shown only when it was walked there
                        for (rr, (name, a)) in rects.iter().zip([("Deny", A_DENY), ("Allow", A_ALLOW)]) {
                            let br = widgets::button(c, th, m, Rect::new(area.x + rr.x, ty + rr.y, rr.w, rr.h), name, self.base + a, false);
                            if ring(a) {
                                c.outline(br, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
                            }
                        }
                    }
                }
                Block::Reply => {
                    self.box_and_button(c, th, m, Rect::new(area.x, y, area.w, *bh), if self.model_entry { "Which model should take this run?" } else { "Reply to this agent" }, &self.reply.clone(), self.focus == 0, A_REPLY_BOX, Some((if self.model_entry { "Hand on" } else { "Send" }, A_SEND, ring(A_SEND))));
                }
                Block::Buttons => {
                    let mut ty = y;
                    for l in &ask {
                        c.text(area.x, ty, small, th.amber, l, TextStyle::Bold);
                        ty += slead;
                    }
                    for (rr, (name, a)) in tool_rects.iter().zip(tools.iter()) {
                        let spec = ButtonSpec { danger: *a == A_YES, ..ButtonSpec::new(name, self.base + a, false) };
                        let br = widgets::button_with(c, th, m, Rect::new(area.x + rr.x, ty + rr.y, rr.w, rr.h), &spec);
                        if ring(*a) {
                            c.outline(br, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
                        }
                    }
                }
            }
            y += bh;
        }
        // nothing fitted (a request longer than the pane at this text size): the way back and why, never an empty pane
        if y == area.y {
            widgets::button(c, th, m, Rect::new(area.x, area.y, back_w, h), "Back", self.base + A_BACK, false);
            self.small(c, th, m, Rect::new(area.x, area.y + h + m.gap(Space::Xs), area.w, (area.h - h - m.gap(Space::Xs)).max(0.0)), "This part is taller than the pane: use the wheel, or make the pane larger.", false);
        }
    }

    /// F-IDE-141: the saved starts as a list; a press asks the question of the core (nothing starts), the Yes starts it.
    fn draw_templates(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let bottom = area.bottom();
        let (h, gap) = (m.control_h(), m.gap(Space::Sm));
        let mut y = area.y;
        if let Some(form) = self.tpl_form.clone() {
            // F-IDE-141a: the form that adds a start
            self.small(c, th, m, Rect::new(area.x, y, area.w, h), "Add a start: workspace, title and what the agent is to do", false);
            y += m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs);
            for (i, hint) in ["Workspace", "Title", "Goal (one line)"].iter().enumerate() {
                let r = Rect::new(area.x, y, area.w, h);
                if r.bottom() > bottom {
                    break;
                }
                widgets::field(c, th, m, r, hint, &form.fields[i], form.focus == i, self.base + A_TPL_FIELD + i as u32);
                y += h + m.gap(Space::Xs);
            }
            if let Some(e) = &form.error {
                y += self.small(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), e, true);
            }
            let (cw, sw) = (widgets::button_width(c, m, "Cancel").min(area.w), widgets::button_width(c, m, "Save").min(area.w));
            if y + h <= bottom {
                widgets::button(c, th, m, Rect::new(area.x, y, cw, h), "Cancel", self.base + A_TPL_CANCEL, false);
                widgets::button(c, th, m, Rect::new(area.x + cw + gap, y, sw, h), "Save", self.base + A_TPL_SAVE, true);
            }
            return;
        }
        let back_w = widgets::button_width(c, m, "Back").min(area.w);
        widgets::button(c, th, m, Rect::new(area.x, y, back_w, h), "Back", self.base + A_BACK, false);
        let add_w = widgets::button_width(c, m, "Add a start").min((area.w - back_w - gap).max(0.0));
        if add_w > 0.0 {
            widgets::button(c, th, m, Rect::new(area.x + back_w + gap, y, add_w, h), "Add a start", self.base + A_TPL_ADD, false);
        }
        y += h + gap;
        if let Some(note) = self.tpl_note.clone() {
            y += self.small(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), &note, false);
        }
        if let Some((_, q)) = self.tpl_ask.clone() {
            let size = m.size(TypeRole::Label);
            for line in wrap(c, size, TextStyle::Regular, &q, area.w).into_iter().take(4) {
                if y + m.leading(size) > bottom {
                    break;
                }
                c.text(area.x, y, size, th.amber, &line, TextStyle::Regular);
                y += m.leading(size);
            }
            y += m.gap(Space::Xs);
            let (no_w, yes_w) = (widgets::button_width(c, m, "No").min(area.w), widgets::button_width(c, m, "Yes").min(area.w));
            if y + h <= bottom {
                widgets::button(c, th, m, Rect::new(area.x, y, no_w, h), "No", self.base + A_NO, false);
                widgets::button(c, th, m, Rect::new(area.x + no_w + gap, y, yes_w, h), "Yes", self.base + A_YES, true);
                y += h + gap;
            }
        }
        if self.templates.is_empty() {
            if self.tpl_note.is_none() {
                self.small(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), "No saved start yet: press Add a start.", false);
            }
            return;
        }
        self.tpl_sel = self.tpl_sel.min(self.templates.len().min(MAX_TEMPLATE_ROWS) - 1);
        let sel = self.tpl_sel;
        let all: Vec<StartTemplate> = self.templates.iter().take(MAX_TEMPLATE_ROWS).cloned().collect();
        let group_of = |n: usize| Group::new("Start templates", all.iter().take(n).enumerate().map(|(i, t)| Row::new(&t.title, Some(&format!("{} · {}", t.workspace, t.goal.lines().next().unwrap_or(""))), Control::Chevron, self.base + A_TPL + i as u32).focused(i == sel)).collect());
        let mut n = all.len();
        while n > 0 && y + settingrows::group_height(c, th, m, area.w, &group_of(n)) > bottom {
            n -= 1;
        }
        if n > 0 {
            settingrows::group(c, th, m, Rect::new(area.x, y, area.w, 0.0), &group_of(n));
        }
    }

    fn draw_spaces(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let bottom = area.bottom();
        let (h, gap) = (m.control_h(), m.gap(Space::Sm));
        let mut y = area.y;
        // Back, then the box (beside it when there is room)
        let back_w = widgets::button_width(c, m, "Back").min(area.w);
        widgets::button(c, th, m, Rect::new(area.x, y, back_w, h), "Back", self.base + A_BACK, false);
        let side = area.w - back_w - gap >= m.em(EM_BOX);
        let fr = if side { Rect::new(area.x + back_w + gap, y, area.w - back_w - gap, h) } else { Rect::new(area.x, y + h + m.gap(Space::Xs), area.w, h) };
        if fr.bottom() <= bottom {
            widgets::field(c, th, m, fr, "Switch workspace: type a name", &self.space_query, true, self.base + A_SPACE_BOX);
        }
        y = fr.bottom() + gap;
        // F-IDE-141: the saved starts are one press away
        let tw = widgets::button_width(c, m, "Start templates").min(area.w);
        if y + h <= bottom {
            widgets::button(c, th, m, Rect::new(area.x, y, tw, h), "Start templates", self.base + A_TEMPLATES, false);
            y += h + gap;
        }
        let all = self.inbox.spaces(&self.space_query);
        if all.is_empty() {
            self.small(c, th, m, Rect::new(area.x, y, area.w, (bottom - y).max(0.0)), "No workspace matches.", false);
            return;
        }
        self.space_sel = self.space_sel.min(all.len() - 1);
        let more_h = m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs);
        // as many rows as fit, starting where the chosen one is among them
        let group_of = |from: usize, n: usize, sel: usize, base: u32| {
            Group::new("Workspaces", all.iter().enumerate().skip(from).take(n).map(|(i, s)| Row::new(&s.session, Some(&s.line()), Control::Chevron, base + A_SPACE + (i - from) as u32).focused(i == sel)).collect())
        };
        let mut from = 0;
        let mut n;
        loop {
            n = (all.len() - from).min(MAX_SPACES);
            while n > 0 && y + settingrows::group_height(c, th, m, area.w, &group_of(from, n, self.space_sel, self.base)) + if from + n < all.len() || from > 0 { more_h } else { 0.0 } > bottom {
                n -= 1;
            }
            if self.space_sel >= from + n.max(1) && from < self.space_sel {
                from += 1;
            } else {
                break;
            }
        }
        if n == 0 {
            return;
        }
        let g = group_of(from, n, self.space_sel, self.base);
        let used = settingrows::group(c, th, m, Rect::new(area.x, y, area.w, 0.0), &g);
        self.space_page = all.iter().skip(from).take(n).map(|s| s.session.clone()).collect();
        let rest = all.len() - from - n;
        if rest > 0 || from > 0 {
            let words = format!("and {} more: type to narrow", rest + from);
            self.small(c, th, m, Rect::new(area.x, y + used - m.gap(Space::Md) + m.gap(Space::Xxs), area.w, more_h), &words, false);
        }
    }
}

/// A thin progress rail: the share that is done in the accent colour.
fn rail(c: &mut dyn Canvas, th: &Theme, r: Rect, fraction: f32) {
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    c.rrect(r, r.h / 2.0, th.border);
    if f > 0.0 {
        c.rrect(Rect::new(r.x, r.y, (r.w * f).max(r.h.min(r.w)), r.h), r.h / 2.0, th.accent);
    }
}

/// One row of the list, measured: its words, its buttons and its height.
struct RowLay {
    title: Vec<String>,
    sub: Vec<String>,
    /// The height of the part that opens the agent (the words and the rail).
    main_h: f32,
    rail: bool,
    /// The request of the approval card, in full when Allow is offered here.
    card: Vec<String>,
    buttons: Vec<(&'static str, u32, Rect)>,
    h: f32,
}

impl RowLay {
    fn measure(c: &mut dyn Canvas, m: &Metrics, r: &AgentRun, now: i64, inner: f32) -> RowLay {
        let (label, small) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        let chev = c.measure(label, "\u{203a}", TextStyle::Bold) + m.gap(Space::Sm);
        let left = (inner - chev).max(0.0);
        let title = lines(c, label, TextStyle::Bold, &r.name(), left, TITLE_LINES);
        // a run with an approval card says its request in full under the strip, so the strip does not say it a second time
        let strip = if r.wait() == Wait::Approval { AgentRun { waits_for: String::new(), ..r.clone() }.strip(now) } else { r.strip(now) };
        let sub = lines(c, small, TextStyle::Regular, &strip, left, SUB_LINES);
        let rail = r.fraction().is_some() && !r.over();
        let text_h = title.len() as f32 * m.leading(label) + sub.len() as f32 * m.leading(small) + if rail { m.gap(Space::Xs) + m.gap(Space::Xs) } else { 0.0 };
        let main_h = (text_h + 2.0 * m.gap(Space::Sm)).max(m.min_target() + m.gap(Space::Sm));
        let request = match (r.wait(), &r.card) {
            (Wait::Approval, Some(card)) => whole(c, small, TextStyle::Bold, &format!("Asks to: {}", card.1), inner),
            _ => vec![],
        };
        // Allow and Deny are in the row only when the person can read the whole request there
        let readable = request.len() <= CARD_LINES;
        let card: Vec<String> = if readable { request } else { lines(c, small, TextStyle::Bold, "Asks for an approval: open it to read the whole request.", inner, SUB_LINES) };
        let names: Vec<(&'static str, u32)> = match r.wait() {
            Wait::Approval if !readable => vec![("Reply", A_ROW_REPLY)],
            Wait::Approval => vec![("Deny", A_ROW_DENY), ("Allow", A_ROW_ALLOW), ("Reply", A_ROW_REPLY)],
            Wait::Question | Wait::Blocked => vec![("Reply", A_ROW_REPLY)],
            Wait::Nothing => vec![],
        };
        let labels: Vec<&str> = names.iter().map(|n| n.0).collect();
        let (rects, fh) = flow(c, m, &labels, inner);
        let buttons: Vec<(&'static str, u32, Rect)> = names.into_iter().zip(rects).map(|((n, a), rr)| (n, a, rr)).collect();
        let h = main_h + card.len() as f32 * m.leading(small) + if buttons.is_empty() { 0.0 } else { fh + m.gap(Space::Sm) };
        RowLay { title, sub, main_h, rail, card, buttons, h }
    }

    /// The row as its name alone on one line (what is drawn when the whole row does not fit): it opens the agent, where everything else is.
    fn name_only(c: &mut dyn Canvas, m: &Metrics, r: &AgentRun, inner: f32) -> RowLay {
        let label = m.size(TypeRole::Label);
        let chev = c.measure(label, "\u{203a}", TextStyle::Bold) + m.gap(Space::Sm);
        let title = lines(c, label, TextStyle::Bold, &r.name(), (inner - chev).max(0.0), 1);
        let main_h = (m.leading(label) + 2.0 * m.gap(Space::Sm)).max(m.min_target() + m.gap(Space::Sm));
        RowLay { title, sub: vec![], main_h, rail: false, card: vec![], buttons: vec![], h: main_h }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, run: &AgentRun, base: u32, i: u32, selected: bool, pinned: bool) {
        let (label, small) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let main = Rect::new(r.x, r.y, r.w, self.main_h);
        let text_h = self.title.len() as f32 * m.leading(label) + self.sub.len() as f32 * m.leading(small) + if self.rail { m.gap(Space::Xs) + m.gap(Space::Xs) } else { 0.0 };
        let mut ty = main.y + ((self.main_h - text_h) / 2.0).max(0.0);
        for t in &self.title {
            c.text(r.x + pad, ty, label, th.text, t, TextStyle::Bold);
            ty += m.leading(label);
        }
        // what waits for the person is said in amber, a failure in the error colour, the rest in grey
        let ink = match run.bucket() {
            Bucket::Waiting => th.amber,
            Bucket::Failed => th.err,
            _ => th.muted,
        };
        for t in &self.sub {
            c.text(r.x + pad, ty, small, ink, t, TextStyle::Regular);
            ty += m.leading(small);
        }
        if self.rail {
            let cw = c.measure(label, "\u{203a}", TextStyle::Bold) + m.gap(Space::Sm);
            rail(c, th, Rect::new(r.x + pad, ty + m.gap(Space::Xs), (r.w - 2.0 * pad - cw).max(0.0), m.gap(Space::Xs)), run.fraction().unwrap_or(0.0));
        }
        let cw = c.measure(label, "\u{203a}", TextStyle::Bold);
        c.text(r.x + r.w - pad - cw, main.y + (self.main_h - label) / 2.0, label, th.muted, "\u{203a}", TextStyle::Bold);
        widgets::state_layer(c, th, m, main, 0.0, base + A_ROW + i, th.text, false);
        if selected {
            c.outline(main, 0.0, m.tokens.focus_width(), th.accent);
        }
        let state = if selected { Hit::SELECTED } else { 0 };
        c.hit(main, Hit::new(base + A_ROW + i, run.name(), Role::ListItem).with_state(state).with_value(if pinned { format!("pinned, {}", run.word()) } else { run.word() }));
        let mut by = main.bottom();
        for l in &self.card {
            c.text(r.x + pad, by, small, th.amber, l, TextStyle::Bold);
            by += m.leading(small);
        }
        for (name, a, rr) in &self.buttons {
            widgets::button(c, th, m, Rect::new(r.x + pad + rr.x, by + rr.y, rr.w, rr.h), name, base + a + i, false);
        }
    }
}
