//! The pure half of switching between mini PCs that the screen side shares with the agent (F-FLEET-20, F-FLEET-21; moved out of
//! `iyakki-agent::fleet_display`, which re-exports it): the rectangle, the input events of the master, the master's chords and the router that
//! decides what a key press is for. No socket, no file, no clock.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const MAX_TEXT: usize = 1024;
pub const MAX_EVENTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}


/// One thing the master's person did. `Debug` never shows what was typed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputEvent {
    Key { code: String, down: bool },
    Text(String),
    Pointer { x: i32, y: i32, buttons: u8 },
    Wheel { dx: i32, dy: i32 },
}

impl std::fmt::Debug for InputEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "InputEvent::{}", self.kind())
    }
}

impl InputEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            InputEvent::Key { .. } => "key",
            InputEvent::Text(_) => "text",
            InputEvent::Pointer { .. } => "pointer",
            InputEvent::Wheel { .. } => "wheel",
        }
    }

    pub fn check(&self) -> Result<(), String> {
        match self {
            InputEvent::Key { code, .. } if code.is_empty() || code.chars().count() > 64 || code.chars().any(char::is_control) => Err("a key name is empty or too long".into()),
            InputEvent::Text(t) if t.chars().count() > MAX_TEXT => Err(format!("typed text is longer than {MAX_TEXT} characters in one event")),
            InputEvent::Pointer { x, y, .. } if x.unsigned_abs() > 65_536 || y.unsigned_abs() > 65_536 => Err("a pointer position is far outside any screen".into()),
            InputEvent::Wheel { dx, dy } if dx.unsigned_abs() > 65_536 || dy.unsigned_abs() > 65_536 => Err("a wheel step is far too large".into()),
            _ => Ok(()),
        }
    }
}

pub fn check_events(v: &[InputEvent]) -> Result<(), String> {
    if v.len() > MAX_EVENTS {
        return Err(format!("more than {MAX_EVENTS} input events in one message"));
    }
    v.iter().try_for_each(InputEvent::check)
}

/// What an audit line may say about input: the kinds that were present, never the content and never a count.
pub fn summary(v: &[InputEvent]) -> String {
    let kinds: BTreeSet<&str> = v.iter().map(InputEvent::kind).collect();
    kinds.into_iter().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MasterAction {
    /// Back to the master's own screen.
    Back,
    /// Open the Machines switcher.
    Switcher,
}

/// The chords that belong to the master: Control + Alt + the key. (Proposed; the owner may change them, they are in one table.)
pub const MASTER_CHORDS: [(&str, MasterAction); 2] = [("Home", MasterAction::Back), ("KeyS", MasterAction::Switcher)];

#[derive(Debug, PartialEq)]
pub enum Routed {
    /// Not for a shown machine: the master's own shell handles it.
    Local,
    /// Send these events to the shown machine.
    Forward(Vec<InputEvent>),
    /// A chord of the master. `release` are key-ups for the keys the shown machine still thinks are held (send them before leaving).
    Master { action: MasterAction, release: Vec<InputEvent> },
    /// The second half of a chord (the key-up): nobody gets it.
    Swallowed,
}

/// The master's keyboard and mouse: they drive only the shown machine, and the master's own chords stay on the master.
#[derive(Debug, Default)]
pub struct InputRouter {
    shown: bool,
    ctrl: bool,
    alt: bool,
    held: BTreeSet<String>,
    swallowed: BTreeSet<String>,
}

fn is_ctrl(c: &str) -> bool {
    c == "ControlLeft" || c == "ControlRight"
}
fn is_alt(c: &str) -> bool {
    c == "AltLeft" || c == "AltRight"
}
fn is_modifier(c: &str) -> bool {
    is_ctrl(c) || is_alt(c) || matches!(c, "ShiftLeft" | "ShiftRight" | "MetaLeft" | "MetaRight")
}

impl InputRouter {
    pub fn new() -> InputRouter {
        InputRouter::default()
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    fn releases(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.held).into_iter().map(|code| InputEvent::Key { code, down: false }).collect()
    }

    /// Another machine is shown (true) or the master itself (false). Returns the key-ups the machine just left must get.
    pub fn set_shown(&mut self, on: bool) -> Vec<InputEvent> {
        self.shown = on;
        if on {
            vec![]
        } else {
            self.releases()
        }
    }

    pub fn route(&mut self, ev: InputEvent) -> Routed {
        if let InputEvent::Key { code, down } = &ev {
            if is_ctrl(code) {
                self.ctrl = *down;
            }
            if is_alt(code) {
                self.alt = *down;
            }
            if !*down && self.swallowed.remove(code) {
                return Routed::Swallowed;
            }
            if *down && self.ctrl && self.alt {
                if let Some((_, action)) = MASTER_CHORDS.iter().find(|(k, _)| k == code) {
                    // Back means nothing when no other machine is shown: the key is the master's own
                    if *action == MasterAction::Back && !self.shown {
                        return Routed::Local;
                    }
                    self.swallowed.insert(code.clone());
                    let release = if self.shown { self.releases() } else { vec![] };
                    return Routed::Master { action: *action, release };
                }
            }
        }
        if !self.shown {
            return Routed::Local;
        }
        if let InputEvent::Key { code, down } = &ev {
            if *down {
                self.held.insert(code.clone());
            } else if !is_modifier(code) || self.held.contains(code) {
                self.held.remove(code);
            }
        }
        Routed::Forward(vec![ev])
    }
}


// ---------------------------------------------------------------------------------------------- what the screens are handed (F-FLEET-22)

/// One computer of the pair group as the Machines switcher lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineData {
    pub fleet: String,
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    /// This computer (the master itself).
    pub me: bool,
    /// `this computer`, `up`, `not reachable (...)`, `not heard yet` or `refused (...)`, in words the person reads.
    pub state: String,
    /// This computer shows it now.
    pub shown: bool,
    /// Its heartbeat says tasks are running on it (the top-bar host switch says `working`, else `idle`). Old cores leave it out: false.
    #[serde(default)]
    pub working: bool,
}

