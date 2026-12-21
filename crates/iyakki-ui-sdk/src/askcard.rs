//! F-ASK-1: the card of the assistant's typed question (`ask_user`). The assistant asks, the chat draws the question as Yes and No buttons, radio rows, checkbox rows
//! with a Confirm button, or a long list with a search box (the SDK's own [`ListView`]), and the person's pick is the answer: no typing of "yes" or "1".
//!
//! The view never decides anything: it shows what the core sent ([`AskQuestion`], the same words as `iyakki_core_api::askuser::Question`, a test in `iyakki-apps` keeps
//! the two equal) and hands back an [`Outcome`]; `ChatView` sends it to the core as [`wire`] text. Keys: Up and Down move, Space ticks a
//! checkbox, Enter answers (or confirms), `y` and `n` answer a yes or no question, Esc skips, typed letters search a long list. Touch: every row and button is at
//! least a touch target high; the card is at most [`MAX_CARD_FRAC`] of the pane so the transcript stays visible.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::listview::{Item, ListView, Select};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets::{self, ButtonSpec};

pub use crate::askquestion::{wire, AskKind, AskOption, AskQuestion, Outcome};

/// The share of the pane the card may take.
pub const MAX_CARD_FRAC: f32 = 0.7;
/// The most options a `choice` or `multi` card shows as plain rows before it gets a search box too.
pub const SEARCH_FROM: usize = 9;
const A_YES: u32 = 0;
const A_NO: u32 = 1;
const A_SKIP: u32 = 2;
const A_CONFIRM: u32 = 3;
const A_LIST: u32 = 16;
/// How many action numbers a card uses from its base.
pub const ACTIONS: u32 = A_LIST + crate::listview::ACTIONS;
/// The id of the "Other..." row.
const OTHER: &str = "\u{1}other";

pub struct AskCard {
    base: u32,
    pub call: String,
    pub q: AskQuestion,
    list: Option<ListView>,
    wants_text: bool,
    area: Rect,
}

