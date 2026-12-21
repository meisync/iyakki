//! The phone's FEATURE BROWSER screens (EXPERIMENTAL, F-MOB-188): the computer's feature matrix as pages of rows with a status filter, one row's
//! facts in plain words, and Run or Open where the computer offers a call. Run asks AGAIN before it goes (a deliberate second press) and the
//! computer asks its own approval after that; the phone says in words when its device lacks the control scope. Every answer comes from
//! [`RemoteBrowse`] and never waits.

use crate::features::PAGE;
use crate::remote_browse::{RemoteBrowse, Seen};
use crate::scope::Scope;
use crate::screens::{fits, header, line_room, lines, list, wrap, ASKING};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::widgets::ButtonSpec;

const A_BACK: u32 = 0;
const A_FILTER: u32 = 1;
const A_NEXT: u32 = 2;
const A_PREV: u32 = 3;
const A_RUN: u32 = 4;
const A_YES: u32 = 5;
const A_NO: u32 = 6;
const A_ROW0: u32 = 8;
pub const MAX_ROWS: u32 = 64;
pub const ACTIONS: u32 = A_ROW0 + MAX_ROWS;

/// The status filters in the order the button cycles: the word the call takes and the label.
const FILTERS: [(&str, &str); 5] = [("", "All"), ("planned", "Planned"), ("partial", "Partial"), ("done", "Done"), ("manual", "Needs a person")];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    List,
    Row(String),
    Confirm(String, String),
}

pub struct FeaturesApp {
    net: RemoteBrowse,
    base: u32,
    screen: Screen,
    filter: usize,
    offset: usize,
    scroll: usize,
}

impl FeaturesApp {
    pub fn new(net: RemoteBrowse, action_base: u32) -> FeaturesApp {
        FeaturesApp { net, base: action_base, screen: Screen::List, filter: 0, offset: 0, scroll: 0 }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    pub fn at(&self) -> String {
        match &self.screen {
            Screen::List => format!("list {}", FILTERS[self.filter].1),
            Screen::Row(id) => format!("row {id}"),
            Screen::Confirm(id, _) => format!("confirm {id}"),
        }
    }

    pub fn back(&mut self) -> bool {
        match self.screen.clone() {
            Screen::List => false,
            Screen::Row(_) => {
                self.screen = Screen::List;
                self.scroll = 0;
                true
            }
            Screen::Confirm(id, _) => {
                self.screen = Screen::Row(id);
                true
            }
        }
    }

    pub fn key(&mut self, k: UiKey) -> bool {
        match k {
            UiKey::Esc | UiKey::Backspace => self.back(),
            UiKey::Down => {
                self.scroll += 1;
                true
            }
            UiKey::Up => {
                self.scroll = self.scroll.saturating_sub(1);
                true
            }
            _ => false,
        }
    }

    pub fn wheel(&mut self, n: i32) {
        self.scroll = if n < 0 { self.scroll.saturating_sub(n.unsigned_abs() as usize) } else { self.scroll + n as usize };
    }

    fn status(&self) -> &'static str {
        FILTERS[self.filter].0
    }

