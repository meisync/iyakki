//! The SDK's `MachinesPort` over the core (F-FLEET-22; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): what the Machines screen is handed.
//!
//! WHAT: [`CoreMachinesPort`] maps the five calls of the services handle (`machines_data`, `machines_act`, `machines_picture`, `machines_send`,
//! `machines_preview`) to the SDK's plain types for the signed-in person. Every change asks the core (the gate of the fake or real machine, the same
//! hard asks as the chat tools `machine_show` and `machine_host`); the port only maps and caches. It holds the master's [`InputRouter`]: the
//! master's chords (Control + Alt + Home, Control + Alt + S) are decided here, never sent, and the keys still held on the shown computer are let go
//! before the person leaves it.
//!
//! The list and the previews are cached for a moment (the view asks on every frame); a picture request is the "looking" that keeps the core's pull
//! thread alive.
//!
//! HOW TO REMOVE: delete this file, its tests and its `pub mod` line; the SAMPLE pane then has no Machines tab.

use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_shared::fleetdisplay::{InputEvent, InputRouter, MachineAct, MachineData, MachinePicture, MachinesData, MasterAction, Routed};
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::machines::{InputOutcome, MachineInfo, MachineInput, MachineState, MachinesAsk, MachinesError, MachinesPort, MachinesRequest, ShownPicture, MAX_MACHINES};

use super::AppCx;

/// How long a read of the list is good for (the view asks on every frame).
const DATA_TTL: Duration = Duration::from_millis(500);
/// How long a small preview is good for.
const PREVIEW_TTL: Duration = Duration::from_secs(3);
/// How soon a computer with no preview yet is asked again (the core fetches it in the background: the first ask finds none).
const PREVIEW_RETRY: Duration = Duration::from_millis(400);
/// The size of a preview asked for the list.
const PREVIEW_W: u32 = 160;
const PREVIEW_H: u32 = 100;

pub struct CoreMachinesPort {
    cx: AppCx,
    data: Option<(Instant, MachinesData)>,
    previews: Vec<(String, Instant, Option<Image>)>,
    router: InputRouter,
    /// The masters this port left a notice for (KI-5997).
    noticed: std::collections::BTreeSet<String>,
}

fn refused(e: String) -> MachinesError {
    MachinesError::Refused(e)
}

fn image(p: &MachinePicture) -> Option<Image> {
    let data = iyakki_shared::b64::b64_decode(&p.rgba_b64)?;
    (data.len() == (p.w as usize) * (p.h as usize) * 4 && p.w > 0 && p.h > 0).then(|| Image { format: ImageFormat::Rgba, width: p.w, height: p.h, seq: p.seq, data: Arc::new(data) })
}

fn state_of(m: &MachineData) -> (MachineState, String) {
    let s = m.state.as_str();
    if s == "this computer" {
        (MachineState::ThisComputer, String::new())
    } else if s == "up" {
        (MachineState::Up, String::new())
    } else if let Some(rest) = s.strip_prefix("not reachable") {
        (MachineState::NotReachable, rest.trim().trim_matches(|c| c == '(' || c == ')').to_string())
    } else if let Some(rest) = s.strip_prefix("refused") {
        (MachineState::Refused, rest.trim().trim_matches(|c| c == '(' || c == ')').to_string())
    } else {
        (MachineState::Unknown, String::new())
    }
}

impl CoreMachinesPort {
    pub fn new(cx: &AppCx) -> CoreMachinesPort {
        CoreMachinesPort { cx: cx.clone(), data: None, previews: vec![], router: InputRouter::new(), noticed: Default::default() }
    }

    fn audit(&self) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
        let (audit, user) = (self.cx.audit.clone(), self.cx.session.user.clone());
        Arc::new(move |a, d| audit.record(&user, a, d))
    }

    fn data(&mut self) -> Result<MachinesData, MachinesError> {
        if let Some((at, d)) = &self.data {
            if at.elapsed() < DATA_TTL {
                return Ok(d.clone());
            }
        }
        let d = self.cx.services.machines_data(self.cx.os.clone(), self.cx.os.fleet(), self.audit()).map_err(refused)?;
        self.data = Some((Instant::now(), d.clone()));
        Ok(d)
    }

    fn act(&mut self, a: MachineAct) -> Result<String, MachinesError> {
        let r = self.cx.services.machines_act(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), a).map_err(refused);
        // what the person did changes what the list says
        self.data = None;
        self.previews.clear();
        r
    }
}

