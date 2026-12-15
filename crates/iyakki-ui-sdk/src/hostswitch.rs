//! The host switch of the top bar (D-HOSTSWITCH-1, F-FLEET-48; docs/development/MULTI-MACHINE-SWITCH-PLAN.md section 8): a chip with the name of
//! the computer in front of the person, and a list of the computers of the pair group, the master first, each as `name . up . working`. One tap on
//! a computer that is up shows its screen on one display of the master; the master's own row (and Control + Alt + Home) comes back.
//!
//! WHAT: [`HostSwitch`] holds the state (rows, which one has the keyboard focus, the question of the hard ask, the display that will show the
//! host) over two ports: the [`MachinesPort`] the Machines pane already uses (so the list, the ask, the approval on the host and the way back are the
//! SAME core calls as the chat tools `machines_list`, `machine_show`, `machine_back`) and the [`HostDisplays`] port (which displays the master has,
//! put the host's screen on one, give the master's screen back). [`popup_layout`] places the chip's list for a screen size and a finger or a mouse.
//! It draws nothing: the shell draws the chip and the list with its own canvas from [`HostSwitch::rows`] and the layout.
//!
//! WHY a port and no drawing: the shell owns the displays and the top bar; this page never opens a network socket or a device
//! (docs/development/UI-BOUNDARY.md); every fleet call goes through the core, which asks the person and writes the audit by names.
//!
//! HOW TO REMOVE: delete this file and `hostswitch_tests.rs`, the `pub mod` and `mod` lines in lib.rs, and the shell's `shell_hostswitch.rs`.

use crate::event::{Mods, UiKey};
use crate::geom::Rect;
use crate::machines::{MachineInfo, MachineState, MachinesAsk, MachinesPort, MachinesRequest};

/// One display of the master.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayChoice {
    pub index: usize,
    pub name: String,
}

/// What the switch needs of the master's displays. The shell implements it over its panes; [`MemDisplays`] is the in-memory one.
pub trait HostDisplays {
    fn displays(&self) -> Vec<DisplayChoice>;
    /// Put the shown host's screen (the Machines pane) on display `d`; the other displays keep the master.
    fn show_host_on(&mut self, d: usize) -> Result<(), String>;
    /// Put the master's own screen back on display `d`.
    fn restore_master(&mut self, d: usize) -> Result<(), String>;
}

/// In-memory displays for tests and previews.
pub struct MemDisplays {
    pub count: usize,
    /// The display that shows the host now.
    pub host_on: Option<usize>,
    /// The displays that show the master.
    pub master_on: Vec<usize>,
    pub log: Vec<String>,
}

impl MemDisplays {
    pub fn new(count: usize) -> MemDisplays {
        MemDisplays { count, host_on: None, master_on: (0..count).collect(), log: vec![] }
    }
}

impl HostDisplays for MemDisplays {
    fn displays(&self) -> Vec<DisplayChoice> {
        (0..self.count).map(|i| DisplayChoice { index: i, name: format!("Display {}", i + 1) }).collect()
    }
    fn show_host_on(&mut self, d: usize) -> Result<(), String> {
        if d >= self.count {
            return Err(format!("there is no display {}", d + 1));
        }
        self.host_on = Some(d);
        self.master_on.retain(|x| *x != d);
        self.log.push(format!("host on {d}"));
        Ok(())
    }
    fn restore_master(&mut self, d: usize) -> Result<(), String> {
        if d >= self.count {
            return Err(format!("there is no display {}", d + 1));
        }
        if self.host_on == Some(d) {
            self.host_on = None;
        }
        if !self.master_on.contains(&d) {
            self.master_on.push(d);
            self.master_on.sort_unstable();
        }
        self.log.push(format!("master on {d}"));
        Ok(())
    }
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostRow {
    pub id: String,
    pub name: String,
    /// `up`, `lost` (not reachable), `refused` or `unknown`: one word.
    pub state: &'static str,
    pub working: bool,
    pub is_master: bool,
    /// The computer in front of the person now.
    pub current: bool,
    /// Can be picked: it is up (a computer that is not up is drawn greyed).
    pub pickable: bool,
    /// Why it cannot be picked (for the tooltip and the answer).
    pub why: String,
}

impl HostRow {
    /// `name . up . working` (the middle dot is U+00B7).
    pub fn text(&self) -> String {
        format!("{} \u{b7} {} \u{b7} {}", self.name, self.state, if self.working { "working" } else { "idle" })
    }
}

/// What picking a row did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The master's own screen is back.
    Back,
    /// The hard ask: answer it with [`HostSwitch::answer`].
    Asks(MachinesAsk),
}

