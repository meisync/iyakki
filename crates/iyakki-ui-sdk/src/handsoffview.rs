//! `HandsOffView`: the screen where a person chooses a workspace's Hands-off secrets and namespace (F-IDE-41; the strict rules are the core's
//! and are repeated by [`crate::handsoff::MemHandsOff`]). Placed in a Settings page and in the AI IDE's workspace menu.
//!
//! The person ticks secrets BY NAME from the vault's list, sees (and may type) the workspace's developer namespace, chooses On or Off and presses
//! Apply. Apply asks: nothing changes until the person answers the card ("Allow" / "Deny", keys `y` and `n`), the same hard ask as the chat tool
//! `handsoff_set`. A person who is not an administrator, or a computer that is not a trusted dev computer, sees the reason in words and the
//! controls that would change something are not offered.
//!
//! What the app does: `tick()` once, `action(a)` for `owns(a)`, `key(k)`, `text(t)` while `wants_keyboard()`, `draw(...)`.
//! HOW TO REMOVE: see `handsoff.rs`.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::handsoff::{HandsOffAsk, HandsOffPort, HandsOffState, MAX_SECRETS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets::{self, ButtonSpec};

/// The card's two buttons share its width, three paddings wide in all.
const HALF: f32 = 0.5;
const GAPS: f32 = 3.0;

const A_TOGGLE: u32 = 0;
const A_APPLY: u32 = 1;
const A_ALLOW: u32 = 2;
const A_DENY: u32 = 3;
const A_NS: u32 = 4;
const A_SECRET0: u32 = 8;
/// How many action numbers a Hands-off view uses, from the base the app gave it.
pub const ACTIONS: u32 = A_SECRET0 + MAX_SECRETS as u32;

pub struct HandsOffView {
    port: Box<dyn HandsOffPort>,
    base: u32,
    state: Option<HandsOffState>,
    want_on: bool,
    ticked: Vec<String>,
    ns: String,
    typing_ns: bool,
    ask: Option<HandsOffAsk>,
    error: Option<String>,
    note: Option<String>,
    scroll: usize,
}

