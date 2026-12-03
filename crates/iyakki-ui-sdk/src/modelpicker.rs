//! F-SDK-8304, F-SDK-7490, F-SDK-8900, F-SDK-5700: the model chooser as ONE widget any app embeds (the AI IDE's assistant, Settings' agents page, the Chat app's
//! own copy will move onto it): the tree of [`crate::modeltree`] with the vendor chips (All, Claude, GPT, Gemini, Local), a search field, a Cancel button, the
//! full name of the model under the cursor wrapped on lines of its own (provider, name, context size, cost: never cut to "Claude ..."), the models that need a
//! sign in in a group apart that is not chosen and says why, and keys (Up and Down, Left and Right fold, Enter chooses, Esc clears the filter and then closes,
//! Tab steps the chips; the app passes Ctrl+1 to Ctrl+5 to [`ModelPicker::vendor_chip`]).
//!
//! The widget keeps no model: the app opens it with the core's choices and takes the pick with [`ModelPicker::take_pick`]. It owns the action numbers
//! `base .. base + ACTIONS`. HOW TO REMOVE: delete this file, `modelpicker_tests.rs` and their two `mod` lines; the apps keep their own choosers.

use crate::assistant::Choice;
use crate::canvas::{fit, Canvas, TextStyle};
use crate::chatview::wrap;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::listview::{Select, ACTIONS as TREE_ACTIONS};
use crate::modeltree::{model_nodes_named, typed_label, DEFAULT_ROW, SETTINGS_ROW, VENDORS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::treeview::TreeView;
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// The action numbers the widget owns from its base: the tree's, then the five vendor chips and Cancel.
pub const ACTIONS: u32 = TREE_ACTIONS + 8;

/// From this text size factor the chooser leaves out its heading and hint (the chips and the tree need the room).
pub const COMPACT_TEXT_SCALE: f32 = 2.0;

/// What the person picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The choice with this id (the first choice is the core's default: its id comes back for the `Settings model` row).
    Choice(String),
    /// The row that asks for Settings, Models.
    Settings,
}

pub struct ModelPicker {
    tree: TreeView,
    base: u32,
    open: bool,
    ids: Vec<String>,
    labels: Vec<String>,
    picked: Option<Pick>,
    note: String,
}

