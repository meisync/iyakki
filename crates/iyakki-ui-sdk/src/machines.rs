//! The Machines port (F-FLEET-22; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): what an SDK app is handed so that it can draw the Machines
//! switcher: the computers of the pair group, each with a state in words and a small preview, a way to show one on this computer and a way to
//! come back. See [`crate::machinesview::MachinesView`].
//!
//! WHAT: [`MachineInfo`] (name, fingerprint, state, shown), the [`MachinesPort`] trait and [`MemMachines`], the in-memory port for tests and
//! previews that follows the core's rules: only a computer that is up can be shown, showing asks first (a card with the name and fingerprint,
//! answered through [`MachinesPort::decide`], the same hard ask as the chat tool `machine_show`), a computer that is not reachable says why, and
//! coming back never asks.
//!
//! WHY a port: the SDK page never opens a network socket (docs/development/UI-BOUNDARY.md); the core owns the pair group, the approval on the
//! other computer, the frames and the input. The core facet and the shell adapter that turn this port into core calls are not built yet
//! (F-FLEET-22 notes); the chat tools `machines_list` and `machine_show` exist in `iyakki-agent`.
//!
//! HOW TO REMOVE: delete this file, `machinesview.rs`, their tests and the `pub mod` lines in lib.rs.

use std::sync::Arc;

use crate::canvas::Image;

/// The most computers one master lists (the plan: eight, one shown large, the rest as previews).
pub const MAX_MACHINES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineState {
    /// The master itself.
    ThisComputer,
    Up,
    NotReachable,
    Refused,
    Unknown,
}

impl MachineState {
    pub fn word(self) -> &'static str {
        match self {
            MachineState::ThisComputer => "this computer",
            MachineState::Up => "up",
            MachineState::NotReachable => "not reachable",
            MachineState::Refused => "refused",
            MachineState::Unknown => "not heard yet",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineInfo {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub state: MachineState,
    /// Why it is not up, in a sentence (empty when up).
    pub detail: String,
    /// This computer shows it now.
    pub shown: bool,
    /// It has work running (its heartbeat says tasks are running): the host switch shows `working` or `idle` (D-HOSTSWITCH-1).
    pub working: bool,
}

/// The question the person must answer before another computer is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachinesAsk {
    pub call: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachinesError {
    Refused(String),
    Unavailable,
}

impl MachinesError {
    pub fn sentence(&self) -> String {
        match self {
            MachinesError::Refused(s) => s.clone(),
            MachinesError::Unavailable => "Switching between computers is not available here.".into(),
        }
    }
}

/// A master that asks to see this computer's screen and type on it; the person at this computer decides (the card on the host).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachinesRequest {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
}

/// One thing the person did on the keyboard or the pointer while another computer is shown. The `Debug` text never shows what was typed.
#[derive(Clone, PartialEq, Eq)]
pub enum MachineInput {
    /// A key by its physical name (`KeyA`, `Enter`, `ArrowLeft`, `ControlLeft`), going down or up.
    Key { code: String, down: bool },
    Text(String),
    /// In the pixels of the SHOWN computer's screen as the port gave the picture; `buttons` bit 0 left, bit 1 right.
    Pointer { x: i32, y: i32, buttons: u8 },
    Wheel { dx: i32, dy: i32 },
}

impl std::fmt::Debug for MachineInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            MachineInput::Key { .. } => "MachineInput::key",
            MachineInput::Text(_) => "MachineInput::text",
            MachineInput::Pointer { .. } => "MachineInput::pointer",
            MachineInput::Wheel { .. } => "MachineInput::wheel",
        })
    }
}

/// What the core did with input: sent it, or it was a chord of the master (never sent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputOutcome {
    Sent,
    /// Control + Alt + Home: back on this computer's own screen.
    Back,
    /// Control + Alt + S: the list of computers.
    Switcher,
}

