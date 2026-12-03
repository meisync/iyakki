//! Transient words (F-SDK-602): [`Toasts`] (a queue of at most three short messages that go away by themselves), [`StatusLine`] (one answer line that
//! keeps its room so nothing moves when it appears) and [`Tooltip`] (a hint under the pointer after a short rest on a control). Time is the host's
//! heartbeat: the app passes `UiEvent::Tick` to `tick`, so nothing here reads a clock and a test needs no sleep.
//!
//! ```text
//! toasts.push("Saved", Kind::Good);                          // about 4 seconds (8 for an error); a fourth drops the oldest
//! event(Tick):   toasts.tick(); status.tick(); tip.tick(); tip.follow(cx);      // cx.hover is the host's own hover
//! event(Action): if toasts.owns(a) { toasts.action(a) }     // a tap on a toast puts it away
//! view:          draw everything else, then toasts.draw(c, th, &m, pane); tip.draw(c, th, &m, pane)
//! ```
//!
//! None of them takes the keyboard or the focus. A toast has a region only over itself (a tap puts it away) and the tooltip has none at all, so the
//! pointer and the fingers go through it; the screen reader gets each toast as a text region named with its words.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets;

/// The most toasts at once; a new one over this drops the oldest.
pub const MAX_TOASTS: usize = 3;
/// The host's heartbeats in a second.
pub const TICKS_PER_SEC: u32 = 30;
/// How long a toast stays, in heartbeats: four seconds, eight for an error.
pub const TOAST_TICKS: u32 = 4 * TICKS_PER_SEC;
pub const ERROR_TICKS: u32 = 8 * TICKS_PER_SEC;
/// How many heartbeats the pointer rests on a control before its tooltip shows (half a second).
pub const TIP_DELAY: u32 = TICKS_PER_SEC / 2;
/// How long a tooltip asked for by a long press stays (three seconds).
pub const TIP_PEEK: u32 = 3 * TICKS_PER_SEC;
/// How many action numbers a [`Toasts`] uses from its base (one per toast).
///
/// Six since 2026-12-02 (F-SDK-602, lane C): the first three are the toasts themselves (a tap puts one away), the next three the action button of
/// each toast (`push_action`). Removal of the button: drop the second half of the range and `push_action`.
pub const ACTIONS: u32 = 2 * MAX_TOASTS as u32;
/// The widest a toast or a tooltip is, in text sizes, and the most lines of words it shows.
const EM_WIDE: f32 = 24.0;
const MAX_LINES: usize = 3;

/// What a message is about: its stripe and, for an error, how long it stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Good,
    Warn,
    Error,
}

impl Kind {
    fn ticks(self) -> u32 {
        if self == Kind::Error {
            ERROR_TICKS
        } else {
            TOAST_TICKS
        }
    }