impl AskCard {
    pub fn new(base: u32, call: &str, q: AskQuestion) -> AskCard {
        let mut list = None;
        if matches!(q.kind, AskKind::Choice | AskKind::Multi | AskKind::List) {
            let mut l = ListView::new(base + A_LIST, if q.takes_many() { Select::Multi } else { Select::Single });
            let mut items: Vec<Item> = q.options.iter().map(|o| if o.detail.is_empty() { Item::new(&o.id, &o.label) } else { Item::new(&o.id, &o.label).with_detail(&o.detail) }).collect();
            if q.allow_other {
                items.push(Item::new(OTHER, "Other..."));
            }
            l.set_items(items);
            l.pick.searchable = q.kind == AskKind::List || q.options.len() >= SEARCH_FROM;
            l.search_label = "Search the list".into();
            if !q.default.is_empty() {
                l.cursor_to(&q.default);
                l.select(&q.default);
                // a default is where the keys start, not an answer: nothing is activated yet
                let _ = l.take_activated();
                let _ = l.take_changed();
            }
            list = Some(l);
        }
        AskCard { base, call: call.to_string(), wants_text: q.kind == AskKind::Text, q, list, area: Rect::default() }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// The person pressed Other... or the question is a text one: the chat's field should have the keys and the next message is the answer.
    pub fn take_wants_text(&mut self) -> bool {
        std::mem::take(&mut self.wants_text)
    }

    /// Whether the card shows a long list (the keys then go to its search first).
    pub fn selection(&self) -> Vec<String> {
        self.list.as_ref().map(|l| l.selection().into_iter().filter(|i| i != OTHER).collect()).unwrap_or_default()
    }

    fn confirm(&self) -> Outcome {
        Outcome::Ids(self.selection())
    }

    /// A press of a card control or a list row.
    pub fn action(&mut self, a: u32) -> Option<Outcome> {
        if !self.owns(a) {
            return None;
        }
        match a - self.base {
            A_YES => Some(Outcome::Ids(vec!["yes".into()])),
            A_NO => Some(Outcome::Ids(vec!["no".into()])),
            A_SKIP => Some(Outcome::Skip),
            A_CONFIRM => Some(self.confirm()),
            _ => {
                let l = self.list.as_mut()?;
                l.action(a);
                self.after_list()
            }
        }
    }

    /// What the list did: a row activated (one answer), or the Other... row.
    fn after_list(&mut self) -> Option<Outcome> {
        let l = self.list.as_mut()?;
        let id = l.take_activated()?;
        let _ = l.take_changed();
        if id == OTHER {
            l.pick.clear_choice();
            self.wants_text = true;
            return None;
        }
        if self.q.takes_many() { None } else { Some(Outcome::Ids(vec![id])) }
    }

    /// A key. `(used, answer)`: whether the card took the key, and the answer it made.
    pub fn key(&mut self, k: UiKey) -> (bool, Option<Outcome>) {
        match k {
            UiKey::Esc if self.q.skip => return (true, Some(Outcome::Skip)),
            UiKey::Esc => return (true, None),
            UiKey::Char('y') | UiKey::Char('Y') if self.q.kind == AskKind::YesNo => return (true, Some(Outcome::Ids(vec!["yes".into()]))),
            UiKey::Char('n') | UiKey::Char('N') if self.q.kind == AskKind::YesNo => return (true, Some(Outcome::Ids(vec!["no".into()]))),
            UiKey::Enter if self.q.kind == AskKind::YesNo => return (true, Some(Outcome::Ids(vec![if self.q.default == "no" { "no" } else { "yes" }.into()]))),
            _ => {}
        }
        let many = self.q.takes_many();
        let Some(l) = self.list.as_mut() else { return (false, None) };
        // Enter on a list of many ticks nothing: it confirms what is ticked (Space ticks); on a single list it answers with the row under the cursor
        if k == UiKey::Enter && many && l.pick.filter().is_empty() {
            return (true, Some(self.confirm()));
        }
        let used = l.key(k);
        (used, if used { self.after_list() } else { None })
    }

    /// Typed words as the answer (only a text question or an Other... row takes them).
    pub fn text_answer(&self, t: &str) -> Option<Outcome> {
        let t = t.trim();
        (self.q.takes_text() && !t.is_empty()).then(|| Outcome::Text(t.to_string()))
    }

    /// Typed letters search a long list (a card with no search box takes none).
    pub fn text(&mut self, t: &str) -> bool {
        match self.list.as_mut() {
            Some(l) if l.pick.searchable => {
                l.text(t);
                true
            }
            _ => false,
        }
    }

    pub fn wheel(&mut self, d: i32) -> bool {
        match self.list.as_mut() {
            Some(l) => {
                l.wheel(d);
                true
            }
            None => false,
        }
    }

    pub fn gesture(&mut self, g: &Gesture) -> bool {
        self.list.as_mut().is_some_and(|l| l.gesture(g))
    }

    /// Where the card was drawn last.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// The buttons under the question, by kind.
    fn buttons(&self) -> Vec<(String, u32, bool)> {
        let b = self.base;
        let mut v = Vec::new();
        match self.q.kind {
            AskKind::YesNo => {
                v.push(("Yes".to_string(), b + A_YES, self.q.default != "no"));
                v.push(("No".to_string(), b + A_NO, self.q.default == "no"));
            }
            _ if self.q.takes_many() => v.push(("Confirm".to_string(), b + A_CONFIRM, true)),
            _ => {}
        }
        if self.q.skip {
            v.push(("Skip".to_string(), b + A_SKIP, false));
        }
        v
    }

    /// How many rows of buttons `w` takes (the same wrapping rule as [`widgets::button_flow`]).
    fn button_rows(&self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> usize {
        let btns = self.buttons();
        if btns.is_empty() {
            return 0;
        }
        let gap = m.gap(Space::Xs);
        let (mut x, mut rows) = (0.0f32, 1);
        for (l, a, p) in &btns {
            let bw = widgets::spec_width(c, m, &ButtonSpec::new(l, *a, *p)).min(w);
            if x > 0.0 && x + bw > w + 0.5 {
                x = 0.0;
                rows += 1;
            }
            x += bw + gap;
        }
        rows
    }

    /// Draw the card with its bottom edge at `bottom`, in a column `w` wide from `x`, at most `max_h` high; returns the height used.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, bottom: f32, w: f32, max_h: f32) -> f32 {
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let t = m.control_h();
        let size = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let lead = m.leading(size);
        let inner_w = (w - 2.0 * md).max(0.0);
        let lines = crate::chatview::wrap(c, size, TextStyle::Bold, &self.q.question, inner_w);
        let shown = lines.len().min(4);
        let hint = match self.q.kind {
            AskKind::Text => Some("Type your answer in the field below"),
            _ if self.q.allow_other && self.list.is_none() => Some("Or type your own answer below"),
            _ if self.q.takes_many() => Some("Tick what applies, then Confirm"),
            _ => None,
        };
        let hint_h = if hint.is_some() { m.leading(cap) } else { 0.0 };
        let rows = self.button_rows(c, m, inner_w);
        let buttons_h = if rows == 0 { 0.0 } else { rows as f32 * t + (rows - 1) as f32 * xs + sm };
        let fixed = 2.0 * md + shown as f32 * lead + hint_h + buttons_h;
        let want_list = self.list.as_ref().map_or(0.0, |l| {
            let n = l.items().len().min(if self.q.kind == AskKind::List { 7 } else { SEARCH_FROM + 3 });
            let search = if l.pick.searchable { t + 2.0 * sm } else { 0.0 };
            2.0 * md + search + n as f32 * (t + xs) + cap + 2.0 * xs
        });
        let cap_h = max_h.max(fixed + 2.0 * (t + xs));
        let list_h = if self.list.is_some() {
            // at least three rows (or all there are) stay in sight: a list the person cannot see is no question
            let rows = self.list.as_ref().map_or(0, |l| l.items().len()).min(3) as f32;
            let least = rows * (t + xs) + 2.0 * md + cap + 3.0 * xs + if self.list.as_ref().is_some_and(|l| l.pick.searchable) { t + 2.0 * sm } else { 0.0 };
            want_list.min((cap_h - fixed - sm).max(least))
        } else {
            0.0
        };
        let h = fixed + if list_h > 0.0 { list_h + sm } else { 0.0 };
        let card = Rect::new(x, bottom - h, w, h);
        self.area = card;
        let rad = widgets::surface(c, th, m, card, th.card_sel, Radius::Md, true);
        c.outline(card, rad, m.tokens.focus_width(), th.accent);
        let mut y = card.y + md;
        for l in lines.iter().take(shown) {
            c.text(card.x + md, y, size, th.text, l, TextStyle::Bold);
            y += lead;
        }
        if let Some(hint) = hint {
            let s = fit(c, cap, hint, TextStyle::Regular, inner_w);
            c.text(card.x + md, y, cap, th.dim, &s, TextStyle::Regular);
            y += hint_h;
        }
        if let Some(l) = self.list.as_mut() {
            l.draw(c, th, m, Rect::new(card.x + md, y + sm / 2.0, inner_w, list_h));
            y += list_h + sm;
        }
        let btns = self.buttons();
        if !btns.is_empty() {
            let specs: Vec<ButtonSpec> = btns.iter().map(|(l, a, p)| ButtonSpec::new(l, *a, *p)).collect();
            widgets::button_flow(c, th, m, Rect::new(card.x + md, y, inner_w, buttons_h), &specs);
        }
        h
    }
}

#[cfg(test)]
#[path = "askcard_tests.rs"]
mod tests;
