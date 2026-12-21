//! F-SHELL-APPTREE (owner 2026-12-20): Shift+Super opens a switcher that shows the RUNNING apps as a tree, to switch quickly: the apps are the parents
//! and the instances each app lists (the tabs of the Browser, the files of the Editor, the sessions of the Terminal, the conversations of Chat) the
//! children. An app that lists none (or one) is a single row, so every existing app works as it is. This file is the model only (no drawing, no core):
//!
//! * [`RunningApp`] / [`InstanceInfo`]: what the host (the shell) reads from the running apps, per person; the CORE keeps the truth of what runs and the
//!   shell only asks the apps it holds (everything through the core).
//! * [`Switcher`]: the rows, the keys (Up/Down, Left/Right fold and unfold, Enter switch, Delete or X close, Esc leave, type to filter, `/` starts a
//!   filter that may begin with x), the clicks, and the card that asks before an instance with unsaved work is closed.
//! * [`words`], [`tool_specs`], [`run_tool`]: the chat tools `apps_running_tree` (free), `app_instance_focus` and `app_instance_close` (they ask; closing
//!   something with unsaved work needs `discard`).
//!
//! The pictures of the rows are `apppreview.rs`. HOW TO REMOVE: delete this file, `apptree_tests.rs`, `apppreview*.rs` and the `mod` lines in lib.rs.

use crate::assistant::ToolSpec;
use crate::toolargs::Args;
use std::collections::BTreeSet;

/// The shortcut of the switcher, as the shortcut registry and the F1 help page write it.
pub const SHORTCUT: &str = "Shift+Super";
/// The line of the F1 help page (any keyboard layout that reports the Super key as Meta or Logo works the same).
pub const HELP_LINE: &str = "Shift+Super · the running apps as a tree with their windows, tabs and files: Up/Down move, Right/Left open and fold, Enter switches, Delete or x closes (asks when work is unsaved), type to filter (a / first lets the filter begin with x), Esc leaves";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceInfo {
    pub id: String,
    pub title: String,
    /// Closing it would lose work (the app's own answer, the same as the Close card's).
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub app: String,
    pub title: String,
    /// The app in front (it is listed first by the host).
    pub current: bool,
    pub background: bool,
    /// What the app lists: none by default (one row), more than one makes the app a parent.
    pub instances: Vec<InstanceInfo>,
    /// The picture of this app is replaced by a lock (it shows secrets).
    pub private: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub app: String,
    /// `None`: the app itself.
    pub instance: Option<String>,
    pub title: String,
    pub note: String,
    pub depth: u8,
    pub expandable: bool,
    pub expanded: bool,
    pub current: bool,
    pub dirty: bool,
    pub private: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Delete,
    Esc,
    Backspace,
    Char(char),
}

/// The card that asks before something with unsaved work is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseAsk {
    pub app: String,
    pub instance: Option<String>,
    /// `Mail has unsaved work`.
    pub what: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Switch { app: String, instance: Option<String> },
    Close { app: String, instance: Option<String> },
    Ask(CloseAsk),
    Leave,
}

pub struct Switcher {
    apps: Vec<RunningApp>,
    open: BTreeSet<String>,
    cursor: usize,
    filter: String,
    /// A filter was started with `/` (x is typed, not a close).
    filtering: bool,
    ask: Option<CloseAsk>,
}

fn has(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(needle)
}

impl Switcher {
    pub fn new(apps: Vec<RunningApp>) -> Switcher {
        let open = apps.iter().filter(|a| a.current && a.instances.len() > 1).map(|a| a.app.clone()).collect();
        let mut s = Switcher { apps, open, cursor: 0, filter: String::new(), filtering: false, ask: None };
        s.cursor = s.rows().iter().position(|r| !r.current).unwrap_or(0);
        s
    }

