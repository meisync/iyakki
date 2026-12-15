//! `WorkView`: the Work pane of the AI IDE (F-SDK-9995, slice 7 of the Fleet work design, docs/development/FLEET-WORK-DESIGN.md section 7.3): the
//! person's work items by state (the cards that wait for them first), the plans that wait for a yes, what each item needs (the DAG as layers), the
//! cost, and the computers with the slots their leases hold. A selected item can be cancelled (asks first), paused or resumed and, when it failed,
//! retried; a proposed plan can be accepted (asks first) or rejected. It reaches the core only through [`WorkPort`]; `MemWork` wraps the real work
//! model, so an app test runs the master's own rules.
//!
//! A card is answered on the computer that raised it (the model has no "the master approves"), so the pane shows the card's one line and where it
//! waits, and draws no Approve button.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   work.tick()                          (reads the core every few ticks)
//! event(Action): if work.owns(a) { work.action(a) }   event(Key): work.key(k)
//! view:          work.draw(c, th, &metrics, area)
//! ```
//! HOW TO REMOVE: see `work.rs`.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets::{self, ButtonSpec};
use crate::work::{WorkError, WorkHostRow, WorkItemRow, WorkPlanRow, WorkPort};

const A_YES: u32 = 0;
const A_NO: u32 = 1;
const A_CANCEL: u32 = 2;
const A_PAUSE: u32 = 3;
const A_RETRY: u32 = 4;
/// Plan `i`: accept `A_PLAN + 2 i`, reject `A_PLAN + 2 i + 1`.
const A_PLAN: u32 = 5;
pub const MAX_PLANS: usize = 4;
const A_ITEM: u32 = A_PLAN + 2 * MAX_PLANS as u32;
pub const MAX_ITEMS: usize = 64;
/// How many action numbers the pane uses, from the base the app gave it.
pub const WORK_ACTIONS: u32 = A_ITEM + MAX_ITEMS as u32;
/// The core is read on the first tick and then every this many ticks.
pub const REFRESH_TICKS: u32 = 5;

/// What the person has been asked and has not answered.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Cancel(String),
    Accept(String, String, u32),
    Reject(String, String),
}

impl Ask {
    fn words(&self) -> String {
        match self {
            Ask::Cancel(id) => format!("Cancel {id}? Whatever needs it is cancelled with it."),
            Ask::Accept(_, title, n) => format!("Accept plan \"{title}\"? Its {n} item(s) are queued and may run on any computer that fits."),
            Ask::Reject(_, title) => format!("Reject plan \"{title}\"? Nothing of it will run."),
        }
    }
}

pub struct WorkView {
    port: Box<dyn WorkPort>,
    base: u32,
    ticks: u32,
    loaded: bool,
    off: bool,
    items: Vec<WorkItemRow>,
    plans: Vec<WorkPlanRow>,
    hosts: Vec<WorkHostRow>,
    selected: Option<String>,
    asking: Option<Ask>,
    error: Option<String>,
    note: Option<String>,
}

fn group_rank(state: &str) -> u8 {
    match state {
        "needs_approval" => 0,
        "running" | "leased" => 1,
        "queued" => 2,
        "blocked" => 3,
        _ => 4,
    }
}

const GROUPS: [&str; 5] = ["Waiting for you", "Running", "Queued", "Blocked", "Finished"];

fn is_final(state: &str) -> bool {
    matches!(state, "succeeded" | "failed" | "cancelled" | "expired" | "poisoned")
}

impl WorkView {
    pub fn new(port: Box<dyn WorkPort>, base: u32) -> WorkView {
        WorkView { port, base, ticks: 0, loaded: false, off: false, items: vec![], plans: vec![], hosts: vec![], selected: None, asking: None, error: None, note: None }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + WORK_ACTIONS
    }

    /// Read the core now and then.
    pub fn tick(&mut self) {
        let due = !self.loaded || self.ticks >= REFRESH_TICKS;
        self.ticks = if due { 0 } else { self.ticks + 1 };
        if due {
            self.refresh();
        }
    }