impl ModelPicker {
    pub fn new(base: u32) -> ModelPicker {
        ModelPicker { tree: TreeView::new(base, Select::Single), base, open: false, ids: Vec::new(), labels: Vec::new(), picked: None, note: String::new() }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// The line the chooser says when a row cannot be chosen (a model that needs a sign in); empty otherwise.
    pub fn note(&self) -> &str {
        &self.note
    }

    /// Open the chooser over the core's choices; `at` is the one in use (its group is open and it is marked). No choices: it stays shut and says so in the note.
    pub fn open(&mut self, choices: &[Choice], at: usize) -> bool {
        self.open_named(choices, at, "Settings model", true)
    }

    /// [`ModelPicker::open`] with the words of the first row and whether the row that opens Settings, Models is there (not inside Settings itself).
    pub fn open_named(&mut self, choices: &[Choice], at: usize, default_label: &str, settings_row: bool) -> bool {
        if choices.is_empty() {
            self.note = "No models are offered here. Open Settings, Models to add one.".into();
            return false;
        }
        let (nodes, open) = model_nodes_named(choices, at, default_label, settings_row);
        self.tree.set_roots(nodes);
        self.tree.pick.set_filter("");
        self.tree.collapse_all();
        if let Some(g) = open {
            self.tree.expand(&g);
        }
        // the cursor starts on the model in use (its group is open), else on the first row
        if !self.tree.cursor_to(&at.to_string()) {
            self.tree.cursor_to(DEFAULT_ROW);
        }
        self.ids = choices.iter().map(|c| c.id.clone()).collect();
        self.labels = choices.iter().map(typed_label).collect();
        self.picked = None;
        self.note.clear();
        self.open = true;
        true
    }

    /// The pick since the last call (the chooser has closed itself when there is one).
    pub fn take_pick(&mut self) -> Option<Pick> {
        self.picked.take()
    }

    /// Row `id` of the tree was used.
    fn use_row(&mut self, id: &str) {
        if id.starts_with("g/") {
            return; // a group only folds or opens: the tree did that
        }
        if id.starts_with("signin/") {
            self.note = "Sign in first to use that model.".into();
            return;
        }
        if id == SETTINGS_ROW {
            self.picked = Some(Pick::Settings);
            self.open = false;
            return;
        }
        let index = if id == DEFAULT_ROW { Some(0) } else { id.parse::<usize>().ok() };
        if let Some(c) = index.and_then(|i| self.ids.get(i)) {
            self.picked = Some(Pick::Choice(c.clone()));
            self.open = false;
        }
    }

    /// Ctrl+1 to Ctrl+5 (the app sees the chord): the vendor chip `i` (0 is All).
    pub fn vendor_chip(&mut self, i: usize) {
        if self.open {
            self.set_vendor(i);
        }
    }

    fn set_vendor(&mut self, i: usize) {
        if let Some((_, f)) = VENDORS.get(i) {
            self.tree.set_filter(f);
        }
    }

    fn next_vendor(&mut self) {
        let now = self.tree.pick.filter().to_lowercase();
        let at = VENDORS.iter().position(|(_, f)| *f == now).unwrap_or(0);
        self.set_vendor((at + 1) % VENDORS.len());
    }

    /// A key while the chooser is open. True: it was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        if !self.open {
            return false;
        }
        match k {
            UiKey::Esc if self.tree.pick.filter().is_empty() => self.open = false,
            UiKey::Tab => self.next_vendor(),
            k => {
                self.tree.key(k);
                if let Some(id) = self.tree.take_activated() {
                    self.use_row(&id);
                }
            }
        }
        true
    }

    /// Typing narrows the tree; the cursor goes to the first model that matches (Enter then chooses it).
    pub fn text(&mut self, t: &str) {
        if self.open {
            self.tree.text(t);
            self.tree.cursor_to_first_leaf();
        }
    }

    pub fn wheel(&mut self, n: i32) {
        if self.open {
            self.tree.wheel(n);
        }
    }

    /// A tap or click on one of the widget's regions. True: it was ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let rel = a - self.base;
        if self.tree.owns(a) {
            self.tree.action(a);
            if let Some(id) = self.tree.take_activated() {
                self.use_row(&id);
            }
        } else if rel == TREE_ACTIONS + VENDORS.len() as u32 {
            self.open = false; // Cancel
        } else if rel >= TREE_ACTIONS && ((rel - TREE_ACTIONS) as usize) < VENDORS.len() {
            self.set_vendor((rel - TREE_ACTIONS) as usize);
        }
        true
    }

    /// Draw the chooser over `area`: heading and hint (not at a large text size), the chips and Cancel, the tree, and under it the name of the model under the
    /// cursor written out in full.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let small = m.size(TypeRole::Small);
        let mut below = 0.0;
        if m.text_scale < COMPACT_TEXT_SCALE {
            for line in ["Choose the model for the next message", "Type to search \u{b7} Enter or a tap chooses \u{b7} Esc closes"] {
                let s = fit(c, small, line, TextStyle::Regular, area.w);
                c.text(area.x, area.y + below, small, th.muted, &s, TextStyle::Regular);
                below += m.leading(small) + xs;
            }
        }
        let now = self.tree.pick.filter().to_lowercase();
        let mut specs: Vec<ButtonSpec> = VENDORS.iter().enumerate().map(|(i, (word, f))| {
            let on = now == *f;
            ButtonSpec { variant: Some(if on { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(word, self.base + TREE_ACTIONS + i as u32, on) }
        }).collect();
        specs.push(ButtonSpec { variant: Some(ButtonVariant::Tonal), ..ButtonSpec::new("Cancel", self.base + TREE_ACTIONS + VENDORS.len() as u32, false) });
        let end = widgets::button_flow(c, th, m, Rect::new(area.x, area.y + below, area.w, (area.h - below).max(0.0)), &specs);
        below = (end.bottom - area.y).max(below) + sm;
        // the full name under the cursor, wrapped, one line for each detail
        let label = self.tree.cursor_id().and_then(|id| id.parse::<usize>().ok()).and_then(|i| self.labels.get(i).cloned()).unwrap_or_default();
        let mut lines: Vec<String> = Vec::new();
        for part in label.split(" \u{b7} ").filter(|x| !x.trim().is_empty()) {
            lines.extend(wrap(c, small, TextStyle::Regular, part, area.w));
        }
        if !self.note.is_empty() {
            lines.push(self.note.clone());
        }
        let strip = (lines.len() as f32 * m.leading(small) + xs).min((area.h - below) * 0.45);
        let tree_h = (area.h - below - strip).max(0.0);
        self.tree.draw(c, th, m, Rect::new(area.x, area.y + below, area.w, tree_h));
        let mut ly = area.y + below + tree_h + xs;
        for l in &lines {
            c.text(area.x + sm, ly, small, th.text, l, TextStyle::Regular);
            ly += m.leading(small);
        }
    }
}