/// A master that asks to see this computer's screen and waits for the person here to decide (the card on the host).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewAsk {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
}

/// Everything the Machines screen reads in one call. A free read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachinesData {
    pub machines: Vec<MachineData>,
    /// Why the shown computer's link is not live, or the sentence about it; empty when nothing is shown.
    pub link_words: String,
    /// This computer shares its screen with approved masters.
    pub host_on: bool,
    /// Masters waiting for this computer's person to approve (the card on the host's own screen).
    pub requests: Vec<ViewAsk>,
    /// The master now viewing this computer, if any.
    pub viewed_by: Option<String>,
    /// A protected field has the focus on the shown computer (the master draws a lock).
    pub secret_focus: bool,
    /// The number of the newest picture; changes whenever a tile arrived.
    pub picture_seq: u64,
    /// The display (counted from 1) the person named for the shown computer, when one was named (chat `machine_show` with `display`); the shell
    /// puts the Machines pane there. `None`: nothing shown, or no display named (the shell uses the display the person is on).
    #[serde(default)]
    pub shown_display: Option<u32>,
}

/// What a person can do on the Machines screen. Every one but `Back` and `Lease` asks the core first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineAct {
    Show(String),
    Back,
    HostOn(bool),
    Approve(String),
    Refuse(String),
    Revoke(String),
    /// The switcher or a view is open (or closed, `0`) for this many more seconds: the core pulls frames only while it is.
    Lease(u64),
}

/// The most bytes one picture of the shown computer may have: the canvas takes no image over 1 MiB (`iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES`) and drops a
/// bigger one without a word, which left the pane blank (KI-5994). The core cuts the picture to fit, whatever area the pane asks for.
pub const MAX_PICTURE_BYTES: usize = 1024 * 1024;

/// The shown computer's picture, cut down to what the screen asked for, RGBA as base 64 (a JSON list of numbers would be four times the size).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachinePicture {
    pub seq: u64,
    pub w: u32,
    pub h: u32,
    /// The size of the real screen the picture was cut down from (pointer positions go in its pixels).
    #[serde(default)]
    pub src_w: u32,
    #[serde(default)]
    pub src_h: u32,
    pub rgba_b64: String,
}