    /// Read the core now. A core with no ledger is remembered (the pane says so once); any other refusal is a sentence.
    pub fn refresh(&mut self) {
        self.loaded = true;
        self.ticks = 0;
        match self.port.items() {
            Ok(mut v) => {
                self.off = false;
                v.sort_by_key(|i| group_rank(&i.state));
                self.items = v;
            }
            Err(WorkError::Unavailable) => {
                self.off = true;
                self.items.clear();
                self.plans.clear();
                self.hosts.clear();
                return;
            }
            Err(e) => self.error = Some(e.words()),
        }
        self.plans = self.port.plans().unwrap_or_default().into_iter().filter(|p| p.proposed).take(MAX_PLANS).collect();
        self.hosts = self.port.hosts().unwrap_or_default();
        if self.selected.as_ref().is_none_or(|s| !self.items.iter().any(|i| &i.id == s)) {
            self.selected = self.items.first().map(|i| i.id.clone());
        }
    }

    /// The items in the order they are drawn: waiting for you, running, queued, blocked, finished.
    pub fn items(&self) -> &[WorkItemRow] {
        &self.items
    }

    pub fn hosts(&self) -> &[WorkHostRow] {
        &self.hosts
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn select(&mut self, id: &str) {
        if self.items.iter().any(|i| i.id == id) {
            self.selected = Some(id.to_string());
            self.asking = None;
        }
    }

    /// The question open now (empty when none).
    pub fn asking(&self) -> Option<String> {
        self.asking.as_ref().map(Ask::words)
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// `1 running, 1 queued, 1 waiting for you, 1 blocked, 0.12 spent` (finished work is not counted; empty when there is none).
    pub fn summary(&self) -> String {
        let n = |f: &dyn Fn(&str) -> bool| self.items.iter().filter(|i| f(&i.state)).count();
        let mut parts = vec![];
        for (c, w) in [(n(&|s| matches!(s, "running" | "leased")), "running"), (n(&|s| s == "queued"), "queued"), (n(&|s| s == "needs_approval"), "waiting for you"), (n(&|s| s == "blocked"), "blocked"), (n(&|s| s == "failed"), "failed")] {
            if c > 0 {
                parts.push(format!("{c} {w}"));
            }
        }
        let cost: u64 = self.items.iter().map(|i| i.cost_cents).sum();
        if cost > 0 {
            parts.push(format!("{}.{:02} spent", cost / 100, cost % 100));
        }
        parts.join(", ")
    }

    /// The DAG as layers: each item with its depth (0: needs nothing that is in the list; one more than the deepest thing it needs).
    pub fn dag(&self) -> Vec<(String, usize)> {
        fn depth(id: &str, items: &[WorkItemRow], seen: &mut Vec<String>) -> usize {
            if seen.iter().any(|s| s == id) {
                return 0; // a cycle is the model's to refuse; never loop here
            }
            let Some(i) = items.iter().find(|i| i.id == id) else { return 0 };
            seen.push(id.to_string());
            let d = i.needs.iter().filter(|n| items.iter().any(|x| &x.id == *n)).map(|n| 1 + depth(n, items, seen)).max().unwrap_or(0);
            seen.pop();
            d
        }
        self.items.iter().map(|i| (i.id.clone(), depth(&i.id, &self.items, &mut vec![]))).collect()
    }

    fn chosen(&self) -> Option<&WorkItemRow> {
        self.selected.as_ref().and_then(|s| self.items.iter().find(|i| &i.id == s))
    }

    fn clear(&mut self) {
        self.error = None;
        self.note = None;
    }

    fn done(&mut self, r: Result<String, WorkError>) {
        match r {
            Ok(w) => self.note = Some(w),
            Err(e) => self.error = Some(e.words()),
        }
        self.refresh();
    }

    fn ask_cancel(&mut self) -> bool {
        match self.chosen().filter(|i| !is_final(&i.state)).map(|i| i.id.clone()) {
            Some(id) => {
                self.clear();
                self.asking = Some(Ask::Cancel(id));
                true
            }
            None => false,
        }
    }

    fn toggle_pause(&mut self) -> bool {
        let Some((id, paused)) = self.chosen().filter(|i| !is_final(&i.state)).map(|i| (i.id.clone(), i.paused)) else { return false };
        self.clear();
        let r = self.port.pause(&id, !paused);
        self.done(r);
        true
    }

    fn retry(&mut self) -> bool {
        let Some(id) = self.chosen().map(|i| i.id.clone()) else { return false };
        self.clear();
        let r = self.port.retry(&id);
        self.done(r);
        true
    }

    fn answer(&mut self, yes: bool) -> bool {
        let Some(ask) = self.asking.take() else { return false };
        if yes {
            self.clear();
            let r = match &ask {
                Ask::Cancel(id) => self.port.cancel(id),
                Ask::Accept(id, _, _) => self.port.plan_accept(id),
                Ask::Reject(id, _) => self.port.plan_reject(id),
            };
            self.done(r);
        }
        true
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_YES => self.answer(true),
            A_NO => self.answer(false),
            A_CANCEL => self.ask_cancel(),
            A_PAUSE => self.toggle_pause(),
            A_RETRY => self.retry(),
            n if n >= A_ITEM => match self.items.get((n - A_ITEM) as usize).map(|i| i.id.clone()) {
                Some(id) => {
                    self.selected = Some(id);
                    self.asking = None;
                    true
                }
                None => false,
            },
            n => {
                let (i, reject) = (((n - A_PLAN) / 2) as usize, (n - A_PLAN) % 2 == 1);
                let Some(p) = self.plans.get(i).cloned() else { return false };
                self.clear();
                self.asking = Some(if reject { Ask::Reject(p.id, p.title) } else { Ask::Accept(p.id, p.title, p.items) });
                true
            }
        }
    }

    pub fn key(&mut self, k: UiKey) -> bool {
        if self.asking.is_some() {
            return match k {
                UiKey::Char('y') | UiKey::Char('Y') => self.answer(true),
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => self.answer(false),
                _ => false,
            };
        }
        let pos = self.selected.as_ref().and_then(|s| self.items.iter().position(|i| &i.id == s));
        match k {
            UiKey::Down | UiKey::Up => {
                let Some(p) = pos else { return false };
                let to = if k == UiKey::Down { (p + 1).min(self.items.len() - 1) } else { p.saturating_sub(1) };
                self.selected = Some(self.items[to].id.clone());
                true
            }
            UiKey::Char('c') => self.ask_cancel(),
            UiKey::Char('p') => self.toggle_pause(),
            UiKey::Char('r') => self.retry(),
            _ => false,
        }
    }

    fn item_words(i: &WorkItemRow) -> String {
        let mut s = format!("{} · {}", i.title, i.state.replace('_', " "));
        if i.paused {
            s.push_str(" · paused");
        }
        if !i.host.is_empty() {
            s.push_str(&format!(" · {}", i.host));
        }
        if i.state == "running" {
            s.push_str(&format!(" · {}%", i.pct));
        }
        s
    }

    fn detail(&self, i: &WorkItemRow) -> String {
        let mut parts = vec![];
        if !i.needs.is_empty() {
            parts.push(format!("needs {}", i.needs.join(", ")));
        }
        if !i.card.is_empty() {
            parts.push(format!("Card: {} · answered on {}", i.card, if i.host.is_empty() { "its computer" } else { &i.host }));
        }
        if !i.waits_for.is_empty() {
            parts.push(i.waits_for.clone());
        }
        parts.join(" · ")
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if area.h <= 0.0 || area.w <= 0.0 {
            return;
        }
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let cap = m.size(TypeRole::Caption);
        let lead = m.leading(cap);
        let mut y = area.y;
        let bottom = area.bottom();
        let line = |c: &mut dyn Canvas, y: &mut f32, s: &str, col| {
            if *y + lead <= bottom + 0.01 {
                let t = fit(c, cap, s, TextStyle::Regular, area.w);
                c.text(area.x, *y, cap, col, &t, TextStyle::Regular);
                c.hit(Rect::new(area.x, *y, area.w, lead), Hit { action: u32::MAX, name: t, role: Role::Text, ..Hit::default() });
                *y += lead + xs;
            }
        };
        if self.off {
            line(c, &mut y, "This core keeps no background work.", th.muted);
            return;
        }
        // the question first: it must be answered, so it is never pushed off the pane
        if let Some(q) = self.asking() {
            line(c, &mut y, &q, th.amber);
            let row = m.control_h();
            if y + row <= bottom + 0.01 {
                let end = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, row), &[ButtonSpec::new("Yes", self.base + A_YES, true), ButtonSpec::new("No", self.base + A_NO, false)]);
                y = end.bottom + xs;
            }
        } else if let Some(e) = self.error.clone() {
            line(c, &mut y, &e, th.err);
        } else if let Some(n) = self.note.clone() {
            line(c, &mut y, &n, th.muted);
        }
        // the buttons of the selected item
        if let Some(i) = self.chosen().cloned().filter(|_| self.asking.is_none()) {
            let mut b = vec![];
            if !is_final(&i.state) {
                let mut cancel = ButtonSpec::new("Cancel", self.base + A_CANCEL, false);
                cancel.danger = true;
                b.push(cancel);
                b.push(ButtonSpec::new(if i.paused { "Resume" } else { "Pause" }, self.base + A_PAUSE, false));
            }
            if matches!(i.state.as_str(), "failed" | "expired" | "poisoned") {
                b.push(ButtonSpec::new("Retry", self.base + A_RETRY, true));
            }
            if !b.is_empty() && y + m.control_h() <= bottom + 0.01 {
                let end = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, m.control_h()), &b);
                y = end.bottom + xs;
            }
        }
        // the plans that wait for a yes
        for (pi, p) in self.plans.clone().iter().enumerate() {
            line(c, &mut y, &format!("{} · {} items · waits for you to accept", p.title, p.items), th.amber);
            if y + m.control_h() <= bottom + 0.01 {
                let a = self.base + A_PLAN + 2 * pi as u32;
                let mut rej = ButtonSpec::new("Reject plan", a + 1, false);
                rej.danger = true;
                let end = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, m.control_h()), &[ButtonSpec::new("Accept plan", a, true), rej]);
                y = end.bottom + xs;
            }
        }
        // the computers: one line each
        for h in self.hosts.clone() {
            line(c, &mut y, &h.line(), th.muted);
        }
        let s = self.summary();
        line(c, &mut y, &if s.is_empty() { "Work: nothing is running in the background.".to_string() } else { format!("Work: {s}") }, if self.items.iter().any(|i| i.state == "needs_approval") { th.amber } else { th.text });
        // the list: the group names, then each item (a tap selects it) with the one line under it that says what it needs or waits for
        let depth = self.dag();
        let rowh = m.control_h().max(m.min_target());
        let mut last = u8::MAX;
        let sel = self.selected.clone();
        for (idx, i) in self.items.clone().iter().enumerate().take(MAX_ITEMS) {
            let g = group_rank(&i.state);
            let detail = self.detail(i);
            let need = if g != last { lead + xs } else { 0.0 } + rowh + if detail.is_empty() { 0.0 } else { lead } + sm;
            if y + need > bottom + 0.01 {
                break;
            }
            if g != last {
                line(c, &mut y, GROUPS[g as usize], th.dim);
                last = g;
            }
            let d = depth.iter().find(|d| d.0 == i.id).map(|d| d.1).unwrap_or(0);
            let indent = (d as f32 * sm * 2.0).min(area.w / 3.0);
            widgets::row(c, th, m, Rect::new(area.x + indent, y, (area.w - indent).max(0.0), rowh), &Self::item_words(i), sel.as_deref() == Some(i.id.as_str()), self.base + A_ITEM + idx as u32);
            y += rowh;
            if !detail.is_empty() {
                let t = fit(c, cap, &detail, TextStyle::Regular, (area.w - indent).max(0.0));
                c.text(area.x + indent, y, cap, th.muted, &t, TextStyle::Regular);
                y += lead;
            }
            y += sm;
        }
    }
}
