//! The phone's WORKSPACE BROWSER screens (EXPERIMENTAL, F-MOB-181): the computer's workspaces, the folders and text files of one, and its runs.
//! Every answer comes from [`RemoteBrowse`] (it never waits: `Asking the computer...` until the computer answers); this file keeps only where
//! the person is. Read only: nothing here changes a file or a run. A refusal of the computer is drawn as its own sentence.

use crate::remote_browse::{RemoteBrowse, Seen};
use crate::screens::{fits, header, line_room, lines, list, wrap, ASKING, NONE};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::widgets::ButtonSpec;

const A_BACK: u32 = 0;
const A_SPACES: u32 = 1;
const A_RUNS: u32 = 2;
const A_REFRESH: u32 = 3;
const A_ROW0: u32 = 8;
/// The most rows pressable at once.
pub const MAX_ROWS: u32 = 64;
/// How many action numbers the screens use from their base.
pub const ACTIONS: u32 = A_ROW0 + MAX_ROWS;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Spaces,
    Dir { space: String, path: String },
    File { space: String, path: String },
    Runs { space: String },
}

pub struct BrowseApp {
    net: RemoteBrowse,
    base: u32,
    screen: Screen,
    scroll: usize,
    room: usize,
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

fn size_words(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{} KB", n / 1024),
        _ => format!("{} MB", n / 1048576),
    }
}