    pub fn action(&mut self, a: u32) {
        let a = a - self.base;
        match a {
            A_BACK => {
                self.back();
            }
            A_FILTER => {
                self.filter = (self.filter + 1) % FILTERS.len();
                self.offset = 0;
                self.scroll = 0;
            }
            A_NEXT => {
                self.offset += PAGE;
                self.scroll = 0;
            }
            A_PREV => {
                self.offset = self.offset.saturating_sub(PAGE);
                self.scroll = 0;
            }
            A_RUN => {
                if let Screen::Row(id) = self.screen.clone() {
                    if let Seen::Said(r) = self.net.row(&id) {
                        if !r.action.is_empty() && self.net.can_act() {
                            self.net.clear_act();
                            self.screen = Screen::Confirm(id, r.action);
                        }
                    }
                }
            }
            A_YES => {
                if let Screen::Confirm(id, _) = self.screen.clone() {
                    let _ = self.net.act(&id);
                    self.screen = Screen::Row(id);
                }
            }
            A_NO => {
                self.back();
            }
            row if row >= A_ROW0 => {
                let i = (row - A_ROW0) as usize + self.scroll;
                if let Seen::Said(p) = self.net.page(self.status(), "", "", self.offset) {
                    if let Some(r) = p.rows.get(i) {
                        self.net.clear_act();
                        self.screen = Screen::Row(r.id.clone());
                        self.scroll = 0;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let b = self.base;
        match self.screen.clone() {
            Screen::List => {
                let seen = self.net.page(self.status(), "", "", self.offset);
                let filter_label = format!("Filter: {}", FILTERS[self.filter].1);
                let mut specs = vec![ButtonSpec::new(&filter_label, b + A_FILTER, false)];
                if self.offset > 0 {
                    specs.push(ButtonSpec::new("Previous", b + A_PREV, false));
                }
                if let Seen::Said(p) = &seen {
                    if p.offset + p.rows.len() < p.total {
                        specs.push(ButtonSpec::new("Next", b + A_NEXT, false));
                    }
                }
                let (title, status) = match &seen {
                    Seen::Asking => ("Features".to_string(), ASKING.to_string()),
                    Seen::No(w) => ("Features".to_string(), w.clone()),
                    Seen::Said(p) => (format!("Features: {} found", p.total), if p.rows.is_empty() { "Nothing matches.".to_string() } else { String::new() }),
                };
                let y = header(c, th, m, area, &specs, &title, &status);
                if let Seen::Said(p) = seen {
                    self.scroll = self.scroll.min(p.rows.len().saturating_sub(1));
                    let rows: Vec<(String, u32)> = p.rows.iter().skip(self.scroll).take(MAX_ROWS as usize).enumerate().map(|(i, r)| (format!("{}  {}  {} {}/{}", r.id, r.title, r.status, r.implp, r.testp), b + A_ROW0 + i as u32)).collect();
                    list(c, th, m, area, y, &rows, 0);
                    let _ = fits(m, area, y);
                }
            }
            Screen::Row(id) => {
                let seen = self.net.row(&id);
                let (mut text, run): (Vec<String>, Option<String>) = match &seen {
                    Seen::Said(r) => {
                        let mut t = vec![r.words.clone(), format!("Manual: {}", r.manual), String::new()];
                        if !r.tests.is_empty() {
                            t.push("Tests:".into());
                            t.extend(r.tests.iter().map(|x| format!("  {x}")));
                            t.push(String::new());
                        }
                        t.push(r.notes.clone());
                        (t, (!r.action.is_empty()).then(|| r.action.clone()))
                    }
                    _ => (Vec::new(), None),
                };
                let mut specs = vec![ButtonSpec::new("List", b + A_BACK, false)];
                let mut note = String::new();
                if let Some(label) = &run {
                    if self.net.can_act() {
                        specs.push(ButtonSpec::new(label, b + A_RUN, true));
                    } else {
                        note = Scope::WorkControl.lacking().to_string();
                    }
                }
                if let Some(said) = self.net.last_act() {
                    note = format!("The computer says: {said}");
                }
                let title = match &seen {
                    Seen::Said(r) => format!("{}  {}", r.id, r.title),
                    _ => id.clone(),
                };
                let status = match &seen {
                    Seen::Asking => ASKING.to_string(),
                    Seen::No(w) => w.clone(),
                    Seen::Said(_) => String::new(),
                };
                let y = header(c, th, m, area, &specs, &title, &status);
                if matches!(seen, Seen::Said(_)) {
                    if !note.is_empty() {
                        // right after the status words, before the long text
                        text.insert(1, note.clone());
                    }
                    text = text.iter().flat_map(|t| wrap(c, m.size(TypeRole::Label), t, area.w)).collect();
                    self.scroll = self.scroll.min(text.len().saturating_sub(1));
                    lines(c, th, m, area, y, &text, self.scroll);
                    let _ = line_room(m, area, y);
                }
            }
            Screen::Confirm(id, label) => {
                let specs = [ButtonSpec::new("Yes, do it", b + A_YES, true), ButtonSpec::new("Cancel", b + A_NO, false)];
                let y = header(c, th, m, area, &specs, &format!("Ask the computer to {label}?"), "");
                let text = wrap(c, m.size(TypeRole::Label), &format!("{id}. The computer may ask the person there to allow it before anything runs."), area.w);
                lines(c, th, m, area, y, &text, 0);
            }
        }
    }
}