    pub fn rows(&self) -> Vec<Row> {
        let f = self.filter.to_lowercase();
        let mut out = Vec::new();
        for a in &self.apps {
            let multi = a.instances.len() > 1;
            let app_hit = f.is_empty() || has(&a.title, &f) || has(&a.app, &f);
            let hits: Vec<&InstanceInfo> = a.instances.iter().filter(|i| f.is_empty() || app_hit || has(&i.title, &f)).collect();
            let inst_hit = !f.is_empty() && a.instances.iter().any(|i| has(&i.title, &f));
            if !(app_hit || inst_hit) {
                continue;
            }
            let expanded = multi && (!f.is_empty() && inst_hit || self.open.contains(&a.app));
            let one = a.instances.first().filter(|_| !multi);
            out.push(Row {
                app: a.app.clone(),
                instance: None,
                title: a.title.clone(),
                note: match (one, multi) {
                    (Some(i), _) => i.title.clone(),
                    (None, true) => format!("{} open", a.instances.len()),
                    _ => String::new(),
                },
                depth: 0,
                expandable: multi,
                expanded,
                current: a.current,
                dirty: a.instances.iter().any(|i| i.dirty),
                private: a.private,
            });
            if expanded {
                let shown: Vec<&InstanceInfo> = if f.is_empty() || app_hit && !inst_hit { a.instances.iter().collect() } else { hits.into_iter().filter(|i| has(&i.title, &f)).collect() };
                for i in shown {
                    out.push(Row { app: a.app.clone(), instance: Some(i.id.clone()), title: i.title.clone(), note: String::new(), depth: 1, expandable: false, expanded: false, current: false, dirty: i.dirty, private: a.private });
                }
            }
        }
        out
    }

    pub fn selected(&self) -> Option<Row> {
        self.rows().get(self.cursor).cloned()
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }

    pub fn ask_card(&self) -> Option<&CloseAsk> {
        self.ask.as_ref()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn cancel(&mut self) {
        self.ask = None;
    }

    /// The list changed under the open switcher (an instance closed, an app started): the cursor stays on the same row when it can.
    pub fn set_apps(&mut self, apps: Vec<RunningApp>) {
        let keep = self.selected().map(|r| (r.app, r.instance));
        self.apps = apps;
        let rows = self.rows();
        self.cursor = keep.and_then(|(a, i)| rows.iter().position(|r| r.app == a && r.instance == i)).unwrap_or_else(|| self.cursor.min(rows.len().saturating_sub(1)));
    }

    fn set_filter(&mut self, f: String) {
        self.filter = f;
        self.cursor = 0;
    }

    pub fn key(&mut self, k: TKey) -> Outcome {
        if let Some(card) = self.ask.clone() {
            return match k {
                TKey::Enter => {
                    self.ask = None;
                    Outcome::Close { app: card.app, instance: card.instance }
                }
                TKey::Esc => {
                    self.ask = None;
                    Outcome::None
                }
                _ => Outcome::None,
            };
        }
        let rows = self.rows();
        let n = rows.len();
        match k {
            TKey::Up if n > 0 => self.cursor = (self.cursor + n - 1) % n,
            TKey::Down if n > 0 => self.cursor = (self.cursor + 1) % n,
            TKey::Right => {
                if let Some(r) = rows.get(self.cursor).filter(|r| r.expandable) {
                    if r.expanded {
                        if self.cursor + 1 < n && rows[self.cursor + 1].depth == 1 {
                            self.cursor += 1;
                        }
                    } else {
                        self.open.insert(r.app.clone());
                    }
                }
            }
            TKey::Left => {
                if let Some(r) = rows.get(self.cursor) {
                    if r.depth == 1 {
                        self.cursor = rows[..self.cursor].iter().rposition(|p| p.depth == 0).unwrap_or(0);
                    } else if r.expanded {
                        self.open.remove(&r.app);
                    }
                }
            }
            TKey::Enter => return rows.get(self.cursor).map_or(Outcome::None, |r| Outcome::Switch { app: r.app.clone(), instance: r.instance.clone() }),
            TKey::Delete => return self.close_row(self.cursor),
            TKey::Esc => {
                if self.filter.is_empty() && !self.filtering {
                    return Outcome::Leave;
                }
                self.filtering = false;
                self.set_filter(String::new());
            }
            TKey::Backspace => {
                let mut f = self.filter.clone();
                f.pop();
                self.set_filter(f);
            }
            TKey::Char('x') if self.filter.is_empty() && !self.filtering => return self.close_row(self.cursor),
            TKey::Char('/') if self.filter.is_empty() && !self.filtering => self.filtering = true,
            TKey::Char(c) if !c.is_control() => {
                let mut f = self.filter.clone();
                f.push(c);
                self.set_filter(f);
            }
            _ => {}
        }
        Outcome::None
    }

    /// A click (or a tap of the pointer) on row `i`: switch to it.
    pub fn click(&mut self, i: usize) -> Outcome {
        if self.ask.is_some() {
            return Outcome::None;
        }
        match self.rows().get(i) {
            Some(r) => {
                self.cursor = i;
                Outcome::Switch { app: r.app.clone(), instance: r.instance.clone() }
            }
            None => Outcome::None,
        }
    }

    /// A click on the close mark of row `i`.
    pub fn click_close(&mut self, i: usize) -> Outcome {
        if self.ask.is_some() {
            return Outcome::None;
        }
        self.close_row(i)
    }

    fn close_row(&mut self, i: usize) -> Outcome {
        let rows = self.rows();
        let Some(r) = rows.get(i) else { return Outcome::None };
        self.cursor = i;
        if r.dirty {
            let what = match &r.instance {
                Some(_) => format!("{} has unsaved work", r.title),
                None => {
                    let names: Vec<String> = self.apps.iter().filter(|a| a.app == r.app).flat_map(|a| a.instances.iter().filter(|x| x.dirty).map(|x| x.title.clone())).collect();
                    format!("{} has unsaved work ({})", r.title, names.join(", "))
                }
            };
            let card = CloseAsk { app: r.app.clone(), instance: r.instance.clone(), what };
            self.ask = Some(card.clone());
            return Outcome::Ask(card);
        }
        Outcome::Close { app: r.app.clone(), instance: r.instance.clone() }
    }
}

/// The tree in words, for the chat tool: one line for each app, one for each instance of an app that lists several.
pub fn words(apps: &[RunningApp]) -> String {
    if apps.is_empty() {
        return "No apps are running.".into();
    }
    let mut out = Vec::new();
    for a in apps {
        let mut flags: Vec<String> = Vec::new();
        if a.current {
            flags.push("in front".into());
        }
        if a.background {
            flags.push("background".into());
        }
        let multi = a.instances.len() > 1;
        if let Some(i) = a.instances.first().filter(|_| !multi) {
            flags.push(i.title.clone());
            if i.dirty {
                flags.push("unsaved work".into());
            }
        }
        out.push(if flags.is_empty() { format!("{}: {}", a.app, a.title) } else { format!("{}: {} ({})", a.app, a.title, flags.join(", ")) });
        if multi {
            for i in &a.instances {
                out.push(format!("  {}/{}: {}{}", a.app, i.id, i.title, if i.dirty { " (unsaved work)" } else { "" }));
            }
        }
    }
    out.join("\n")
}

/// What the tools ask of the host (it owns the running apps).
pub trait Control {
    fn focus(&mut self, app: &str, instance: Option<&str>) -> Result<String, String>;
    fn close(&mut self, app: &str, instance: Option<&str>) -> Result<String, String>;
}

pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("apps_running_tree", "List the running apps as a tree: each app with its open instances (tabs, files, sessions, conversations) and which have unsaved work", "{\"type\":\"object\",\"properties\":{}}", false),
        ToolSpec::new("app_instance_focus", "Bring an app, or one instance of it, to the front (ids from apps_running_tree); the person is asked first", "{\"type\":\"object\",\"properties\":{\"app\":{\"type\":\"string\"},\"instance\":{\"type\":\"string\"}},\"required\":[\"app\"]}", true),
        ToolSpec::new("app_instance_close", "Close an app, or one instance of it. Something with unsaved work is closed only with discard true, after the person has agreed to lose it; the person is asked first", "{\"type\":\"object\",\"properties\":{\"app\":{\"type\":\"string\"},\"instance\":{\"type\":\"string\"},\"discard\":{\"type\":\"boolean\"}},\"required\":[\"app\"]}", true),
    ]
}