impl BrowseApp {
    pub fn new(net: RemoteBrowse, action_base: u32) -> BrowseApp {
        BrowseApp { net, base: action_base, screen: Screen::Spaces, scroll: 0, room: 4 }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// The screen's name for tests and the page's state line.
    pub fn at(&self) -> String {
        match &self.screen {
            Screen::Spaces => "workspaces".into(),
            Screen::Dir { space, path } => format!("folder {space}/{path}"),
            Screen::File { space, path } => format!("file {space}/{path}"),
            Screen::Runs { space } => format!("runs {space}"),
        }
    }

    fn go(&mut self, s: Screen) {
        self.screen = s;
        self.scroll = 0;
    }

    /// One step back; false at the top (the shell leaves the tile).
    pub fn back(&mut self) -> bool {
        match self.screen.clone() {
            Screen::Spaces => false,
            Screen::Dir { space, path } => {
                if path.is_empty() {
                    self.go(Screen::Spaces);
                } else {
                    let up = path.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                    self.go(Screen::Dir { space, path: up });
                }
                true
            }
            Screen::File { space, path } => {
                let up = path.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                self.go(Screen::Dir { space, path: up });
                true
            }
            Screen::Runs { space } => {
                self.go(Screen::Dir { space, path: String::new() });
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

    pub fn action(&mut self, a: u32) {
        let a = a - self.base;
        match a {
            A_BACK => {
                self.back();
            }
            A_SPACES => self.go(Screen::Spaces),
            A_RUNS => {
                if let Screen::Dir { space, .. } | Screen::File { space, .. } = self.screen.clone() {
                    self.go(Screen::Runs { space });
                }
            }
            A_REFRESH => match self.screen.clone() {
                Screen::Spaces => self.net.refresh_spaces(),
                Screen::Dir { space, path } => self.net.refresh_dir(&space, &path),
                Screen::Runs { space } => self.net.refresh_runs(&space),
                Screen::File { .. } => {}
            },
            row if row >= A_ROW0 => self.press((row - A_ROW0) as usize + self.scroll),
            _ => {}
        }
    }

    /// The row at `i` of the list shown was pressed.
    fn press(&mut self, i: usize) {
        match self.screen.clone() {
            Screen::Spaces => {
                if let Seen::Said(v) = self.net.spaces() {
                    if let Some(w) = v.get(i) {
                        self.go(Screen::Dir { space: w.session.clone(), path: String::new() });
                    }
                }
            }
            Screen::Dir { space, path } => {
                if let Seen::Said(l) = self.net.dir(&space, &path) {
                    if let Some(e) = l.entries.get(i) {
                        let p = join(&path, &e.name);
                        self.go(if e.dir { Screen::Dir { space, path: p } } else { Screen::File { space, path: p } });
                    }
                }
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let b = self.base;
        let btn = |l: &'static str, a: u32| ButtonSpec::new(l, b + a, false);
        match self.screen.clone() {
            Screen::Spaces => {
                let seen = self.net.spaces();
                let status = match &seen {
                    Seen::Asking => ASKING.to_string(),
                    Seen::No(w) => w.clone(),
                    Seen::Said(v) if v.is_empty() => "This computer has no workspaces with work in them yet.".to_string(),
                    Seen::Said(_) => String::new(),
                };
                let y = header(c, th, m, area, &[btn("Refresh", A_REFRESH)], "Workspaces", &status);
                self.room = fits(m, area, y);
                if let Seen::Said(v) = seen {
                    self.scroll = self.scroll.min(v.len().saturating_sub(1));
                    let rows: Vec<(String, u32)> = v.iter().skip(self.scroll).take(MAX_ROWS as usize).enumerate().map(|(i, w)| (format!("{}  {} running, {} waiting", w.session, w.running, w.waiting), b + A_ROW0 + i as u32)).collect();
                    list(c, th, m, area, y, &rows, 0);
                }
            }
            Screen::Dir { space, path } => {
                let seen = self.net.dir(&space, &path);
                let mut specs = vec![btn("Workspaces", A_SPACES)];
                if !path.is_empty() {
                    specs.push(btn("Up", A_BACK));
                }
                specs.push(btn("Runs", A_RUNS));
                specs.push(btn("Refresh", A_REFRESH));
                let title = if path.is_empty() { space.clone() } else { format!("{space} / {}", path.replace('/', " / ")) };
                let status = match &seen {
                    Seen::Asking => ASKING.to_string(),
                    Seen::No(w) => w.clone(),
                    Seen::Said(l) if l.entries.is_empty() => "This folder is empty.".to_string(),
                    Seen::Said(l) if l.truncated => format!("Showing {} of {}.", l.entries.len(), l.total),
                    Seen::Said(_) => String::new(),
                };
                let y = header(c, th, m, area, &specs, &title, &status);
                self.room = fits(m, area, y);
                if let Seen::Said(l) = seen {
                    self.scroll = self.scroll.min(l.entries.len().saturating_sub(1));
                    let rows: Vec<(String, u32)> = l.entries.iter().skip(self.scroll).take(MAX_ROWS as usize).enumerate().map(|(i, e)| (if e.dir { format!("{}  folder", e.name) } else { format!("{}  {}", e.name, size_words(e.size)) }, b + A_ROW0 + i as u32)).collect();
                    list(c, th, m, area, y, &rows, 0);
                }
            }
            Screen::File { space, path } => {
                let seen = self.net.file(&space, &path);
                let title = format!("{space} / {}", path.replace('/', " / "));
                let status = match &seen {
                    Seen::Asking => ASKING.to_string(),
                    Seen::No(w) => w.clone(),
                    Seen::Said(p) if p.truncated => format!("The first part of {} is shown.", size_words(p.size)),
                    Seen::Said(_) => String::new(),
                };
                let y = header(c, th, m, area, &[btn("Close", A_BACK), btn("Runs", A_RUNS)], &title, &status);
                self.room = line_room(m, area, y);
                if let Seen::Said(p) = seen {
                    let wrapped = wrap(c, m.size(TypeRole::Label), &p.text, area.w);
                    self.scroll = self.scroll.min(wrapped.len().saturating_sub(1));
                    lines(c, th, m, area, y, &wrapped, self.scroll);
                }
            }
            Screen::Runs { space } => {
                let seen = self.net.runs(&space);
                let status = match &seen {
                    Seen::Asking => ASKING.to_string(),
                    Seen::No(w) => w.clone(),
                    Seen::Said(l) if l.runs.is_empty() => "No runs in this workspace.".to_string(),
                    Seen::Said(_) => String::new(),
                };
                let y = header(c, th, m, area, &[btn("Folder", A_BACK), btn("Refresh", A_REFRESH)], &format!("{space}: runs"), &status);
                self.room = fits(m, area, y);
                if let Seen::Said(l) = seen {
                    let rows: Vec<(String, u32)> = l.runs.iter().map(|r| (format!("{}  {}", r.title, r.state), NONE)).collect();
                    list(c, th, m, area, y, &rows, self.scroll);
                }
            }
        }
    }
}
