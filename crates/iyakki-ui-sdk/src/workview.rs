//! `BackgroundView`: the compact Background line of the AI IDE (F-IDE-93): one strip under the AI IDE's bars that says how the person's background
//! work is going (`Background: 2 running, 1 waiting for you`) and carries the one switch of this slice, "Keep working after I sign out" for the open
//! session. It draws NOTHING (height 0) while there is no background work and no message, so an IDE with nothing in the background looks as before.
//! The app keeps a `BackgroundView` in its state, gives it a [`WorkPort`], the session name, a base action number and a rectangle.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   background.tick()                         (reads the core every few ticks)
//! event(Action): if background.owns(a) { background.action(a) }
//! view:          let h = background.height(&metrics);   background.draw(c, th, &metrics, Rect::new(x, y, w, h))
//! ```
//! Turning Keep ON asks first: the view draws the question and the person answers Yes or No; the core's own approval card is the second lock.
//! The workspace picker (F-IDE-94): when the person has work in more than one workspace, or in one that is not the open one, a row of chips says
//! each workspace with its count of running (`site · 2 running`, `app · 1 waiting for you · in the background`); a tap on a chip makes the line and the
//! Keep switch about that workspace, "All workspaces" goes back.
//! The full Work pane (items by state, the DAG, plan accept) is a later slice (F-SDK-9995, parked).
//!
//! HOW TO REMOVE: see `work.rs`.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets;
use crate::work::{WorkLine, WorkPort, WorkspaceRun};

const A_KEEP: u32 = 0;
const A_YES: u32 = 1;
const A_NO: u32 = 2;
/// The picker: "All", then one chip per workspace (F-IDE-94).
const A_ALL: u32 = 3;
const A_SPACE: u32 = 4;
/// At most this many workspaces get a chip (the rest are in `work_workspaces`).
pub const MAX_SPACES: usize = 8;
/// "Open <workspace> in the AI IDE" (F-IDE-101): after the chips.
const A_OPEN: u32 = A_SPACE + MAX_SPACES as u32;
/// How many action numbers a background view uses, from the base the app gave it.
pub const ACTIONS: u32 = A_OPEN + 1;
/// The core is read on the first tick and then every this many ticks (a tick is the app's one-second timer).
pub const REFRESH_TICKS: u32 = 5;

pub struct BackgroundView {
    port: Box<dyn WorkPort>,
    base: u32,
    session: String,
    ticks: u32,
    loaded: bool,
    line: WorkLine,
    keep: bool,
    /// The question is open: turn Keep on (`true`) or off (`false`).
    asking: Option<bool>,
    error: Option<String>,
    note: Option<String>,
    /// F-IDE-94: the person's workspaces that have work in the core (the picker's chips).
    spaces: Vec<WorkspaceRun>,
    /// The workspace the person picked (None: all of them, and Keep is for the open session).
    picked: Option<String>,
    /// The person asked to open this folder in the AI IDE (taken once by the host, F-IDE-101).
    open_folder: Option<String>,
}

