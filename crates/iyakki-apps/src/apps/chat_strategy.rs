//! The Strategy picker of the AI IDE chat panel (D-IDE-STRATEGY-1): `Strategy ▾` beside `Model ▾`, a chooser of the same kind as the model chooser
//! (Enter or click chooses, type to search, Esc closes) with five plain entries and one line each, and, for Hands-off, the checklist of what the person
//! pre-approves for this workspace, every box unticked, then one Apply that asks the question naming exactly what is granted.
//!
//! WHAT is here: only the picker's state, its keys and its drawing ([`StrategyPick`]). It decides nothing and writes nothing: the choice goes to the core
//! (`HandsOffFacet::strategy_propose`, then `decide` after the person's yes), the chat panel keeps the result.
//! WHY a module of its own: `chat.rs` is large; this is the one piece that is new.
//! HOW TO REMOVE: delete this file, `chat_strategy_tests.rs`, the `Strategy ▾` button and the `strat_*` fields of `ChatApp`.

use iyakki_agent_api::{StrategyBoxes, StrategyInfo};
use iyakki_shared::strategy::Strategy;

use crate::gfx::{Face, Gfx};
use crate::ui::{Event, Key, DIM, MUTED, OK, R, TEXT};

/// The click ids of the picker (above the model chooser's, which are 1_448_9xx).
pub const CLOSE_TAB: usize = 1_448_800;
pub const SCRIM_TAB: usize = 1_448_801;
pub const PANEL_TAB: usize = 1_448_802;
pub const APPLY_TAB: usize = 1_448_803;
pub const CANCEL_TAB: usize = 1_448_804;
/// The Allow and Deny buttons of the question.
pub const ALLOW_TAB: usize = 1_448_805;
pub const DENY_TAB: usize = 1_448_806;
/// The button in the control row that opens the picker, and the one that stops Hands-off.
pub const OPEN_TAB: usize = 49_905;
pub const STOP_TAB: usize = 49_906;

/// The panel's widest share on a big screen (logical px), like the model chooser's.
const MAX_WIDTH: f32 = 560.0;

/// What a key or click did.
#[derive(Debug, PartialEq)]
pub enum Out {
    Stay,
    Close,
    /// A strategy without boxes was chosen.
    Choose(Strategy),
    /// Apply was pressed on the Hands-off checklist.
    Apply(StrategyBoxes),
    /// The question's answer.
    Answer(bool),
}

/// One line of the checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    /// A heading in plain words.
    Head(String),
    /// A box: `group` and the name it stands for (a secret, a computer, a remote), or the group's own box.
    Check { group: Group, name: String, label: String, on: bool },
    /// The typed address blocks of the package mirrors.
    Mirrors,
    Apply,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Secret,
    Ssh,
    Remote,
    Destructive,
    Teardown,
}

/// The question the person must answer (nothing has changed yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub call: String,
    pub summary: String,
    pub strategy: Strategy,
}

#[derive(Clone, Debug)]
enum Step {
    List,
    Boxes { lines: Vec<Line>, cursor: usize, mirrors: String },
    Asked(Question),
}

pub struct StrategyPick {
    info: StrategyInfo,
    current: Strategy,
    query: String,
    sel: usize,
    step: Step,
    /// A refusal in words, shown under the title.
    pub note: String,
}

fn matches(s: Strategy, q: &str) -> bool {
    let q = q.to_lowercase();
    q.is_empty() || s.label().to_lowercase().contains(&q) || s.blurb().to_lowercase().contains(&q)
}

impl StrategyPick {
    pub fn new(info: StrategyInfo, current: Strategy) -> StrategyPick {
        let sel = Strategy::ALL.iter().position(|s| *s == current).unwrap_or(0);
        StrategyPick { info, current, query: String::new(), sel, step: Step::List, note: String::new() }
    }