impl MachinesPort for CoreMachinesPort {
    fn machines(&mut self) -> Result<Vec<MachineInfo>, MachinesError> {
        let d = self.data()?;
        let mut out: Vec<MachineInfo> = d
            .machines
            .iter()
            .map(|m| {
                let (state, detail) = state_of(m);
                MachineInfo { id: m.id.clone(), name: m.name.clone(), fingerprint: m.fingerprint.clone(), state, detail, shown: m.shown, working: m.working }
            })
            .collect();
        // this computer first
        out.sort_by_key(|m| m.state != MachineState::ThisComputer);
        out.truncate(MAX_MACHINES);
        Ok(out)
    }

    fn preview(&mut self, id: &str) -> Option<Image> {
        if let Some((_, at, img)) = self.previews.iter().find(|(i, _, _)| i == id) {
            if at.elapsed() < if img.is_some() { PREVIEW_TTL } else { PREVIEW_RETRY } {
                return img.clone();
            }
        }
        // only a computer that is up and is not this one has a picture to ask for
        let up = self.data().ok()?.machines.iter().any(|m| m.id == id && !m.me && m.state == "up");
        let img = if up { self.cx.services.machines_preview(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), id, PREVIEW_W, PREVIEW_H).ok().and_then(|p| image(&p)) } else { None };
        self.previews.retain(|(i, _, _)| i != id);
        self.previews.push((id.to_string(), Instant::now(), img.clone()));
        img
    }

    fn show(&mut self, id: &str) -> Result<MachinesAsk, MachinesError> {
        let d = self.data()?;
        let m = d.machines.iter().find(|m| m.id == id).ok_or_else(|| refused("no such computer in the pair group".into()))?;
        let (state, detail) = state_of(m);
        match state {
            MachineState::ThisComputer => return Err(refused("that is this computer: it is already shown".into())),
            MachineState::Up => {}
            other => return Err(refused(format!("{} is {}{}: it cannot be shown now", m.name, other.word(), if detail.is_empty() { String::new() } else { format!(" ({detail})") }))),
        }
        Ok(MachinesAsk { call: format!("show-{id}"), summary: format!("Show {} [{}] on this computer, with this keyboard and mouse driving it?", m.name, m.fingerprint) })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, MachinesError> {
        let id = call.strip_prefix("show-").ok_or_else(|| refused("that question is not open any more".into()))?.to_string();
        if !approve {
            return Ok("Nothing was shown.".into());
        }
        self.act(MachineAct::Show(id))
    }

    fn back(&mut self) -> Result<String, MachinesError> {
        // the keys still held on the shown computer are let go first, then the view ends
        let release = self.router.set_shown(false);
        if !release.is_empty() {
            let _ = self.cx.services.machines_send(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), release);
        }
        self.act(MachineAct::Back)
    }

    fn link_words(&mut self) -> String {
        self.data().map(|d| d.link_words).unwrap_or_default()
    }

    fn picture(&mut self, after: u64, max_w: u32, max_h: u32) -> Option<ShownPicture> {
        let p = self.cx.services.machines_picture(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), after, max_w, max_h).ok()??;
        let image = image(&p)?;
        Some(ShownPicture { seq: p.seq, image, screen_w: p.src_w.max(p.w), screen_h: p.src_h.max(p.h) })
    }

    fn input(&mut self, events: Vec<MachineInput>) -> Result<InputOutcome, MachinesError> {
        if self.data()?.machines.iter().all(|m| !m.shown) {
            return Err(refused("no computer is shown: nothing was sent".into()));
        }
        if !self.router.shown() {
            self.router.set_shown(true);
        }
        let mut send: Vec<InputEvent> = vec![];
        let mut outcome = InputOutcome::Sent;
        for e in events {
            let ev = match e {
                MachineInput::Key { code, down } => InputEvent::Key { code, down },
                MachineInput::Text(t) => InputEvent::Text(t),
                MachineInput::Pointer { x, y, buttons } => InputEvent::Pointer { x, y, buttons },
                MachineInput::Wheel { dx, dy } => InputEvent::Wheel { dx, dy },
            };
            match self.router.route(ev) {
                Routed::Local | Routed::Swallowed => {}
                Routed::Forward(v) => send.extend(v),
                Routed::Master { action, release } => {
                    // the keys still held on the shown computer are let go before the person leaves it; the chord itself is never sent
                    send.extend(release);
                    outcome = match action {
                        MasterAction::Back => InputOutcome::Back,
                        MasterAction::Switcher => InputOutcome::Switcher,
                    };
                    break;
                }
            }
        }
        // coming back is decided here and never waits for the other computer: the key-ups for it are best effort (a link that is dead refuses
        // them in words), and the view ends whatever they said. A dead link must never hold this keyboard (F-FLEET-21).
        if outcome == InputOutcome::Back {
            if !send.is_empty() {
                let _ = self.cx.services.machines_send(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), send);
            }
            self.router.set_shown(false);
            self.act(MachineAct::Back)?;
            return Ok(outcome);
        }
        if !send.is_empty() {
            self.cx.services.machines_send(self.cx.os.clone(), self.cx.os.fleet(), self.audit(), send).map_err(refused)?;
        }
        Ok(outcome)
    }

    fn host_requests(&mut self) -> Vec<MachinesRequest> {
        self.data().map(|d| d.requests.into_iter().map(|r| MachinesRequest { id: r.id, name: r.name, fingerprint: r.fingerprint }).collect()).unwrap_or_default()
    }

    /// KI-5997: one notice in the signed-in person's bell for each master that asks to see this screen (through the core, `cx.notify`), so a person who never
    /// opens the Machines tile still hears of it. It answers nothing: the card stays a hard ask on this computer's own screen. A master already told about (here,
    /// or an unread notice of the same title in the bell) is not told again.
    fn host_notice(&mut self, waiting: &[MachinesRequest]) {
        let user = self.cx.session.user.clone();
        for r in waiting {
            if !self.noticed.insert(r.id.clone()) {
                continue;
            }
            let title = format!("{} [{}] asks to see this screen", r.name, r.fingerprint);
            if self.cx.inbox().list(&user).iter().any(|n| !n.read && n.title == title) {
                continue;
            }
            let body = format!("{} asks to see this computer's screen and type on it. Open Machines (Control + Alt + S) and answer on this screen; check that the fingerprint {} is the one that computer shows.", r.name, r.fingerprint);
            if let Err(e) = self.cx.notify(&user, iyakki_shared::inbox::Kind::Warning, &title, &body, Some(iyakki_shared::inbox::Link::new("machines", ""))) {
                log::info!("machines: no notice for the request of {}: {e}", r.name);
                self.noticed.remove(&r.id);
            }
        }
    }

    fn host_answer(&mut self, id: &str, allow: bool) -> Result<String, MachinesError> {
        self.act(if allow { MachineAct::Approve(id.to_string()) } else { MachineAct::Refuse(id.to_string()) })
    }

    /// Whether this computer shares its screen with approved computers (`None`: the core could not be read, so the page shows no switch).
    fn host_sharing(&mut self) -> Option<bool> {
        self.data().ok().map(|d| d.host_on)
    }

    /// The person's own switch for the role: the core is asked (the same hard ask as the chat tool `machine_host`); its sentence comes back.
    fn host_share(&mut self, on: bool) -> Result<String, MachinesError> {
        self.act(MachineAct::HostOn(on))
    }

    fn shown_display(&mut self) -> Option<usize> {
        self.data().ok().and_then(|d| d.shown_display).map(|n| (n as usize).saturating_sub(1))
    }

    fn host_viewed_by(&mut self) -> Option<String> {
        self.data().ok().and_then(|d| d.viewed_by)
    }
}

#[cfg(test)]
#[path = "machines_port_tests.rs"]
mod tests;