pub fn run_tool(apps: &[RunningApp], tool: &str, args: &str, ctl: &mut dyn Control) -> Result<String, String> {
    if !tool_specs().iter().any(|t| t.name == tool) {
        return Err(format!("{tool} is not a tool of the running apps"));
    }
    if tool == "apps_running_tree" {
        return Ok(words(apps));
    }
    let a = Args::parse(args)?;
    let id = a.str("app").ok_or("an app id is needed (see apps_running_tree)")?;
    let app = apps.iter().find(|x| x.app == id).ok_or_else(|| format!("{id} is not running (see apps_running_tree)"))?;
    let inst = a.str("instance").filter(|s| !s.is_empty());
    if let Some(i) = inst {
        if !app.instances.iter().any(|x| x.id == i) {
            return Err(format!("{id} has no instance {i} (see apps_running_tree)"));
        }
    }
    if tool == "app_instance_focus" {
        return ctl.focus(id, inst);
    }
    let lost: Vec<&str> = app.instances.iter().filter(|x| x.dirty && inst.is_none_or(|i| i == x.id)).map(|x| x.title.as_str()).collect();
    if !lost.is_empty() && a.bool("discard") != Some(true) {
        return Err(format!("{} has unsaved work ({}): ask the person, and close it only with discard true if they agree to lose it", id, lost.join(", ")));
    }
    ctl.close(id, inst)
}