    /// The strategies the search leaves.
    pub fn shown(&self) -> Vec<Strategy> {
        Strategy::ALL.into_iter().filter(|s| matches(*s, &self.query)).collect()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn in_boxes(&self) -> bool {
        matches!(self.step, Step::Boxes { .. })
    }

    pub fn question(&self) -> Option<&Question> {
        match &self.step {
            Step::Asked(q) => Some(q),
            _ => None,
        }
    }

    /// The boxes ticked now (every one off until the person ticks it).
    pub fn boxes(&self) -> StrategyBoxes {
        let Step::Boxes { lines, mirrors, .. } = &self.step else { return StrategyBoxes::default() };
        let mut b = StrategyBoxes::default();
        for l in lines {
            if let Line::Check { group, name, on: true, .. } = l {
                match group {
                    Group::Secret => b.secrets.push(name.clone()),
                    Group::Ssh => b.ssh_hosts.push(name.clone()),
                    Group::Remote => b.git_remotes.push(name.clone()),
                    Group::Destructive => b.destructive = true,
                    Group::Teardown => b.teardown = true,
                }
            }
        }
        b.package_mirrors = mirrors.split([',', ' ']).map(str::trim).filter(|m| !m.is_empty()).map(str::to_string).collect();
        b
    }

    /// The checklist of Hands-off, every box unticked.
    fn open_boxes(&mut self) {
        let mut lines = vec![Line::Head("Secrets".into())];
        if self.info.vault_names.is_empty() {
            lines.push(Line::Head("  none".into()));
        }
        for n in &self.info.vault_names {
            lines.push(Line::Check { group: Group::Secret, name: n.clone(), label: n.clone(), on: false });
        }
        lines.push(Line::Head("ssh to".into()));
        if self.info.machines.is_empty() {
            lines.push(Line::Head("  none".into()));
        }
        for n in &self.info.machines {
            lines.push(Line::Check { group: Group::Ssh, name: n.clone(), label: n.clone(), on: false });
        }
        lines.push(Line::Head("git push to".into()));
        if self.info.remotes.is_empty() {
            lines.push(Line::Head("  none".into()));
        }
        for n in &self.info.remotes {
            lines.push(Line::Check { group: Group::Remote, name: n.clone(), label: n.clone(), on: false });
        }
        lines.push(Line::Check { group: Group::Destructive, name: String::new(), label: "Change files in the workspace folder".into(), on: false });
        lines.push(Line::Head("Package mirrors".into()));
        lines.push(Line::Mirrors);
        lines.push(Line::Check { group: Group::Teardown, name: String::new(), label: format!("Teardown in {}", self.info.namespace), on: false });
        lines.push(Line::Apply);
        lines.push(Line::Cancel);
        let cursor = lines.iter().position(|l| !matches!(l, Line::Head(_))).unwrap_or(0);
        self.step = Step::Boxes { lines, cursor, mirrors: String::new() };
    }

    /// Show the question the core asked (nothing has changed yet).
    pub fn ask(&mut self, q: Question) {
        self.step = Step::Asked(q);
    }

    /// The core refused: the sentence, and the person is back on the list.
    pub fn refused(&mut self, why: &str) {
        self.note = why.to_string();
        self.step = Step::List;
    }

    fn pick(&mut self, s: Strategy) -> Out {
        if s == Strategy::HandsOff {
            self.open_boxes();
            return Out::Stay;
        }
        Out::Choose(s)
    }

    fn step_cursor(lines: &[Line], from: usize, down: bool) -> usize {
        let n = lines.len();
        let mut i = from;
        for _ in 0..n {
            i = if down { (i + 1) % n } else { (i + n - 1) % n };
            if !matches!(lines[i], Line::Head(_)) {
                return i;
            }
        }
        from
    }

    fn toggle(&mut self, at: usize) {
        if let Step::Boxes { lines, cursor, .. } = &mut self.step {
            if let Some(Line::Check { on, .. }) = lines.get_mut(at) {
                *on = !*on;
            }
            *cursor = at;
        }
    }

    pub fn key(&mut self, ev: &Event) -> Out {
        match ev {
            Event::Tab(t) if *t == CLOSE_TAB || *t == SCRIM_TAB => return Out::Close,
            Event::Tab(t) if *t == PANEL_TAB => return Out::Stay,
            _ => {}
        }
        match &mut self.step {
            Step::Asked(_) => match ev {
                Event::Tab(ALLOW_TAB) | Event::Key(Key::Enter) | Event::Key(Key::Char('y')) => Out::Answer(true),
                Event::Tab(DENY_TAB) | Event::Key(Key::Esc) | Event::Key(Key::Char('n')) => Out::Answer(false),
                _ => Out::Stay,
            },
            Step::Boxes { lines, cursor, mirrors } => {
                let on_mirrors = matches!(lines.get(*cursor), Some(Line::Mirrors));
                match ev {
                    Event::Key(Key::Esc) | Event::Tab(CANCEL_TAB) => {
                        self.step = Step::List;
                        Out::Stay
                    }
                    Event::Tab(APPLY_TAB) => Out::Apply(self.boxes()),
                    Event::Key(Key::Up) => {
                        *cursor = Self::step_cursor(lines, *cursor, false);
                        Out::Stay
                    }
                    Event::Key(Key::Down) | Event::Key(Key::Tab) => {
                        *cursor = Self::step_cursor(lines, *cursor, true);
                        Out::Stay
                    }
                    Event::Key(Key::Char(c)) if on_mirrors && !c.is_control() => {
                        mirrors.push(*c);
                        Out::Stay
                    }
                    Event::Paste(t) if on_mirrors => {
                        mirrors.push_str(&t.replace(['\n', '\r'], " "));
                        Out::Stay
                    }
                    Event::Key(Key::Backspace) if on_mirrors => {
                        mirrors.pop();
                        Out::Stay
                    }
                    Event::Key(Key::Char(' ')) => {
                        let at = *cursor;
                        self.toggle(at);
                        Out::Stay
                    }
                    Event::Row(i) => {
                        let i = *i;
                        match lines.get(i) {
                            Some(Line::Apply) => Out::Apply(self.boxes()),
                            Some(Line::Cancel) => {
                                self.step = Step::List;
                                Out::Stay
                            }
                            Some(Line::Check { .. }) => {
                                self.toggle(i);
                                Out::Stay
                            }
                            Some(Line::Mirrors) => {
                                *cursor = i;
                                Out::Stay
                            }
                            _ => Out::Stay,
                        }
                    }
                    Event::Key(Key::Enter) => match lines.get(*cursor) {
                        Some(Line::Apply) => Out::Apply(self.boxes()),
                        Some(Line::Cancel) => {
                            self.step = Step::List;
                            Out::Stay
                        }
                        Some(Line::Check { .. }) => {
                            let at = *cursor;
                            self.toggle(at);
                            Out::Stay
                        }
                        _ => Out::Stay,
                    },
                    _ => Out::Stay,
                }
            }
            Step::List => {
                let shown = self.shown();
                let last = shown.len().saturating_sub(1);
                match ev {
                    Event::Key(Key::Esc) if !self.query.is_empty() => {
                        self.query.clear();
                        self.sel = 0;
                        Out::Stay
                    }
                    Event::Key(Key::Esc) => Out::Close,
                    Event::Key(Key::Up) => {
                        self.sel = self.sel.saturating_sub(1);
                        Out::Stay
                    }
                    Event::Key(Key::Down) => {
                        self.sel = (self.sel + 1).min(last);
                        Out::Stay
                    }
                    Event::Key(Key::Home) => {
                        self.sel = 0;
                        Out::Stay
                    }
                    Event::Key(Key::End) => {
                        self.sel = last;
                        Out::Stay
                    }
                    Event::Key(Key::Char(c)) if !c.is_control() => {
                        self.query.push(*c);
                        self.sel = 0;
                        Out::Stay
                    }
                    Event::Paste(t) => {
                        self.query.push_str(&t.replace(['\n', '\r'], " "));
                        self.sel = 0;
                        Out::Stay
                    }
                    Event::Key(Key::Backspace) => {
                        self.query.pop();
                        self.sel = 0;
                        Out::Stay
                    }
                    Event::Row(i) if *i < shown.len() => {
                        self.sel = *i;
                        self.pick(shown[*i])
                    }
                    Event::Key(Key::Enter) => match shown.get(self.sel) {
                        Some(s) => self.pick(*s),
                        None => Out::Stay,
                    },
                    _ => Out::Stay,
                }
            }
        }
    }

    pub fn current(&self) -> Strategy {
        self.current
    }

    /// The panel over `area` in device px: at most [`MAX_WIDTH`] wide, the same shape as the model chooser's.
    pub fn panel(area: R, s: f32) -> R {
        if area.w / s < 600.0 {
            let g = 16.0 * s;
            return R::new(area.x + g, area.y + 8.0 * s, area.w - 2.0 * g, area.h - 24.0 * s);
        }
        let w = (area.w - 48.0 * s).min(MAX_WIDTH * s);
        let h = (area.h * 0.8).max(area.h.min(300.0 * s));
        R::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h)
    }