/// What answering the ask did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Showing { name: String, display: usize },
    /// The host's own person has to approve once; nothing is shown, no display is taken.
    Waiting(String),
    Denied,
    Error(String),
}

/// The most rows the list draws (the Machines port lists at most this many computers).
pub const MAX_ROWS: usize = crate::machines::MAX_MACHINES;

pub struct HostSwitch {
    port: Box<dyn MachinesPort>,
    displays: Box<dyn HostDisplays>,
    list: Vec<MachineInfo>,
    read: bool,
    open: bool,
    focus: usize,
    pending: Option<(String, MachinesAsk)>,
    /// The display that will show the next host (default: where the switch was used).
    target: usize,
    /// The display that shows a host now (back puts the master there again).
    shown_on: Option<usize>,
    note: Option<String>,
    audit: Vec<String>,
    ctrl_alt: bool,
    asks: Vec<MachinesRequest>,
}

/// At most this many characters of a name fit in the chip; a longer name is cut with an ellipsis.
pub fn chip_text(name: &str, max: usize) -> String {
    if name.chars().count() <= max {
        name.to_string()
    } else {
        format!("{}\u{2026}", name.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

impl HostSwitch {
    pub fn new(port: Box<dyn MachinesPort>, displays: Box<dyn HostDisplays>) -> HostSwitch {
        HostSwitch { port, displays, list: vec![], read: false, open: false, focus: 0, pending: None, target: 0, shown_on: None, note: None, audit: vec![], ctrl_alt: false, asks: vec![] }
    }

    /// Read the fleet again (the shell calls it every few seconds while the chip is drawn and when the list opens).
    pub fn refresh(&mut self) {
        match self.port.machines() {
            Ok(l) => {
                self.list = l;
                self.read = true;
            }
            Err(e) => {
                self.list.clear();
                self.read = false;
                self.note = Some(e.sentence());
            }
        }
        if self.focus >= self.list.len() {
            self.focus = self.list.len().saturating_sub(1);
        }
        // KI-5997: who asks to see this screen is read with the list, so the chip can say it and the port can leave a notice
        self.asks = self.port.host_requests();
        self.port.host_notice(&self.asks);
    }

    /// With no pair group there is nothing to switch to: the shell draws no chip.
    pub fn visible(&self) -> bool {
        self.read && self.list.iter().any(|m| m.state != MachineState::ThisComputer)
    }

    /// The name of the computer in front of the person: the shown host, else this computer.
    pub fn chip(&self) -> String {
        self.list.iter().find(|m| m.shown).or_else(|| self.list.iter().find(|m| m.state == MachineState::ThisComputer)).map_or_else(|| "this computer".to_string(), |m| m.name.clone())
    }

    /// The masters that wait for this computer's person (read with the list; KI-5997).
    pub fn asks(&self) -> &[MachinesRequest] {
        &self.asks
    }

    /// What the chip says: the name, and how many masters ask to see this screen.
    pub fn chip_label(&self) -> String {
        match self.asks.len() {
            0 => self.chip(),
            n => format!("{} \u{b7} {n} ask{}", self.chip(), if n == 1 { "s" } else { "" }),
        }
    }

    pub fn rows(&self) -> Vec<HostRow> {
        let any_shown = self.list.iter().any(|m| m.shown);
        self.list
            .iter()
            .map(|m| {
                let is_master = m.state == MachineState::ThisComputer;
                let (state, pickable, why) = match m.state {
                    MachineState::ThisComputer | MachineState::Up => ("up", true, String::new()),
                    MachineState::NotReachable => ("lost", false, format!("{} is not reachable{}", m.name, if m.detail.is_empty() { String::new() } else { format!(" ({})", m.detail) })),
                    MachineState::Refused => ("refused", false, format!("{} refused{}", m.name, if m.detail.is_empty() { String::new() } else { format!(" ({})", m.detail) })),
                    MachineState::Unknown => ("unknown", false, format!("{} has not been heard yet", m.name)),
                };
                HostRow { id: m.id.clone(), name: m.name.clone(), state, working: m.working, is_master, current: if is_master { !any_shown } else { m.shown }, pickable, why }
            })
            .collect()
    }

    // ------------------------------------------------------------------------------------------------ the list

    /// Open the list. `on_display` is the display the switch was used on: the default display for the host.
    pub fn open(&mut self, on_display: usize) {
        self.refresh();
        self.open = true;
        self.pending = None;
        self.note = None;
        self.focus = self.rows().iter().position(|r| r.current).unwrap_or(0);
        if on_display < self.displays.displays().len() {
            self.target = on_display;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.pending = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn pending(&self) -> Option<&MachinesAsk> {
        self.pending.as_ref().map(|(_, a)| a)
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Words for the audit, names only (never a fingerprint, a picture or a key).
    pub fn audit_lines(&self) -> Vec<String> {
        self.audit.clone()
    }

    /// The audit lines not yet handed over (the shell writes them with the person's name).
    pub fn take_audit(&mut self) -> Vec<String> {
        std::mem::take(&mut self.audit)
    }

    pub fn display_choices(&self) -> Vec<DisplayChoice> {
        let d = self.displays.displays();
        if d.len() > 1 {
            d
        } else {
            vec![]
        }
    }

    pub fn target_display(&self) -> usize {
        self.target
    }

    /// Choose the display that shows the next host; a display that does not exist is ignored.
    pub fn set_target_display(&mut self, d: usize) {
        if d < self.displays.displays().len() {
            self.target = d;
        }
    }

    // ------------------------------------------------------------------------------------------------ picking

    /// Pick a row. The master's row comes back (never asks). A computer that is up asks first (the card of the core, with its name and
    /// fingerprint); a computer that is not up asks nothing and the answer says why.
    pub fn pick(&mut self, id: &str) -> Result<Pick, String> {
        let row = self.rows().into_iter().find(|r| r.id == id).ok_or_else(|| "no such computer in the pair group".to_string())?;
        if row.is_master {
            self.back()?;
            return Ok(Pick::Back);
        }
        if !row.pickable {
            self.note = Some(row.why.clone());
            return Err(row.why);
        }
        match self.port.show(id) {
            Ok(a) => {
                self.pending = Some((id.to_string(), a.clone()));
                Ok(Pick::Asks(a))
            }
            Err(e) => {
                let s = self.plain(id, e.sentence());
                self.note = Some(s.clone());
                Err(s)
            }
        }
    }

    /// The core's refusal in one short line for the master's screen. A host that has not taken the role "display host" (nobody pressed its
    /// "Share this screen") is named: "lenovo3 is not sharing its screen" (KI-5973). Any other sentence is kept as the core said it.
    fn plain(&self, id: &str, said: String) -> String {
        if said.contains("does not share its screen") {
            if let Some(m) = self.list.iter().find(|m| m.id == id) {
                return format!("{} is not sharing its screen", m.name);
            }
        }
        said
    }

    /// Answer the question of the last pick.
    pub fn answer(&mut self, approve: bool) -> Outcome {
        let Some((id, ask)) = self.pending.take() else { return Outcome::Error("that question is not open any more".into()) };
        let said = match self.port.decide(&ask.call, approve) {
            Ok(s) => s,
            Err(e) => {
                let s = self.plain(&id, e.sentence());
                self.note = Some(s.clone());
                return Outcome::Error(s);
            }
        };
        if !approve {
            return Outcome::Denied;
        }
        self.refresh();
        let Some(m) = self.list.iter().find(|m| m.id == id && m.shown) else {
            // the core wants the host's own person to approve once first
            self.note = Some(said.clone());
            return Outcome::Waiting(said);
        };
        let name = m.name.clone();
        let d = self.target;
        if let Err(e) = self.displays.show_host_on(d) {
            self.note = Some(e.clone());
            let _ = self.port.back();
            self.refresh();
            return Outcome::Error(e);
        }
        self.shown_on = Some(d);
        self.audit.push(format!("hostswitch.show host={name} display={d}"));
        self.open = false;
        Outcome::Showing { name, display: d }
    }

    /// A computer was shown by chat or by the Machines pane, not by this list: put it on the display that was named (`machine_show` with
    /// `display`), else on the display the switch was last used on. Returns the display it was put on; `None` when nothing was to do (nothing is
    /// shown, or it already is on the right display). The shell calls it after every read of the fleet (F-FLEET-49).
    pub fn place_shown(&mut self) -> Option<usize> {
        let name = self.list.iter().find(|m| m.shown)?.name.clone();
        let count = self.displays.displays().len();
        let named = self.port.shown_display();
        let d = match named {
            Some(n) if n < count => n,
            Some(n) => {
                self.note = Some(format!("display {} does not exist on this computer; showing {name} on display {}", n + 1, self.target + 1));
                self.target
            }
            None => self.shown_on.unwrap_or(self.target),
        };
        if self.shown_on == Some(d) {
            return None;
        }
        if let Some(old) = self.shown_on.take() {
            // chat moved it: the display that showed it gets its own screen back first
            if let Err(e) = self.displays.restore_master(old) {
                self.note = Some(e);
            }
        }
        if let Err(e) = self.displays.show_host_on(d) {
            self.note = Some(e);
            return None;
        }
        self.shown_on = Some(d);
        self.audit.push(format!("hostswitch.show host={name} display={d}"));
        Some(d)
    }

    /// Back to the master's own screen on every display (never asks).
    pub fn back(&mut self) -> Result<(), String> {
        self.port.back().map_err(|e| e.sentence())?;
        let d = self.shown_on.take();
        if let Some(d) = d {
            if let Err(e) = self.displays.restore_master(d) {
                self.note = Some(e.clone());
                return Err(e);
            }
            self.audit.push(format!("hostswitch.back display={d}"));
        }
        self.refresh();
        self.open = false;
        Ok(())
    }

    // ------------------------------------------------------------------------------------------------ keys

    /// A key for the switch. Control + Alt + Home comes back from anywhere (list open or not). While the list is open: Up and Down walk the rows
    /// (no wrap), Enter picks, `y` and `n` answer the question, Esc closes. Returns whether the key was used.
    pub fn key(&mut self, k: UiKey, m: Mods) -> bool {
        self.ctrl_alt = m.ctrl && m.alt;
        if k == UiKey::Home && self.ctrl_alt {
            return self.shown_on.is_some() && self.back().is_ok();
        }
        if !self.open {
            return false;
        }
        if self.pending.is_some() {
            return match k {
                UiKey::Char('y') | UiKey::Char('Y') | UiKey::Enter => {
                    self.answer(true);
                    true
                }
                UiKey::Char('n') | UiKey::Char('N') | UiKey::Esc => {
                    self.answer(false);
                    true
                }
                _ => true,
            };
        }
        match k {
            UiKey::Down => {
                self.focus = (self.focus + 1).min(self.list.len().saturating_sub(1));
                true
            }
            UiKey::Up => {
                self.focus = self.focus.saturating_sub(1);
                true
            }
            UiKey::Enter => {
                if let Some(id) = self.list.get(self.focus).map(|m| m.id.clone()) {
                    let _ = self.pick(&id);
                }
                true
            }
            UiKey::Esc => {
                self.close();
                true
            }
            _ => false,
        }
    }
}

/// Where the list goes: a panel under the chip on the right of the top bar, one row per computer, then (with several displays) one row per
/// row of buttons, one per display, to choose where the host goes.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupLayout {
    pub panel: Rect,
    pub rows: Vec<Rect>,
    pub displays: Vec<Rect>,
}

/// `screen` in pixels, `scale` the shell's scale, `touch` when the pointer is a finger (rows are at least 44 pixels high at scale 1), `rows`
/// computers and `displays` displays (0 or 1: no display row). The panel hangs from the top right corner under the bar and is always inside the
/// screen: a long list is cut to the rows that fit.
pub fn popup_layout(screen: (f32, f32), scale: f32, touch: bool, rows: usize, displays: usize) -> PopupLayout {
    let row_h = if touch { 44.0 } else { 32.0 } * scale;
    let pad = 8.0 * scale;
    let bar = 46.0 * scale;
    let want_w = 340.0 * scale;
    let w = want_w.min(screen.0 - 2.0 * pad).max(120.0 * scale.min(1.0));
    // the display choice is ONE row of buttons side by side ("Display 1", "Display 2", ...), only with more than one display
    let d_row = usize::from(displays > 1);
    let avail = (screen.1 - bar - 2.0 * pad).max(row_h);
    let fit = ((avail / row_h).floor() as usize).max(1);
    let (rows_shown, d_shown) = if rows + d_row <= fit { (rows, d_row) } else { (rows.min(fit.saturating_sub(d_row).max(1)), d_row.min(usize::from(fit > rows.min(fit)))) };
    let h = (rows_shown + d_shown) as f32 * row_h + 2.0 * pad;
    let panel = Rect::new((screen.0 - w - pad).max(0.0), bar, w, h.min(screen.1 - bar));
    let mk = |i: usize| Rect::new(panel.x + pad, panel.y + pad + i as f32 * row_h, panel.w - 2.0 * pad, row_h);
    let dw = (panel.w - 2.0 * pad) / displays.max(1) as f32;
    let drects: Vec<Rect> = if d_shown == 1 { (0..displays).map(|i| Rect::new(panel.x + pad + i as f32 * dw, panel.y + pad + rows_shown as f32 * row_h, dw, row_h)).collect() } else { vec![] };
    PopupLayout { panel, rows: (0..rows_shown).map(mk).collect(), displays: drects }
}