pub trait MachinesPort {
    /// The computers of the pair group (this one first), at most [`MAX_MACHINES`].
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError>;
    /// A small picture of one computer; `None` when it has none to give (not approved yet, not up). Protected fields are blank in it.
    fn preview(&mut self, id: &str) -> Option<Image>;
    /// Ask to show a computer. Nothing changes until [`MachinesPort::decide`].
    fn show(&mut self, id: &str) -> Result<MachinesAsk, MachinesError>;
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, MachinesError>;
    /// Back to this computer's own screen (never asks).
    fn back(&mut self) -> Result<String, MachinesError>;
    /// Why the shown computer's link is not live, or the sentence about it ("Showing alpha."); empty when nothing is shown.
    fn link_words(&mut self) -> String;
    /// The shown computer's picture when it is newer than `after`, cut down to fit `max_w` by `max_h`; `None` when nothing changed or nothing is
    /// shown. Asking is looking: the core pulls frames only while somebody asks (a closed pane costs the network nothing).
    fn picture(&mut self, _after: u64, _max_w: u32, _max_h: u32) -> Option<ShownPicture> {
        None
    }
    /// The person's keyboard and pointer for the shown computer. The core routes them: its own chords come back as an outcome and are never sent.
    fn input(&mut self, _events: Vec<MachineInput>) -> Result<InputOutcome, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    /// Masters that ask to see THIS computer, waiting for the person here (the card on the host's own screen).
    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        Vec::new()
    }
    /// KI-5997: the top-bar switch read the masters that wait for this computer's person: the port tells the person where they will see it (a notice in the
    /// bell, through the core), once for each master. Nothing is answered or approved by this: the card stays a hard ask on this computer's own screen. Default:
    /// nothing.
    fn host_notice(&mut self, _waiting: &[MachinesRequest]) {}
    /// Answer one of them: allow (it may view this screen and type on it until withdrawn) or deny. Allowing asks the core.
    fn host_answer(&mut self, _id: &str, _allow: bool) -> Result<String, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    /// Whether THIS computer lets the computers of the pair group ask to see its screen (the role "display host"); `None` when the port cannot
    /// say (the view then shows no switch). Each master still needs the person's approval once, whatever this says.
    fn host_sharing(&mut self) -> Option<bool> {
        None
    }
    /// Take or give up that role. Asks the core (the same hard ask as the chat tool `machine_host`); giving it up ends a running view.
    fn host_share(&mut self, _on: bool) -> Result<String, MachinesError> {
        Err(MachinesError::Unavailable)
    }
    /// The display (counted from 0) the person named for the shown computer, by chat (`machine_show` with `display`); `None`: none was named.
    fn shown_display(&mut self) -> Option<usize> {
        None
    }
    /// The computer that is shown THIS computer's screen right now, if any (the person here is told that somebody looks).
    fn host_viewed_by(&mut self) -> Option<String> {
        None
    }
}

/// The shown computer's picture: its number, the picture cut down to what was asked, and the size of the real screen (pointer positions go in
/// the pixels of the real screen, the port scales them).
#[derive(Clone, Debug)]
pub struct ShownPicture {
    pub seq: u64,
    pub image: Image,
    pub screen_w: u32,
    pub screen_h: u32,
}

/// The in-memory port: a list of computers, a log of what was done, no network.
pub struct MemMachines {
    pub list: Vec<MachineInfo>,
    pub previews: Vec<(String, Image)>,
    pub log: Vec<String>,
    /// What reached the shown computer (kept for a test to read; never printed).
    pub typed: Vec<MachineInput>,
    /// Masters waiting for this computer's person.
    pub requests: Vec<MachinesRequest>,
    /// This computer shares its screen with approved computers (`None`: the port has no such switch).
    pub sharing: Option<bool>,
    /// The computer shown this computer's screen now.
    pub viewed_by: Option<String>,
    /// The core answers an approval with "the host has to approve this view once" and shows nothing yet (a test of the host switch).
    pub wait_for_host: bool,
    /// Ids of hosts that have not taken the role "display host": the core answers an approval for them with the host's own refusal (KI-5973).
    pub host_not_sharing: Vec<String>,
    /// The display the chat named for the shown computer (counted from 0); what [`MachinesPort::shown_display`] says.
    pub named_display: Option<usize>,
    /// Every call of [`MachinesPort::host_notice`], as the ids of the masters named (KI-5997).
    pub notices: Vec<Vec<String>>,
    asked: Option<String>,
    ctrl: bool,
    alt: bool,
}

impl MemMachines {
    pub fn new(list: Vec<MachineInfo>) -> MemMachines {
        MemMachines { list, previews: vec![], log: vec![], typed: vec![], requests: vec![], sharing: None, viewed_by: None, wait_for_host: false, host_not_sharing: vec![], named_display: None, notices: vec![], asked: None, ctrl: false, alt: false }
    }

    /// Three computers: this one, one that is up and one that is not reachable.
    pub fn sample() -> MemMachines {
        let m = |id: &str, name: &str, state: MachineState, detail: &str| MachineInfo { id: id.into(), name: name.into(), fingerprint: format!("fp-{id}"), state, detail: detail.into(), shown: false, working: false };
        MemMachines::new(vec![m("me", "bravo", MachineState::ThisComputer, ""), m("a", "alpha", MachineState::Up, ""), m("c", "charlie", MachineState::NotReachable, "it has not answered for 40 seconds")])
    }

    pub fn with_preview(mut self, id: &str, img: Image) -> MemMachines {
        self.previews.push((id.into(), img));
        self
    }
}