impl HandsOffView {
    pub fn new(port: Box<dyn HandsOffPort>, action_base: u32) -> HandsOffView {
        HandsOffView { port, base: action_base, state: None, want_on: false, ticked: Vec::new(), ns: String::new(), typing_ns: false, ask: None, error: None, note: None, scroll: 0 }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// Read the state once (what is set now becomes the starting choice).
    pub fn tick(&mut self) {
        if self.state.is_some() || self.error.is_some() {
            return;
        }
        match self.port.state() {
            Ok(s) => {
                self.want_on = s.on;
                self.ticked = s.secrets.clone();
                self.ns = s.namespace.clone();
                self.state = Some(s);
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn question(&self) -> Option<&HandsOffAsk> {
        self.ask.as_ref()
    }

    pub fn is_on(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.on)
    }

    pub fn wants_keyboard(&self) -> bool {
        self.typing_ns
    }

    /// The secret names ticked now.
    pub fn ticked(&self) -> &[String] {
        &self.ticked
    }

    fn apply(&mut self) {
        self.note = None;
        let ns = (!self.ns.trim().is_empty() && self.want_on).then(|| self.ns.trim().to_string());
        let secrets = if self.want_on { self.ticked.clone() } else { Vec::new() };
        // the default namespace is sent as "none", so the core names it itself
        let ns = ns.filter(|n| self.state.as_ref().is_none_or(|s| *n != s.default_namespace));
        match self.port.propose(self.want_on, &secrets, ns.as_deref()) {
            Ok(a) => {
                self.ask = Some(a);
                self.error = None;
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    pub fn decide(&mut self, approve: bool) {
        let Some(a) = self.ask.take() else { return };
        match self.port.decide(&a.call, approve) {
            Ok(t) => {
                self.note = Some(t);
                self.error = None;
                if let Ok(s) = self.port.state() {
                    self.state = Some(s);
                }
            }
            Err(e) => self.error = Some(e.sentence()),
        }
    }

    fn can_change(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.admin)
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_TOGGLE => {
                if self.can_change() && self.ask.is_none() {
                    self.want_on = !self.want_on;
                }
            }
            A_APPLY => {
                if self.ask.is_none() {
                    self.apply();
                }
            }
            A_ALLOW => self.decide(true),
            A_DENY => self.decide(false),
            A_NS => self.typing_ns = self.can_change() && self.want_on,
            i if i >= A_SECRET0 => {
                let idx = self.scroll + (i - A_SECRET0) as usize;
                if let (true, true, Some(name)) = (self.can_change() && self.want_on, self.ask.is_none(), self.state.as_ref().and_then(|s| s.vault_names.get(idx)).cloned()) {
                    if let Some(p) = self.ticked.iter().position(|x| *x == name) {
                        self.ticked.remove(p);
                    } else {
                        self.ticked.push(name);
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn key(&mut self, k: UiKey) -> bool {
        if self.ask.is_some() {
            return match k {
                UiKey::Char('y') | UiKey::Char('Y') => {
                    self.decide(true);
                    true
                }
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => {
                    self.decide(false);
                    true
                }
                _ => false,
            };
        }
        if self.typing_ns {
            match k {
                UiKey::Char(c) if !c.is_control() => {
                    if self.ns.chars().count() < 63 {
                        self.ns.push(c);
                    }
                }
                UiKey::Backspace => {
                    self.ns.pop();
                }
                UiKey::Enter | UiKey::Esc => self.typing_ns = false,
                _ => return false,
            }
            return true;
        }
        false
    }

    pub fn text(&mut self, t: &str) -> bool {
        if !self.typing_ns {
            return false;
        }
        for c in t.chars().filter(|c| !c.is_control()) {
            if self.ns.chars().count() < 63 {
                self.ns.push(c);
            }
        }
        true
    }

    pub fn wheel(&mut self, n: i32) {
        let max = self.state.as_ref().map_or(0, |s| s.vault_names.len().saturating_sub(1));
        self.scroll = (self.scroll as i64 - n as i64).clamp(0, max as i64) as usize;
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let (xxs, xs, sm, md) = (m.gap(Space::Xxs), m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let mut y = inner.y;
        let head = fit(c, body, "Hands-off for this workspace", TextStyle::Bold, inner.w);
        c.text(inner.x, y, body, th.text, &head, TextStyle::Bold);
        y += m.leading(body) + xs;
        for (text, col) in [(self.error.clone(), th.err), (self.note.clone().filter(|_| self.error.is_none()), th.ok)] {
            if let Some(e) = text {
                let tx = fit(c, cap, &e, TextStyle::Regular, inner.w);
                c.text(inner.x, y, cap, col, &tx, TextStyle::Regular);
                y += m.leading(cap) + xs;
            }
        }
        let Some(s) = self.state.clone() else { return };
        // why a control is missing, in words
        for why in [(!s.admin).then_some("Only an administrator can change this."), (s.admin && !s.trusted).then_some("This computer is not a trusted dev computer: Hands-off cannot be switched on here.")].into_iter().flatten() {
            let tx = fit(c, cap, why, TextStyle::Regular, inner.w);
            c.text(inner.x, y, cap, th.amber, &tx, TextStyle::Regular);
            y += m.leading(cap) + xs;
        }
        let status = format!("Now: {}. Choice: {}.", if s.on { "on" } else { "off" }, if self.want_on { "on" } else { "off" });
        let tx = fit(c, cap, &status, TextStyle::Regular, inner.w);
        c.text(inner.x, y, cap, th.muted, &tx, TextStyle::Regular);
        y += m.leading(cap) + xs;
        // the card at the bottom
        let mut bottom = inner.bottom();
        if let Some(a) = self.ask.clone() {
            let h = m.leading(body) + t + 2.0 * md;
            if bottom - h > y + t {
                let card = Rect::new(inner.x, bottom - h, inner.w, h);
                let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
                c.outline(card, rad, m.tokens.focus_width(), th.amber);
                let shown = fit(c, body, &a.summary, TextStyle::Bold, card.w - 2.0 * sm);
                c.text(card.x + sm, card.y + sm, body, th.text, &shown, TextStyle::Bold);
                let bw = ((card.w - GAPS * sm) * HALF).max(0.0);
                let by = card.bottom() - t - sm;
                widgets::button(c, th, m, Rect::new(card.x + sm, by, bw, t), "Allow", self.base + A_ALLOW, true);
                widgets::button(c, th, m, Rect::new(card.x + 2.0 * sm + bw, by, bw, t), "Deny", self.base + A_DENY, false);
                bottom = card.y - sm;
            }
        }
        if s.admin && self.ask.is_none() {
            let end = widgets::button_flow(c, th, m, Rect::new(inner.x, y, inner.w, t * 2.2), &[ButtonSpec::new(if self.want_on { "Switch off" } else { "Switch on" }, self.base + A_TOGGLE, false), ButtonSpec::new("Apply", self.base + A_APPLY, true)]);
            y = end.bottom + sm;
        }
        if self.want_on {
            // the namespace
            if y + t < bottom {
                let f = Rect::new(inner.x, y, inner.w, t);
                widgets::field(c, th, m, f, "Namespace", &self.ns, self.typing_ns, self.base + A_NS);
                y += t + sm;
            }
            // the vault's secret names, by name only
            let ls = m.size(TypeRole::Label);
            let rh = t.max(m.leading(ls) * 1.4);
            let rows = (((bottom - y) / (rh + xxs)).floor() as usize).max(0);
            for (i, name) in s.vault_names.iter().enumerate().skip(self.scroll).take(rows.min(MAX_SECRETS)) {
                let r = Rect::new(inner.x, y + (i - self.scroll) as f32 * (rh + xxs), inner.w, rh);
                let on = self.ticked.contains(name);
                widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
                let label = format!("{} {}", if on { "[x]" } else { "[ ]" }, name);
                let tx = fit(c, ls, &label, TextStyle::Regular, r.w - 2.0 * md);
                c.text(r.x + md, r.y + ((r.h - ls) / 2.0).max(0.0), ls, th.text, &tx, TextStyle::Regular);
                c.hit(r, Hit { action: self.base + A_SECRET0 + (i - self.scroll) as u32, name: format!("Secret {name}"), role: Role::ListItem, state: if on { Hit::SELECTED } else { 0 }, ..Default::default() });
            }
            if s.vault_names.is_empty() {
                c.text(inner.x, y, cap, th.dim, "The vault holds no secrets to pick from.", TextStyle::Regular);
            }
        }
    }
}