    pub fn draw(&self, g: &mut Gfx, area: R, s: f32, accent: [u8; 4]) {
        g.clear_hits();
        g.hit(area, Event::Tab(SCRIM_TAB), "outside the chooser");
        let p = Self::panel(area, s);
        g.rrect(p.x, p.y, p.w, p.h, 16.0 * s, crate::fx::PANEL);
        g.rrect_outline(p.x, p.y, p.w, p.h, 16.0 * s, 1.5 * s, accent);
        g.hit(p, Event::Tab(PANEL_TAB), "panel");
        let (cs, cw) = (44.0 * s, g.text_width(14.0 * s, "Close", Face::Bold) + 24.0 * s);
        let (cx, cy) = (p.x + p.w - cw - 8.0 * s, p.y + 8.0 * s);
        g.rrect(cx, cy, cw, cs, 10.0 * s, crate::ui::CARD);
        g.text(cx + 12.0 * s, cy + (cs - 14.0 * s) / 2.0, 14.0 * s, TEXT, "Close", Face::Bold);
        g.hit(R::new(cx, cy, cw, cs), Event::Tab(CLOSE_TAB), "Close");
        let title = match &self.step {
            Step::List => "Strategy",
            Step::Boxes { .. } => "Hands-off",
            Step::Asked(_) => "Allow?",
        };
        let title = g.fit(18.0 * s, title, Face::Bold, p.w - 40.0 * s - cw - 8.0 * s);
        g.text(p.x + 20.0 * s, p.y + 14.0 * s, 18.0 * s, TEXT, &title, Face::Bold);
        let hint = match &self.step {
            Step::List if self.query.is_empty() => String::new(),
            Step::List => format!("Search: {}▏", self.query),
            Step::Boxes { .. } => String::new(),
            Step::Asked(_) => String::new(),
        };
        let hint = g.fit(13.0 * s, &hint, Face::Sans, p.w - 40.0 * s);
        g.text(p.x + 20.0 * s, p.y + 40.0 * s, 13.0 * s, MUTED, &hint, Face::Sans);
        if !self.note.is_empty() {
            let note = g.fit(13.0 * s, &self.note, Face::Sans, p.w - 40.0 * s);
            g.text(p.x + 20.0 * s, p.y + 58.0 * s, 13.0 * s, crate::ui::ERR, &note, Face::Sans);
        }
        let (top, rh) = (p.y + 78.0 * s, 44.0 * s);
        match &self.step {
            Step::List => {
                let shown = self.shown();
                if shown.is_empty() {
                    g.text(p.x + 24.0 * s, top + 6.0 * s, 14.0 * s, DIM, &"No match".to_string(), Face::Sans);
                }
                for (i, st) in shown.iter().enumerate() {
                    let y = top + i as f32 * rh;
                    if y + rh > p.y + p.h {
                        break;
                    }
                    if i == self.sel {
                        g.rrect(p.x + 12.0 * s, y, p.w - 24.0 * s, rh - 4.0 * s, 10.0 * s, crate::ui::CARD_SEL);
                    }
                    g.hit(R::new(p.x + 12.0 * s, y, p.w - 24.0 * s, rh - 4.0 * s), Event::Row(i), &format!("{}: {}", st.label(), st.blurb()));
                    let mark = if *st == self.current { "✓ " } else { "" };
                    let name = g.fit(15.0 * s, &format!("{mark}{}", st.label()), Face::Bold, p.w - 48.0 * s);
                    g.text(p.x + 24.0 * s, y + 4.0 * s, 15.0 * s, TEXT, &name, Face::Bold);
                    let blurb = g.fit(12.0 * s, st.blurb(), Face::Sans, p.w - 48.0 * s);
                    g.text(p.x + 24.0 * s, y + 22.0 * s, 12.0 * s, DIM, &blurb, Face::Sans);
                }
            }
            Step::Boxes { lines, cursor, mirrors } => {
                let (lh, bottom) = (30.0 * s, p.y + p.h - 12.0 * s);
                let rows = (((bottom - top) / lh) as usize).max(1);
                let first = cursor.saturating_sub(rows - 1).min(lines.len().saturating_sub(rows));
                for (i, l) in lines.iter().enumerate().skip(first).take(rows) {
                    let y = top + (i - first) as f32 * lh;
                    let r = R::new(p.x + 12.0 * s, y, p.w - 24.0 * s, lh - 2.0 * s);
                    if i == *cursor && !matches!(l, Line::Head(_)) {
                        g.rrect(r.x, r.y, r.w, r.h, 8.0 * s, crate::ui::CARD_SEL);
                    }
                    match l {
                        Line::Head(t) => {
                            let t = g.fit(12.0 * s, t, Face::Bold, p.w - 48.0 * s);
                            g.text(p.x + 24.0 * s, y + 8.0 * s, 12.0 * s, DIM, &t, Face::Bold);
                        }
                        Line::Check { label, on, .. } => {
                            g.hit(r, Event::Row(i), &format!("{} {}", if *on { "ticked" } else { "unticked" }, label));
                            g.text(p.x + 28.0 * s, y + 6.0 * s, 15.0 * s, if *on { OK } else { MUTED }, if *on { "☑" } else { "☐" }, Face::Sans);
                            let t = g.fit(14.0 * s, label, Face::Sans, p.w - 90.0 * s);
                            g.text(p.x + 56.0 * s, y + 7.0 * s, 14.0 * s, TEXT, &t, Face::Sans);
                        }
                        Line::Mirrors => {
                            g.hit(r, Event::Row(i), "package mirror address blocks");
                            let t = if mirrors.is_empty() && *cursor != i { "10.43.0.20/32".to_string() } else { format!("{mirrors}{}", if *cursor == i { "▏" } else { "" }) };
                            let t = g.fit(14.0 * s, &t, Face::Sans, p.w - 90.0 * s);
                            g.text(p.x + 56.0 * s, y + 7.0 * s, 14.0 * s, if mirrors.is_empty() { DIM } else { TEXT }, &t, Face::Sans);
                        }
                        Line::Apply => {
                            g.hit(r, Event::Tab(APPLY_TAB), "Apply");
                            g.text(p.x + 28.0 * s, y + 7.0 * s, 14.0 * s, accent, "Apply", Face::Bold);
                        }
                        Line::Cancel => {
                            g.hit(r, Event::Tab(CANCEL_TAB), "Back");
                            g.text(p.x + 28.0 * s, y + 7.0 * s, 14.0 * s, MUTED, "Back", Face::Bold);
                        }
                    }
                }
            }
            Step::Asked(q) => {
                let lines = wrap(g, 14.0 * s, &q.summary, p.w - 48.0 * s);
                for (i, l) in lines.iter().enumerate() {
                    let y = top + i as f32 * 20.0 * s;
                    if y + 120.0 * s > p.y + p.h {
                        break;
                    }
                    g.text(p.x + 24.0 * s, y, 14.0 * s, TEXT, l, Face::Sans);
                }
                let by = p.y + p.h - 64.0 * s;
                let aw = g.text_width(15.0 * s, "Allow", Face::Bold) + 32.0 * s;
                g.rrect(p.x + 24.0 * s, by, aw, 44.0 * s, 10.0 * s, crate::fx::mix(crate::ui::FIELD, OK, 0.25));
                g.text(p.x + 40.0 * s, by + 14.0 * s, 15.0 * s, OK, "Allow", Face::Bold);
                g.hit(R::new(p.x + 24.0 * s, by, aw, 44.0 * s), Event::Tab(ALLOW_TAB), "Allow");
                let dx = p.x + 24.0 * s + aw + 12.0 * s;
                let dw = g.text_width(15.0 * s, "Deny", Face::Bold) + 32.0 * s;
                g.rrect(dx, by, dw, 44.0 * s, 10.0 * s, crate::ui::CARD);
                g.text(dx + 16.0 * s, by + 14.0 * s, 15.0 * s, TEXT, "Deny", Face::Bold);
                g.hit(R::new(dx, by, dw, 44.0 * s), Event::Tab(DENY_TAB), "Deny");
            }
        }
    }
}

/// Words cut into lines that fit `w`.
fn wrap(g: &mut Gfx, size: f32, text: &str, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || g.text_width(size, &next, Face::Sans) <= w {
            cur = next;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
#[path = "chat_strategy_tests.rs"]
mod tests;