impl MachinesPort for MemMachines {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        Ok(self.list.iter().take(MAX_MACHINES).cloned().collect())
    }

    fn preview(&mut self, id: &str) -> Option<Image> {
        self.previews.iter().find(|(i, _)| i == id).map(|(_, p)| p.clone())
    }

    fn show(&mut self, id: &str) -> Result<MachinesAsk, MachinesError> {
        let m = self.list.iter().find(|m| m.id == id).ok_or_else(|| MachinesError::Refused("no such computer in the pair group".into()))?;
        match m.state {
            MachineState::ThisComputer => return Err(MachinesError::Refused("that is this computer: it is already shown".into())),
            MachineState::Up => {}
            other => return Err(MachinesError::Refused(format!("{} is {}{}: it cannot be shown now", m.name, other.word(), if m.detail.is_empty() { String::new() } else { format!(" ({})", m.detail) }))),
        }
        self.asked = Some(id.to_string());
        Ok(MachinesAsk { call: format!("show-{id}"), summary: format!("Show {} [{}] on this computer, with this keyboard and mouse driving it?", m.name, m.fingerprint) })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, MachinesError> {
        let id = self.asked.take().filter(|i| call == format!("show-{i}")).ok_or_else(|| MachinesError::Refused("that question is not open any more".into()))?;
        if !approve {
            self.log.push("denied".into());
            return Ok("Nothing was shown.".into());
        }
        let name = self.list.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_default();
        if self.host_not_sharing.contains(&id) {
            self.log.push(format!("not sharing {id}"));
            return Err(MachinesError::Refused(format!("{name} did not open its screen: this computer does not share its screen (it has not taken the role display-host)")));
        }
        if self.wait_for_host {
            self.log.push(format!("waiting {id}"));
            return Ok(format!("{name} has to approve this view once: a card is shown on that computer."));
        }
        for m in &mut self.list {
            m.shown = m.id == id;
        }
        self.log.push(format!("show {id}"));
        Ok(format!("Showing {name}."))
    }

    fn shown_display(&mut self) -> Option<usize> {
        self.named_display.filter(|_| self.list.iter().any(|m| m.shown))
    }

    fn back(&mut self) -> Result<String, MachinesError> {
        self.named_display = None;
        for m in &mut self.list {
            m.shown = false;
        }
        self.log.push("back".into());
        Ok("Back on this computer's own screen.".into())
    }

    fn link_words(&mut self) -> String {
        self.list.iter().find(|m| m.shown).map(|m| format!("Showing {}.", m.name)).unwrap_or_default()
    }

    fn picture(&mut self, after: u64, _max_w: u32, _max_h: u32) -> Option<ShownPicture> {
        let shown = self.list.iter().find(|m| m.shown)?.id.clone();
        let image = self.previews.iter().find(|(i, _)| *i == shown).map(|(_, p)| p.clone())?;
        (image.seq != after).then(|| ShownPicture { seq: image.seq, screen_w: image.width * 10, screen_h: image.height * 10, image })
    }

    fn input(&mut self, events: Vec<MachineInput>) -> Result<InputOutcome, MachinesError> {
        if !self.list.iter().any(|m| m.shown) {
            return Err(MachinesError::Refused("no computer is shown: nothing was sent".into()));
        }
        for ev in events {
            if let MachineInput::Key { code, down } = &ev {
                match code.as_str() {
                    "ControlLeft" | "ControlRight" => self.ctrl = *down,
                    "AltLeft" | "AltRight" => self.alt = *down,
                    "Home" if *down && self.ctrl && self.alt => {
                        self.back()?;
                        return Ok(InputOutcome::Back);
                    }
                    "KeyS" if *down && self.ctrl && self.alt => return Ok(InputOutcome::Switcher),
                    _ => {}
                }
            }
            self.typed.push(ev);
        }
        Ok(InputOutcome::Sent)
    }

    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        self.requests.clone()
    }

    fn host_notice(&mut self, waiting: &[MachinesRequest]) {
        self.notices.push(waiting.iter().map(|r| r.id.clone()).collect());
    }

    fn host_answer(&mut self, id: &str, allow: bool) -> Result<String, MachinesError> {
        let at = self.requests.iter().position(|r| r.id == id).ok_or_else(|| MachinesError::Refused("nobody waits to see this screen".into()))?;
        let r = self.requests.remove(at);
        self.log.push(format!("{} {}", if allow { "allow" } else { "deny" }, r.name));
        Ok(if allow { format!("{} may now view this screen and type on it.", r.name) } else { format!("Refused {}.", r.name) })
    }

    fn host_sharing(&mut self) -> Option<bool> {
        self.sharing
    }

    fn host_share(&mut self, on: bool) -> Result<String, MachinesError> {
        if self.sharing.is_none() {
            return Err(MachinesError::Unavailable);
        }
        self.sharing = Some(on);
        if !on {
            // giving the role up ends a running view and drops the waiting requests, as the core does
            self.viewed_by = None;
            self.requests.clear();
        }
        self.log.push(format!("share {}", if on { "on" } else { "off" }));
        Ok(if on { "This computer now shares its screen with approved computers of the pair group.".into() } else { "This computer no longer shares its screen.".into() })
    }

    fn host_viewed_by(&mut self) -> Option<String> {
        self.viewed_by.clone()
    }
}

/// A flat test picture.
pub fn flat_image(w: u32, h: u32, rgba: [u8; 4], seq: u64) -> Image {
    let data: Vec<u8> = (0..w * h).flat_map(|_| rgba).collect();
    Image { format: crate::canvas::ImageFormat::Rgba, width: w, height: h, seq, data: Arc::new(data) }
}