impl BackgroundView {
    pub fn new(port: Box<dyn WorkPort>, base: u32, session: &str) -> BackgroundView {
        BackgroundView { port, base, session: session.to_string(), ticks: 0, loaded: false, line: WorkLine::default(), keep: false, asking: None, error: None, note: None, spaces: vec![], picked: None, open_folder: None }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// The session the Keep switch is for (the workspace the AI IDE opened).
    pub fn set_session(&mut self, s: &str) {
        if self.session != s {
            self.session = s.to_string();
            self.loaded = false;
            self.asking = None;
        }
    }

    /// Read the core now and then. A refusal is kept as a sentence; a core without a ledger draws nothing.
    pub fn tick(&mut self) {
        let due = !self.loaded || self.ticks >= REFRESH_TICKS;
        self.ticks = if due { 0 } else { self.ticks + 1 };
        if !due {
            return;
        }
        self.loaded = true;
        self.spaces = self.port.workspaces().unwrap_or_default();
        // a picked workspace that is gone (its folder passed to someone else, a restart with nothing open) is not picked any more
        if self.picked.as_ref().is_some_and(|p| !self.spaces.iter().any(|w| &w.session == p)) {
            self.picked = None;
        }
        let line = match self.picked.clone() {
            Some(p) => self.port.background_of(&p),
            None => self.port.background(),
        };
        match line {
            Ok(l) => {
                self.line = l;
                let target = self.target().to_string();
                self.keep = self.port.keep(&target).unwrap_or(false);
            }
            Err(crate::work::WorkError::Unavailable) => {
                self.line = WorkLine::default();
            }
            Err(e) => self.error = Some(e.words()),
        }
    }

    /// The session the line and the Keep switch are about: the picked workspace, or the one the AI IDE opened.
    pub fn target(&self) -> &str {
        self.picked.as_deref().unwrap_or(&self.session)
    }

    /// The workspace the person picked in the picker (None: all).
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    /// The folder of the picked workspace, when the core gave one.
    fn picked_folder(&self) -> Option<&str> {
        let p = self.picked.as_deref()?;
        self.spaces.iter().find(|w| w.session == p).map(|w| w.folder.as_str()).filter(|f| !f.is_empty())
    }

    /// The host takes the folder the person asked to open (once): the AI IDE opens that workspace, or switches to it when it is open.
    pub fn take_open(&mut self) -> Option<String> {
        self.open_folder.take()
    }

    /// The workspaces in the picker.
    pub fn workspaces(&self) -> &[WorkspaceRun] {
        &self.spaces
    }

    /// The picker is drawn when the person has work in more than one workspace, or in one that is not the open session.
    fn picker(&self) -> bool {
        self.spaces.len() > 1 || self.spaces.iter().any(|w| w.session != self.session)
    }

    /// The line the view says (empty when there is nothing to say).
    pub fn text(&self) -> String {
        self.line.text()
    }

    /// Is Keep on for the open session?
    pub fn keeping(&self) -> bool {
        self.keep
    }

    /// Is the question open?
    pub fn asking(&self) -> Option<bool> {
        self.asking
    }

    fn shown(&self) -> bool {
        self.line.busy() || self.asking.is_some() || self.error.is_some() || self.note.is_some() || self.picker()
    }

    /// How tall the strip is: 0 while there is nothing to say; one more row when the workspace picker shows.
    pub fn height(&self, m: &Metrics) -> f32 {
        if self.shown() {
            let row = m.control_h() + m.gap(Space::Xs);
            if self.picker() {
                row * 2.0
            } else {
                row
            }
        } else {
            0.0
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_KEEP => {
                self.error = None;
                self.note = None;
                self.asking = Some(!self.keep);
            }
            A_YES => {
                if let Some(on) = self.asking.take() {
                    let target = self.target().to_string();
                    match self.port.set_keep(&target, on) {
                        Ok(words) => {
                            self.keep = on;
                            self.note = Some(words);
                        }
                        Err(e) => self.error = Some(e.words()),
                    }
                }
            }
            A_NO => self.asking = None,
            A_ALL => self.pick(None),
            A_OPEN => match self.picked_folder().map(str::to_string) {
                Some(f) => self.open_folder = Some(f),
                None => return false,
            },
            n => match self.spaces.get((n - A_SPACE) as usize).map(|w| w.session.clone()) {
                Some(s) => self.pick(Some(s)),
                None => return false,
            },
        }
        true
    }

    /// The picker's choice: the line and the Keep switch are about that workspace from now on (read again at once).
    fn pick(&mut self, session: Option<String>) {
        self.picked = session;
        self.asking = None;
        self.error = None;
        self.note = None;
        self.loaded = false;
        self.tick();
    }

    /// The row of chips: "All workspaces", then each workspace with its counts. A chip that does not fit is left out (never drawn over the edge).
    fn draw_picker(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, row: Rect) {
        let sm = m.gap(Space::Sm);
        let mut x = row.x;
        let mut chips: Vec<(String, u32, bool)> = vec![("All workspaces".to_string(), A_ALL, self.picked.is_none())];
        for (i, w) in self.spaces.iter().take(MAX_SPACES).enumerate() {
            let mut label = w.chip();
            if !w.open {
                label.push_str(" · in the background");
            }
            chips.push((label, A_SPACE + i as u32, self.picked.as_deref() == Some(w.session.as_str())));
        }
        // the open button of the picked workspace comes right after "All workspaces", so a narrow strip drops chips, never this
        if let (Some(p), Some(_)) = (self.picked.as_deref(), self.picked_folder()) {
            let open = self.spaces.iter().any(|w| w.session == p && w.open);
            chips.insert(1, (if open { format!("Switch to {p}") } else { format!("Open {p} in the AI IDE") }, A_OPEN, false));
        }
        for (label, a, on) in chips {
            let w = widgets::button_width(c, m, &label);
            if x + w > row.right() {
                break;
            }
            widgets::button(c, th, m, Rect::new(x, row.y, w, row.h), &label, self.base + a, on);
            x += w + sm;
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if !self.shown() || area.h <= 0.0 {
            return;
        }
        let (xs, sm) = (m.gap(Space::Xs), m.gap(Space::Sm));
        let size = m.size(TypeRole::Caption);
        let mut area = area;
        if self.picker() {
            let step = m.control_h() + xs;
            self.draw_picker(c, th, m, Rect::new(area.x, area.y, area.w, m.control_h()));
            area = Rect::new(area.x, area.y + step, area.w, (area.h - step).max(0.0));
        }
        let row = Rect::new(area.x, area.y, area.w, m.control_h());
        let lead = m.leading(size);
        let y = row.y + ((row.h - lead) / 2.0).max(0.0);
        // the buttons sit at the right; the words get what is left
        let labels: Vec<(&str, u32)> = match self.asking {
            Some(_) => vec![("Yes", A_YES), ("No", A_NO)],
            None => vec![(if self.keep { "Stop at sign-out" } else { "Keep after sign-out" }, A_KEEP)],
        };
        let mut right = row.right();
        for (label, a) in labels.iter().rev() {
            // a narrow strip (a phone, or text three times as large) gets the short word, and never a button wider than the strip
            let short = if *a == A_KEEP { if self.keep { "Stop" } else { "Keep" } } else { label };
            let full = widgets::button_width(c, m, label);
            let (label, w) = if full > area.w * 0.5 { (short, widgets::button_width(c, m, short)) } else { (*label, full) };
            let w = w.min(area.w);
            let r = widgets::button(c, th, m, Rect::new(right - w, row.y, w, row.h), label, self.base + a, *a == A_YES);
            right = r.x - sm;
        }
        let words = match (&self.asking, &self.error, &self.note) {
            (Some(on), _, _) => iyakki_question(self.target(), *on),
            (None, Some(e), _) => e.clone(),
            (None, None, Some(n)) => n.clone(),
            _ => {
                // nothing going on in what is picked: say so instead of an empty strip under the chips
                let t = if self.line.busy() { self.line.text() } else { format!("Background: nothing running in {}", self.picked.as_deref().unwrap_or("any workspace")) };
                if self.keep {
                    format!("{t} · keeps going after sign-out")
                } else {
                    t
                }
            }
        };
        let colour = if self.error.is_some() {
            th.err
        } else if self.line.waiting > 0 || self.asking.is_some() {
            th.amber
        } else {
            th.text
        };
        let avail = (right - area.x - xs).max(0.0);
        let tx = fit(c, size, &words, TextStyle::Regular, avail);
        c.text(area.x, y, size, colour, &tx, TextStyle::Regular);
        c.hit(Rect::new(area.x, row.y, avail, row.h), Hit { action: u32::MAX, name: "Background work".into(), role: Role::Text, ..Hit::default() });
    }
}

/// The question the view draws before it turns Keep on or off (the core's own card says it again).
fn iyakki_question(session: &str, on: bool) -> String {
    if on {
        format!("Keep working on {session} after you sign out? Work that needs no secret and no approval goes on.")
    } else {
        format!("Stop {session} when you sign out?")
    }
}