    fn stripe(self, th: &Theme) -> [u8; 4] {
        match self {
            Kind::Info => th.accent,
            Kind::Good => th.ok,
            Kind::Warn => th.amber,
            Kind::Error => th.err,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Info => "",
            Kind::Good => "Done: ",
            Kind::Warn => "Warning: ",
            Kind::Error => "Error: ",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Toast {
    text: String,
    kind: Kind,
    left: u32,
    /// An action button: its label and the number the app gave it (what `take_chosen` returns).
    act: Option<(String, u32)>,
}

/// A queue of at most [`MAX_TOASTS`] messages, the newest at the bottom.
#[derive(Clone, Debug)]
pub struct Toasts {
    base: u32,
    items: Vec<Toast>,
    /// The action number the pointer is on (the host's hover); the toast it belongs to waits.
    hovered: Option<u32>,
    /// The app's number of the action button that was tapped, taken once by `take_chosen`.
    chosen: Option<u32>,
}

impl Toasts {
    pub fn new(action_base: u32) -> Toasts {
        Toasts { base: action_base, items: Vec::new(), hovered: None, chosen: None }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// Show `text` for the time its kind asks. The same words again only start the time over; a message over the limit drops the oldest. Empty
    /// words show nothing.
    pub fn push(&mut self, text: &str, kind: Kind) {
        self.push_for(text, kind, kind.ticks());
    }

    /// As [`Toasts::push`] with the time in heartbeats (at least one).
    pub fn push_for(&mut self, text: &str, kind: Kind, ticks: u32) {
        self.push_inner(text, kind, ticks, None);
    }

    /// A toast with one action button (`label`, for example "Undo"); a tap on it puts the toast away and `take_chosen` gives the app `id` once.
    /// An empty label makes a plain toast.
    pub fn push_action(&mut self, text: &str, kind: Kind, label: &str, id: u32) {
        self.push_action_for(text, kind, label, id, kind.ticks());
    }

    /// As [`Toasts::push_action`] with the time in heartbeats.
    pub fn push_action_for(&mut self, text: &str, kind: Kind, label: &str, id: u32, ticks: u32) {
        let label: String = label.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
        self.push_inner(text, kind, ticks, (!label.is_empty()).then_some((label, id)));
    }

    /// The action number the pointer is on now (`None` when it is on nothing). A toast whose own number or whose button's number it is waits:
    /// its time does not run down while the pointer rests on it. Foreign numbers hold nothing.
    pub fn hover(&mut self, over: Option<u32>) {
        self.hovered = over.filter(|a| self.owns(*a));
    }

    /// The app's number of the action button that was tapped, once (then `None`).
    pub fn take_chosen(&mut self) -> Option<u32> {
        self.chosen.take()
    }

    fn push_inner(&mut self, text: &str, kind: Kind, ticks: u32, act: Option<(String, u32)>) {
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
        if text.is_empty() {
            return;
        }
        let left = ticks.max(1);
        if let Some(t) = self.items.iter_mut().find(|t| t.text == text && t.kind == kind) {
            t.left = left;
            if act.is_some() {
                t.act = act;
            }
            return;
        }
        self.items.push(Toast { text, kind, left, act });
        while self.items.len() > MAX_TOASTS {
            self.items.remove(0);
        }
    }

    /// One heartbeat: time runs down and a toast whose time is out goes. Returns whether the picture changed.
    pub fn tick(&mut self) -> bool {
        let before = self.items.len();
        let held = self.hovered.map(|a| ((a - self.base) % MAX_TOASTS as u32) as usize);
        for (i, t) in self.items.iter_mut().enumerate() {
            if held != Some(i) {
                t.left = t.left.saturating_sub(1);
            }
        }
        self.items.retain(|t| t.left > 0);
        before != self.items.len()
    }

    /// A tap on a toast puts it away (the action number is the toast's place, oldest first, as last drawn). True when it was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let off = (a - self.base) as usize;
        let (i, button) = (off % MAX_TOASTS, off >= MAX_TOASTS);
        if i < self.items.len() {
            let t = self.items.remove(i);
            if button {
                self.chosen = t.act.map(|(_, id)| id);
            }
            self.hovered = None;
        }
        true
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The words now shown, oldest first.
    pub fn texts(&self) -> Vec<String> {
        self.items.iter().map(|t| t.text.clone()).collect()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Draw the toasts stacked at the bottom of `area` (the oldest at the top of the stack), each as wide as 24 text sizes at most and never
    /// wider than the area. When the area is too low for all, the oldest are left out of the picture (they keep their time). Returns the
    /// rectangle used.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> Rect {
        let (md, sm, sl) = (m.gap(Space::Md), m.gap(Space::Sm), m.size(TypeRole::Label));
        let w = m.em(EM_WIDE).min(area.w - 2.0 * md).max(0.0);
        let pad = m.gap(Space::Md);
        let lh = m.leading(sl);
        let x = area.x + (area.w - w) / 2.0;
        let mut bottom = area.bottom() - md;
        let mut used = Rect::new(x, bottom, w, 0.0);
        // newest first, from the bottom up
        for (i, t) in self.items.iter().enumerate().rev() {
            let words = format!("{}{}", t.kind.word(), t.text);
            // an action button takes its width from the right of the toast and the words wrap in what is left
            let bw = t.act.as_ref().map(|(l, _)| (c.measure(sl, l, TextStyle::Regular) + 2.0 * pad).max(m.min_target()).min(w / 2.0)).unwrap_or(0.0);
            let room = (w - 2.0 * pad - sm - bw).max(0.0);
            let lines = clamp_lines(wrap(c, sl, TextStyle::Regular, &words, room), c, sl, room);
            let mut h = (lines.len() as f32 * lh + 2.0 * pad).max(m.control_h());
            if bw > 0.0 {
                h = h.max(m.min_target() + sm);
            }
            let y = bottom - h;
            if y < area.y {
                break;
            }
            let r = Rect::new(x, y, w, h);
            widgets::surface_class(c, th, m, r, th.panel, Radius::Md, true, crate::skin::Class::Toast);
            c.rect(Rect::new(r.x, r.y + sm / 2.0, sm / 2.0, (h - sm).max(0.0)), t.kind.stripe(th));
            let ty = r.y + ((h - lines.len() as f32 * lh) / 2.0).max(0.0);
            for (k, l) in lines.iter().enumerate() {
                c.text(r.x + pad + sm / 2.0, ty + k as f32 * lh, sl, th.text, l, TextStyle::Regular);
            }
            c.hit(r, Hit::new(self.base + i as u32, words, Role::Text));
            if let Some((label, _)) = &t.act {
                let bh = m.min_target().min(h);
                let b = Rect::new(r.right() - sm / 2.0 - bw, r.y + (h - bh) / 2.0, bw, bh);
                let lw = c.measure(sl, label, TextStyle::Regular);
                let shown = fit(c, sl, label, TextStyle::Regular, b.w);
                c.text(b.x + ((b.w - lw) / 2.0).max(0.0), b.y + ((b.h - sl) / 2.0).max(0.0), sl, th.accent, &shown, TextStyle::Regular);
                c.hit(b, Hit::new(self.base + MAX_TOASTS as u32 + i as u32, label.clone(), Role::Button));
            }
            bottom = y - sm;
            used = Rect::new(x, y, w, used.bottom() - y);
        }
        used
    }
}

/// At most [`MAX_LINES`] lines, the last one cut with an ellipsis when there were more.
fn clamp_lines(mut lines: Vec<String>, c: &mut dyn Canvas, size: f32, w: f32) -> Vec<String> {
    if lines.is_empty() {
        lines.push(String::new());
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        let last = lines[MAX_LINES - 1].clone();
        lines[MAX_LINES - 1] = fit(c, size, &format!("{last}\u{2026}"), TextStyle::Regular, w);
    }
    lines
}

/// One answer line with a timeout, drawn in a rectangle the app keeps for it: when it is empty it draws nothing and the rectangle stays, so the
/// buttons around it do not move when it appears (KI-1056).
#[derive(Clone, Debug)]
pub struct StatusLine {
    action: u32,
    text: String,
    kind: Kind,
    left: u32,
}

impl StatusLine {
    pub fn new(action: u32) -> StatusLine {
        StatusLine { action, text: String::new(), kind: Kind::Info, left: 0 }
    }

    /// Show `text` for the time its kind asks.
    pub fn set(&mut self, text: &str, kind: Kind) {
        self.set_for(text, kind, kind.ticks());
    }

    pub fn set_for(&mut self, text: &str, kind: Kind, ticks: u32) {
        self.text = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string();
        self.kind = kind;
        self.left = if self.text.is_empty() { 0 } else { ticks.max(1) };
    }

    pub fn text(&self) -> &str {
        if self.left > 0 {
            &self.text
        } else {
            ""
        }
    }

    pub fn clear(&mut self) {
        self.left = 0;
    }

    /// One heartbeat. Returns whether the line went away just now.
    pub fn tick(&mut self) -> bool {
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        self.left == 0
    }

    /// Height of the room the line needs: one line of small text.
    pub fn room(m: &Metrics) -> f32 {
        m.leading(m.size(TypeRole::Small))
    }

    /// Draw the line, cut to the width of `r`, in the colour of its kind. Nothing when it is empty.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        if self.left == 0 || r.w <= 0.0 {
            return;
        }
        let size = m.size(TypeRole::Small);
        let ink = match self.kind {
            Kind::Info => th.muted,
            Kind::Good => th.ok,
            Kind::Warn => th.amber,
            Kind::Error => th.err,
        };
        let words = format!("{}{}", self.kind.word(), self.text);
        let t = fit(c, size, &words, TextStyle::Regular, r.w);
        c.text(r.x, r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Regular);
        c.hit(Rect::new(r.x, r.y, r.w, r.h.max(size)), Hit::new(self.action, words, Role::Text));
    }
}

/// A hint under the pointer. The app tells it what each control says (`tip`), tells it what the pointer is over (`update`, or `follow` with
/// the host's own hover) and passes the heartbeat; it shows after the pointer rests on a control with a tip for [`TIP_DELAY`] heartbeats and goes
/// when the pointer moves to another control. A finger has no hover: a long press asks for it with [`Tooltip::peek`].
#[derive(Clone, Debug, Default)]
pub struct Tooltip {
    tips: Vec<(u32, String)>,
    over: Option<u32>,
    at: Option<(f32, f32)>,
    dwell: u32,
    peek: Option<(u32, (f32, f32), u32)>,
    /// The control with the keyboard focus, where its tip goes, and how long it has had the focus (heartbeats).
    focus: Option<(u32, (f32, f32))>,
    focus_dwell: u32,
}

impl Tooltip {
    pub fn new() -> Tooltip {
        Tooltip::default()
    }

    /// The words for the control with this action (replaces the earlier ones; empty words remove the tip).
    pub fn tip(&mut self, action: u32, text: &str) {
        self.tips.retain(|(a, _)| *a != action);
        let t = text.trim();
        if !t.is_empty() {
            self.tips.push((action, t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()));
        }
    }

    /// What the pointer is over now (the action of the hit region under it) and where it is. A move to another control starts the rest again.
    pub fn update(&mut self, over: Option<u32>, at: Option<(f32, f32)>) {
        if over != self.over {
            self.dwell = 0;
        }
        self.over = over;
        self.at = at;
        if at.is_none() {
            self.dwell = 0;
        }
    }

    /// Take the hover from the host (`UiCx::hover`).
    #[cfg(feature = "uikit")]
    pub fn follow(&mut self, cx: &crate::cx::UiCx) {
        self.update(cx.hover.action, cx.hover.at);
    }

    /// Show the tip of `action` at `at` for [`TIP_PEEK`] heartbeats (a long press). Nothing when the control has no tip.
    pub fn peek(&mut self, action: u32, at: (f32, f32)) {
        if self.tips.iter().any(|(a, _)| *a == action) {
            self.peek = Some((action, at, TIP_PEEK));
        }
    }

    /// The control that has the keyboard focus (`action`) and the place its tip goes (for example under the control), or `None` when the focus
    /// leaves. As for the pointer, the tip shows after [`TIP_DELAY`] heartbeats of rest; the same control again does not start the time over.
    /// A pointer resting on another control wins while its own tip shows. `hide` takes it away until the app says the focus again.
    pub fn focus(&mut self, action: Option<u32>, at: Option<(f32, f32)>) {
        match (action, at) {
            (Some(a), Some(p)) => {
                if self.focus.map(|(x, _)| x) != Some(a) {
                    self.focus_dwell = 0;
                }
                self.focus = Some((a, p));
            }
            _ => {
                self.focus = None;
                self.focus_dwell = 0;
            }
        }
    }

    /// Hide it now (a press, a key).
    pub fn hide(&mut self) {
        self.dwell = 0;
        self.peek = None;
        self.focus = None;
        self.focus_dwell = 0;
    }

    /// One heartbeat. Returns whether the tooltip appeared or went away just now.
    pub fn tick(&mut self) -> bool {
        let before = self.shown().is_some();
        if let Some((a, at, left)) = self.peek {
            self.peek = (left > 1).then_some((a, at, left - 1));
        }
        if self.over.is_some_and(|o| self.tips.iter().any(|(a, _)| *a == o)) && self.at.is_some() {
            self.dwell = self.dwell.saturating_add(1);
        }
        if self.focus.is_some_and(|(f, _)| self.tips.iter().any(|(a, _)| *a == f)) {
            self.focus_dwell = self.focus_dwell.saturating_add(1);
        }
        before != self.shown().is_some()
    }

    /// The words and the place of the tooltip now, if one shows.
    pub fn shown(&self) -> Option<(&str, (f32, f32))> {
        if let Some((a, at, _)) = self.peek {
            return self.tips.iter().find(|(x, _)| *x == a).map(|(_, t)| (t.as_str(), at));
        }
        let by_pointer = match (self.over, self.at) {
            (Some(o), Some(at)) if self.dwell >= TIP_DELAY => self.tips.iter().find(|(x, _)| *x == o).map(|(_, t)| (t.as_str(), at)),
            _ => None,
        };
        if by_pointer.is_some() {
            return by_pointer;
        }
        let (f, at) = self.focus?;
        if self.focus_dwell < TIP_DELAY {
            return None;
        }
        self.tips.iter().find(|(x, _)| *x == f).map(|(_, t)| (t.as_str(), at))
    }

    /// Draw the bubble just below and right of the pointer, moved inside `pane` where it would run out. It has no hit region: it never takes a
    /// press.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, pane: Rect) -> Option<Rect> {
        let (text, (px, py)) = self.shown()?;
        let (sz, pad) = (m.size(TypeRole::Small), m.gap(Space::Sm));
        let max_w = m.em(EM_WIDE * 0.8).min(pane.w).max(0.0);
        let lines = clamp_lines(wrap(c, sz, TextStyle::Regular, text, (max_w - 2.0 * pad).max(0.0)), c, sz, (max_w - 2.0 * pad).max(0.0));
        let lw = lines.iter().map(|l| c.measure(sz, l, TextStyle::Regular)).fold(0.0f32, f32::max);
        let lh = m.leading(sz);
        let (w, h) = ((lw + 2.0 * pad).min(max_w), lines.len() as f32 * lh + 2.0 * pad);
        let off = m.gap(Space::Lg);
        let mut x = px + off;
        let mut y = py + off;
        if x + w > pane.right() {
            x = px - off - w;
        }
        if y + h > pane.bottom() {
            y = py - off - h;
        }
        let r = Rect::new(x.clamp(pane.x, (pane.right() - w).max(pane.x)), y.clamp(pane.y, (pane.bottom() - h).max(pane.y)), w.min(pane.w), h.min(pane.h));
        widgets::surface_class(c, th, m, r, th.panel, Radius::Sm, true, crate::skin::Class::Toast);
        for (k, l) in lines.iter().enumerate() {
            c.text(r.x + pad, r.y + pad + k as f32 * lh, sz, th.text, l, TextStyle::Regular);
        }
        Some(r)
    }
}
