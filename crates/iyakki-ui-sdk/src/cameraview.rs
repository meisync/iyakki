//! `CameraView`: live camera pictures as a component an SDK app places in its layout (docs/development/UI-SDK.md, "Embedding camera views").
//!
//! The app keeps a `CameraView` in its state, gives it a [`CameraPort`] (the core's), a [`ViewConfig`] and an action number range, and a
//! rectangle to draw in. What the view shows, in the order a person meets it: the cameras the person may watch (a list to tick, or the
//! cameras the app named), the consent card ("Allow while this app is open", "Allow for this session", "Always allow this app" and "Deny" on the card of a whole view in every app, D-CAM-CONSENT-CHOICES-1211; nothing is pulled before a yes), then the live pictures: one camera or a
//! grid of up to 4, a sign while pictures are being pulled, a name and a state sentence on each cell, the owner's motion zones and recent
//! motion boxes over the picture (read only), a REC mark on a camera that is being recorded, a snapshot button (a card every time), pan, tilt
//! and zoom buttons when the camera has them (a card the first time), full screen, and Close. A hidden view pulls nothing.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick(t)):  cams.tick(t)                         event(Action): if cams.owns(a) { cams.action(a) }
//! event(Key):      cams.key(k) while it has the focus   pane hidden or shown: cams.set_visible(v)
//! view:            cams.draw(c, th, &metrics, rect)     leaving the screen: cams.close()
//! ```
//! Pictures are never queued: each tick the view asks for the newest one newer than what it has, at most 5 times a second for a grid cell and
//! 10 for one large camera (the core's own caps), keeps one picture per camera, and draws it letterboxed with [`Canvas::image`]. Colours come
//! from the theme and sizes from the metrics only.

use std::collections::BTreeMap;

use crate::cameras::*;
use crate::canvas::{contain, fit, Canvas, Hit, Image, ImageFormat, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::{Gesture, UiKey};
use crate::scrollroute::DragWheel;
use crate::geom::Rect;
use crate::size::{Metrics, SizeClass, TypeRole};
use crate::tokens::{Line, Radius, Space};
use crate::theme::Theme;

/// How many action numbers a camera view uses, from the base the app gave it.
pub const ACTIONS: u32 = 42;
/// The words of the three yes buttons on the card of a whole view, in every app (D-CAM-CONSENT-CHOICES-1211): the first is the default.
pub const ALLOW_OPEN_LABEL: &str = "Allow while this app is open";
pub const REMEMBER_LABEL: &str = "Allow for this session";
/// The one extra button of a core that does not keep the three answers yet (the Cameras app's card only).
pub const LEGACY_REMEMBER_LABEL: &str = "Allow and remember until I sign out";
pub const ALWAYS_LABEL: &str = "Always allow this app";
/// D-CAM-CONSENT-ALL-1212: this one opening only; nothing is kept.
pub const ONCE_LABEL: &str = "Allow just this once";
const A_SHOW: u32 = 0;
const A_ALLOW: u32 = 1;
const A_DENY: u32 = 2;
const A_SNAP: u32 = 3;
const A_CLOSE: u32 = 4;
const A_FULL: u32 = 5;
const A_CELL: u32 = 6; // 6..=9
const A_PTZ: u32 = 10; // 10..=16: left, right, up, down, zoom in, zoom out, stop
const A_REFRESH: u32 = 17;
const A_RETRY: u32 = 18;
/// Allow for this session (until sign-out); on a card that offers the choices, `remember`, which the core sets on the card of a whole view.
const A_REMEMBER: u32 = 19;
/// D-CAM-CONSENT-CHOICES-1211: Always allow this app (kept on the device for the app and these cameras).
const A_ALWAYS: u32 = 40;
/// D-CAM-CONSENT-ALL-1212: Just this once (nothing is kept).
const A_ONCE: u32 = 41;
const A_PICK: u32 = 20; // 20..=39
const MAX_PICK_ROWS: usize = 20;
/// Pictures a second for a grid cell and for one large camera (the core's caps; asking faster gets `None`).
pub const FPS_SMALL: u64 = 5;
pub const FPS_LARGE: u64 = 10;
const EVENTS_EVERY_MS: u64 = 250;
const STATE_EVERY_MS: u64 = 1000;
const OVERLAY_EVERY_MS: u64 = 1000;
const MAX_MARKS: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct ViewConfig {
    /// The cameras to show without asking the person to choose (ids from the list); empty: the person ticks them.
    pub cameras: Vec<String>,
    /// What the card says besides the app's name ("Doorbell panel").
    pub label: String,
    /// The pictures' format: `Rgba` for a pixel canvas, `Jpeg` for a canvas that makes a display list for a browser or client.
    pub format: ImageFormat,
}

impl Default for ViewConfig {
    fn default() -> ViewConfig {
        ViewConfig { cameras: Vec::new(), label: String::new(), format: ImageFormat::Rgba }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// The list of cameras.
    Picking,
    /// The card is shown.
    Consent,
    Live,
    /// The person said no, or the core could not ask.
    Denied(String),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub call: String,
    pub action: CamAction,
    pub camera: String,
    pub summary: String,
    pub detail: String,
    /// The card offers the three yes answers: while this app is open, this session, always (D-CAM-CONSENT-CHOICES-1211).
    pub remember: bool,
    /// The port keeps all three yes answers, so the card shows them (`remember` and [`CameraPort::offers_choices`]).
    pub choices: bool,
}

pub struct CameraView {
    port: Box<dyn CameraPort>,
    cfg: ViewConfig,
    base: u32,
    stage: Stage,
    listed: bool,
    list: Vec<CamInfo>,
    picked: Vec<String>,
    /// The saved choice, or else the only camera of the computer, was opened without a tick (once per view; a Close returns to the list).
    auto_single_done: bool,
    /// The first row of the list of cameras that is shown (the wheel and the Up and Down keys move it).
    pick_scroll: usize,
    /// A finger's drag over the list of cameras as wheel steps (F-SDK-870, lane W6-1).
    drag: DragWheel,
    shown: Vec<CamInfo>,
    frames: BTreeMap<String, Image>,
    fetched_at: BTreeMap<String, u64>,
    cell_err: BTreeMap<String, String>,
    overlays: BTreeMap<String, Overlay>,
    card: Option<Card>,
    enlarged: Option<usize>,
    fullscreen: bool,
    indicator: bool,
    visible: bool,
    note: Option<String>,
    error: Option<String>,
    now: u64,
    events_at: Option<u64>,
    state_at: Option<u64>,
    overlay_at: Option<u64>,
    /// F-SDK-8906: whether the last heartbeat may have changed the picture of the view (see [`CameraView::changed_by_tick`]).
    tick_changed: bool,
    /// The view has the keyboard focus (the host says so): `y`, `n`, `s` and the arrows work.
    pub focused: bool,
}

fn due(now: u64, last: Option<u64>, every: u64) -> bool {
    last.is_none_or(|t| now.saturating_sub(t) >= every)
}

/// How many rows of buttons the pane has room for under at least two lines of the question: 5 (four yes answers and Deny) down to 1 (Allow and Deny side by side).
fn choice_rows(m: &Metrics, h: f32, avail: f32) -> u8 {
    let step = h + m.gap(Space::Sm);
    let room = avail - m.size(TypeRole::Label) - m.size(TypeRole::Label);
    ((room / step) as i32).clamp(1, 5) as u8
}

impl CameraView {
    pub fn new(port: Box<dyn CameraPort>, cfg: ViewConfig, action_base: u32) -> CameraView {
        CameraView { port, cfg, base: action_base, stage: Stage::Picking, listed: false, list: Vec::new(), picked: Vec::new(), auto_single_done: false, pick_scroll: 0, drag: DragWheel::new(), shown: Vec::new(), frames: BTreeMap::new(), fetched_at: BTreeMap::new(), cell_err: BTreeMap::new(), overlays: BTreeMap::new(), card: None, enlarged: None, fullscreen: false, indicator: false, visible: true, note: None, error: None, now: 0, events_at: None, state_at: None, overlay_at: None, tick_changed: true, focused: true }
    }

    /// Whether an action number belongs to this view.
    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    /// The sign: pictures are being pulled now.
    pub fn indicator(&self) -> bool {
        self.indicator
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    /// The camera filling the view, if one does.
    pub fn enlarged(&self) -> Option<&CamInfo> {
        self.enlarged.and_then(|i| self.shown.get(i))
    }

    pub fn shown(&self) -> &[CamInfo] {
        &self.shown
    }

    /// The last refusal or failure as a sentence.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The sentence about the last snapshot ("Saved camera-front.jpg in Pictures").
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The newest picture the view holds for a camera.
    pub fn frame_of(&self, camera: &str) -> Option<&Image> {
        self.frames.get(camera)
    }

    /// The sentence shown in a camera's cell when it has no picture or a failure.
    pub fn cell_error(&self, camera: &str) -> Option<&str> {
        self.cell_err.get(camera).map(String::as_str)
    }

    /// The view is on screen or hidden (a tab behind, a pane scrolled away). A hidden view pulls nothing and tells the core.
    pub fn set_visible(&mut self, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if matches!(self.stage, Stage::Live | Stage::Consent) {
            if let Err(e) = self.port.set_visible(visible) {
                self.error = Some(e);
            }
        }
        if !visible {
            self.indicator = false;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    // ------------------------------------------------------------------------------------------ the clock

    /// The heartbeat (`now_ms` from the host's `Tick`). Reads the core at the view's own pace: events four times a second, the state and the
    /// overlays once a second, pictures as often as the cells allow, none while hidden.
    pub fn tick(&mut self, now_ms: u64) {
        self.tick_changed = self.tick_inner(now_ms);
    }

    /// F-SDK-8906: did the last [`CameraView::tick`] change anything the view draws? A view that is not live (the list, the consent card, denied, closed) changes only when it
    /// listed the cameras for the first time or an event arrived; a live and visible one pulls pictures, state and overlays at every beat, so it always may have.
    pub fn changed_by_tick(&self) -> bool {
        self.tick_changed
    }

    fn tick_inner(&mut self, now_ms: u64) -> bool {
        self.now = now_ms;
        let mut changed = false;
        if !self.listed && self.stage == Stage::Picking {
            changed = true;
            self.refresh();
            if !self.cfg.cameras.is_empty() && self.stage == Stage::Picking && self.error.is_none() {
                let ids = self.cfg.cameras.clone();
                self.open(&ids);
            } else if self.cfg.cameras.is_empty() && !self.auto_single_done && self.stage == Stage::Picking && self.error.is_none() {
                // Once per view: a Close goes back to the list and stays there. The consent card, or the remembered yes, still decides about the pictures.
                self.auto_single_done = true;
                // the person's saved choice (owner 2026-12-04, Lenovo: "it has to save the config"): the cameras still visible open at once and stay ticked
                let saved: Vec<String> = self.port.saved_view().into_iter().filter(|s| self.list.iter().any(|c| c.id == *s)).take(MAX_CELLS).collect();
                if !saved.is_empty() {
                    self.picked = saved.clone();
                    self.open(&saved);
                } else if self.list.len() == 1 {
                    // nothing saved, one camera: there is nothing to choose (Lenovo, 2026-12-04: the list asked to tick it and press Show at every open)
                    let ids = vec![self.list[0].id.clone()];
                    self.open(&ids);
                }
            }
        }
        if due(now_ms, self.events_at, EVENTS_EVERY_MS) {
            self.events_at = Some(now_ms);
            changed |= self.poll_events();
        }
        if !matches!(self.stage, Stage::Live) || !self.visible {
            return changed;
        }
        if due(now_ms, self.state_at, STATE_EVERY_MS) {
            self.state_at = Some(now_ms);
            self.poll_state();
        }
        if self.stage != Stage::Live {
            return true;
        }
        self.pull_frames();
        if due(now_ms, self.overlay_at, OVERLAY_EVERY_MS) {
            self.overlay_at = Some(now_ms);
            self.pull_overlays();
        }
        true
    }

    fn visible_cells(&self) -> Vec<usize> {
        match self.enlarged {
            Some(i) if i < self.shown.len() => vec![i],
            _ => (0..self.shown.len()).collect(),
        }
    }

    fn pull_frames(&mut self) {
        let cells = self.visible_cells();
        let gap = 1000 / if cells.len() == 1 && self.enlarged.is_some() { FPS_LARGE } else { FPS_SMALL };
        for i in cells {
            let id = self.shown[i].id.clone();
            if self.fetched_at.get(&id).is_some_and(|t| self.now.saturating_sub(*t) < gap) {
                continue;
            }
            self.fetched_at.insert(id.clone(), self.now);
            let after = self.frames.get(&id).map(|f| f.seq).unwrap_or(0);
            match self.port.frame(&id, after, self.cfg.format).map(|f| f.map(fit_to_limit)) {
                Ok(Some(img)) if img.check().is_ok() => {
                    self.frames.insert(id.clone(), img);
                    self.cell_err.remove(&id);
                }
                Ok(Some(_)) => {
                    self.cell_err.insert(id, "The picture could not be read.".into());
                }
                Ok(None) => {}
                Err(e) => {
                    self.cell_err.insert(id, e);
                }
            }
        }
    }

    fn pull_overlays(&mut self) {
        for i in self.visible_cells() {
            let id = self.shown[i].id.clone();
            if let Ok(o) = self.port.overlay(&id) {
                self.overlays.insert(id, o);
            }
        }
    }

    fn poll_state(&mut self) {
        match self.port.state() {
            Ok(st) => {
                self.indicator = st.indicator && self.visible;
                for c in st.cameras {
                    if let Some(s) = self.shown.iter_mut().find(|s| s.id == c.id) {
                        *s = c;
                    }
                }
                match st.phase {
                    Phase::Denied(why) => self.stage = Stage::Denied(why),
                    Phase::Closed => self.stage = Stage::Closed,
                    Phase::Open => {
                        if self.stage == Stage::Consent {
                            self.stage = Stage::Live;
                        }
                    }
                    Phase::AwaitingConsent => {}
                }
            }
            Err(e) => {
                self.error = Some(e);
                self.indicator = false;
            }
        }
    }

    /// True when events arrived (the screen may have changed).
    fn poll_events(&mut self) -> bool {
        let evs = self.port.events();
        if evs.is_empty() {
            return false;
        }
        for e in evs {
            match e {
                CamEvent::Approval { call, action, camera, summary, detail, remember } => {
                    let choices = remember && self.port.offers_choices();
                    self.card = Some(Card { call, action, camera, summary, detail, remember, choices })
                }
                CamEvent::Decision { call, action, approved, .. } => {
                    if self.card.as_ref().is_some_and(|c| c.call == call) {
                        self.card = None;
                    }
                    if action == CamAction::View && !approved {
                        self.stage = Stage::Denied("You said no.".into());
                        self.indicator = false;
                    }
                }
                CamEvent::Motion { camera, mark } => {
                    let o = self.overlays.entry(camera).or_default();
                    o.marks.retain(|m| m.id != mark.id);
                    o.marks.push(mark);
                    if o.marks.len() > MAX_MARKS {
                        o.marks.remove(0);
                    }
                }
                CamEvent::Snapshot { file, folder, .. } => self.note = Some(format!("Saved {file} in {folder}.")),
                CamEvent::Failed { camera, error, .. } => {
                    self.error = Some(error.clone());
                    if self.shown.iter().any(|c| c.id == camera) {
                        self.cell_err.insert(camera, error);
                    }
                }
                CamEvent::Status { camera, status, detail } => {
                    if let Some(c) = self.shown.iter_mut().find(|c| c.id == camera) {
                        c.status = status;
                        c.detail = detail;
                    }
                }
            }
        }
        // a card for the whole view moves the stage; the state tells the rest
        if self.card.as_ref().is_some_and(|c| c.action == CamAction::View) && self.stage == Stage::Picking {
            self.stage = Stage::Consent;
        }
        if self.stage == Stage::Consent || self.stage == Stage::Live {
            self.state_at = Some(self.now);
            self.poll_state();
        }
        true
    }

    fn refresh(&mut self) {
        match self.port.list() {
            Ok(l) => {
                self.picked.retain(|p| l.iter().any(|c| c.id == *p));
                self.list = l;
                self.error = None;
            }
            Err(e) => {
                self.list.clear();
                self.error = Some(e);
            }
        }
        self.listed = true;
    }

    /// Open a view; `true` when the core made it (a card or a view that is open at once), `false` when it refused.
    fn open(&mut self, ids: &[String]) -> bool {
        self.error = None;
        self.note = None;
        match self.port.open(ids, ids.len() == 1, &self.cfg.label) {
            Ok(cams) => {
                self.shown = cams;
                self.frames.clear();
                self.fetched_at.clear();
                self.cell_err.clear();
                self.overlays.clear();
                self.enlarged = (self.shown.len() == 1).then_some(0);
                self.fullscreen = false;
                self.stage = Stage::Consent;
                self.events_at = None;
                self.poll_events();
                // F-SDK-9980: a view the core opened at once (a remembered yes) has no card; the state says Open and the view goes live
                if self.stage == Stage::Consent && self.card.is_none() {
                    self.poll_state();
                }
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    /// Close the view: nothing more is pulled, the core is told, the list comes back.
    pub fn close(&mut self) {
        if !matches!(self.stage, Stage::Picking | Stage::Closed) {
            self.port.close();
        }
        self.stage = Stage::Picking;
        self.shown.clear();
        self.frames.clear();
        self.overlays.clear();
        self.cell_err.clear();
        self.card = None;
        self.enlarged = None;
        self.fullscreen = false;
        self.indicator = false;
        self.note = None;
        self.listed = false;
        self.cfg.cameras.clear();
    }

    // ------------------------------------------------------------------------------------------ input

    /// An action number of this view was used (a tap, a click, Enter on a control). `true` if it was one of ours.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let k = a - self.base;
        match k {
            A_SHOW => {
                let ids = self.picked.clone();
                // the choice is kept only when the core made the view (never after a refusal); a failure to keep it is said, the view goes on
                if !ids.is_empty() && self.open(&ids) {
                    if let Err(e) = self.port.save_view(&ids) {
                        self.error = Some(format!("Your choice of cameras could not be kept: {e}"));
                    }
                }
            }
            A_ALLOW => self.allow(),
            A_DENY => self.decide(false),
            A_REMEMBER => self.decide_scope(CamGrantScope::Session),
            A_ALWAYS if self.card.as_ref().is_some_and(|c| c.choices) => self.decide_scope(CamGrantScope::Always),
            A_ONCE if self.card.as_ref().is_some_and(|c| c.choices) => self.decide_scope(CamGrantScope::Once),
            A_SNAP => self.snapshot(),
            A_CLOSE => self.close(),
            A_FULL => {
                if self.enlarged.is_some() {
                    self.fullscreen = !self.fullscreen;
                } else if !self.shown.is_empty() {
                    self.enlarged = Some(0);
                    self.fullscreen = true;
                }
            }
            c if (A_CELL..A_CELL + 4).contains(&c) => {
                let i = (c - A_CELL) as usize;
                if i < self.shown.len() && self.shown.len() > 1 {
                    self.enlarged = if self.enlarged == Some(i) { None } else { Some(i) };
                    self.fullscreen = false;
                    self.fetched_at.clear();
                }
            }
            p if (A_PTZ..A_PTZ + 7).contains(&p) => self.ptz((p - A_PTZ) as usize),
            A_REFRESH => {
                self.listed = false;
                self.refresh();
            }
            A_RETRY => {
                self.stage = Stage::Picking;
                self.shown.clear();
                self.listed = false;
                self.error = None;
            }
            r if (A_PICK..A_PICK + MAX_PICK_ROWS as u32).contains(&r) => {
                if let Some(c) = self.list.get((r - A_PICK) as usize) {
                    let id = c.id.clone();
                    if let Some(p) = self.picked.iter().position(|x| *x == id) {
                        self.picked.remove(p);
                    } else if self.picked.len() < MAX_CELLS {
                        self.picked.push(id);
                    } else {
                        self.error = Some(format!("A view shows at most {MAX_CELLS} cameras."));
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// The first yes button: on a card that offers the choices it is "while this app is open" (the default); on any other card a plain yes.
    fn allow(&mut self) {
        if self.card.as_ref().is_some_and(|c| c.choices) {
            self.decide_scope(CamGrantScope::WhileOpen);
        } else {
            self.decide(true);
        }
    }

    /// The person's yes kept for `scope`. Only a card that offered the choices (`remember`) is answered so; any other card is left as it is (the core
    /// refuses it as well).
    fn decide_scope(&mut self, scope: CamGrantScope) {
        let Some(card) = self.card.clone().filter(|c| c.remember) else { return };
        if let Err(e) = self.port.decide_scope(&card.call, scope) {
            self.error = Some(e);
            return;
        }
        self.card = None;
        self.events_at = None;
        self.poll_events();
        self.state_at = None;
        if self.stage == Stage::Consent || self.stage == Stage::Live {
            self.poll_state();
        }
    }

    /// The kept yes answers (for a Settings list or an app's own page); empty when the port keeps none.
    pub fn grants(&mut self) -> Vec<crate::cameras::CamGrant> {
        self.port.grants().unwrap_or_default()
    }

    /// Remove the kept yes of `app`; `false` (with the sentence in the error line) when the port refused.
    pub fn remove_grant(&mut self, app: &str) -> bool {
        match self.port.remove_grant(app) {
            Ok(()) => true,
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    fn decide(&mut self, approve: bool) {
        let Some(card) = self.card.clone() else { return };
        if let Err(e) = self.port.decide(&card.call, approve) {
            self.error = Some(e);
            return;
        }
        self.card = None;
        self.events_at = None;
        self.poll_events();
        self.state_at = None;
        if self.stage == Stage::Consent || self.stage == Stage::Live {
            self.poll_state();
        }
    }

    fn snapshot(&mut self) {
        let Some(c) = self.enlarged().or(self.shown.first()).map(|c| c.id.clone()) else { return };
        self.note = None;
        match self.port.snapshot(&c) {
            Ok(_) => {
                self.events_at = None;
                self.poll_events();
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn ptz(&mut self, which: usize) {
        let Some(c) = self.enlarged().filter(|c| c.ptz).map(|c| c.id.clone()) else { return };
        let s = 0.5;
        let cmd = match which {
            0 => Ptz::Move { pan: -s, tilt: 0.0, zoom: 0.0 },
            1 => Ptz::Move { pan: s, tilt: 0.0, zoom: 0.0 },
            2 => Ptz::Move { pan: 0.0, tilt: s, zoom: 0.0 },
            3 => Ptz::Move { pan: 0.0, tilt: -s, zoom: 0.0 },
            4 => Ptz::Move { pan: 0.0, tilt: 0.0, zoom: s },
            5 => Ptz::Move { pan: 0.0, tilt: 0.0, zoom: -s },
            _ => Ptz::Stop,
        };
        match self.port.ptz(&c, cmd) {
            Ok(_) => {
                self.events_at = None;
                self.poll_events();
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// The wheel (or a finger's steps) over the list of cameras: positive goes towards the first row, negative towards the last. `true` if it was used.
    pub fn wheel(&mut self, n: i32) -> bool {
        if self.stage != Stage::Picking {
            return false;
        }
        let by = n.unsigned_abs() as usize;
        self.pick_scroll = if n >= 0 { self.pick_scroll.saturating_sub(by) } else { (self.pick_scroll + by).min(MAX_PICK_ROWS) };
        true
    }

    /// A finger's drag over the list of cameras scrolls it like the wheel (the list follows the finger). `true` when the gesture was the list's;
    /// only the list of cameras takes a drag (a live picture does not). To remove: this method, the `drag` field and its `frame` call in `draw`.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        if self.stage != Stage::Picking {
            return false;
        }
        match self.drag.feed(g) {
            Some(n) => {
                if n != 0 {
                    self.wheel(n);
                }
                true
            }
            None => false,
        }
    }

    /// A key while the view has the focus. `true` if it was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        if !self.focused {
            return false;
        }
        let live = self.stage == Stage::Live;
        match k {
            UiKey::Char('y') | UiKey::Char('Y') if self.card.is_some() => self.allow(),
            UiKey::Char('r') | UiKey::Char('R') if self.card.as_ref().is_some_and(|c| c.remember) => self.decide_scope(CamGrantScope::Session),
            UiKey::Char('a') | UiKey::Char('A') if self.card.as_ref().is_some_and(|c| c.choices) => self.decide_scope(CamGrantScope::Always),
            UiKey::Char('o') | UiKey::Char('O') if self.card.as_ref().is_some_and(|c| c.choices) => self.decide_scope(CamGrantScope::Once),
            UiKey::Char('n') | UiKey::Char('N') if self.card.is_some() => self.decide(false),
            UiKey::Esc if self.fullscreen => self.fullscreen = false,
            UiKey::Esc if live && self.enlarged.is_some() && self.shown.len() > 1 => self.enlarged = None,
            UiKey::Esc if !matches!(self.stage, Stage::Picking) => self.close(),
            UiKey::Char('s') | UiKey::Char('S') if live && self.card.is_none() => self.snapshot(),
            UiKey::Char('f') | UiKey::Char('F') if live => {
                self.action(self.base + A_FULL);
            }
            UiKey::Char(c) if live && ('1'..='4').contains(&c) => {
                self.action(self.base + A_CELL + (c as u32 - '1' as u32));
            }
            UiKey::Down if self.stage == Stage::Picking => {
                self.wheel(-1);
            }
            UiKey::Up if self.stage == Stage::Picking => {
                self.wheel(1);
            }
            UiKey::Left if live => self.ptz(0),
            UiKey::Right if live => self.ptz(1),
            UiKey::Up if live => self.ptz(2),
            UiKey::Down if live => self.ptz(3),
            UiKey::Enter if self.stage == Stage::Picking => {
                self.action(self.base + A_SHOW);
            }
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------------------------------------ drawing

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        // a finger moves the list one row for each row it passes (the row is a button high with a small gap, as `draw_picking` lays them out)
        self.drag.frame(area, self.button_h(m) + m.gap(Space::Xs));
        c.rrect(area, m.radius(Radius::Md), th.well);
        let pad = (m.gutter() / 2.0).max(m.gap(Space::Sm));
        let inner = Rect::new(area.x + pad, area.y + pad, (area.w - 2.0 * pad).max(0.0), (area.h - 2.0 * pad).max(0.0));
        c.clipped(area, &mut |cc| {
            if self.fullscreen && self.stage == Stage::Live {
                self.draw_live(cc, th, m, area, true);
                return;
            }
            let body = self.draw_header(cc, th, m, inner);
            match self.stage.clone() {
                Stage::Picking => self.draw_picking(cc, th, m, body),
                Stage::Consent => self.draw_consent(cc, th, m, body),
                Stage::Live => self.draw_live(cc, th, m, body, false),
                Stage::Denied(why) => self.draw_message(cc, th, m, body, "Not shown", &why, true),
                Stage::Closed => self.draw_message(cc, th, m, body, "The view was closed", "Open it again from the list.", true),
            }
        });
    }

    fn button_h(&self, m: &Metrics) -> f32 {
        m.control_h().max(m.size(TypeRole::Label) * 1.6)
    }

    /// The title, the sign and the error line; returns what is left.
    fn draw_header(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> Rect {
        let size = m.size(TypeRole::Label);
        let mut y = r.y;
        let live = self.stage == Stage::Live;
        let title = if live && !self.shown.is_empty() { self.shown.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", ") } else { "Cameras".to_string() };
        let sign = if self.indicator { "\u{25CF} Live" } else { "" };
        let sign_w = if sign.is_empty() { 0.0 } else { c.measure(size, sign, TextStyle::Bold) + m.gap(Space::Md) };
        let t = fit(c, size, &title, TextStyle::Bold, (r.w - sign_w).max(0.0));
        c.text(r.x, y, size, th.text, &t, TextStyle::Bold);
        if !sign.is_empty() {
            c.text(r.right() - sign_w + m.gap(Space::Md), y, size, th.err, sign, TextStyle::Bold);
        }
        y += size * 1.5;
        for line in self.error.iter().chain(self.note.iter()).cloned().collect::<Vec<_>>() {
            let col = if self.error.as_deref() == Some(line.as_str()) { th.err } else { th.ok };
            for l in wrap(c, m.size(TypeRole::Small), TextStyle::Regular, &line, r.w) {
                if y + m.size(TypeRole::Small) > r.bottom() {
                    break;
                }
                c.text(r.x, y, m.size(TypeRole::Small), col, &l, TextStyle::Regular);
                y += m.size(TypeRole::Small) * 1.3;
            }
        }
        Rect::new(r.x, y + 2.0, r.w, (r.bottom() - y - 2.0).max(0.0))
    }

    fn draw_picking(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let size = m.size(TypeRole::Body);
        if self.list.is_empty() {
            let msg = if self.error.is_some() { "No cameras to show." } else { "No cameras that you may watch." };
            c.text(r.x, r.y, size, th.muted, msg, TextStyle::Regular);
            let h = self.button_h(m);
            crate::widgets::button(c, th, m, Rect::new(r.x, r.y + size * 1.6, r.w.min(m.em(10.7)), h), "Refresh", self.base + A_REFRESH, false);
            return;
        }
        let h = self.button_h(m);
        let mut y = r.y;
        let reserve = h + m.gap(Space::Md);
        let list: Vec<CamInfo> = self.list.iter().take(MAX_PICK_ROWS).cloned().collect();
        let step = h + m.gap(Space::Xs);
        let cap = (((r.h - reserve) / step).floor() as usize).max(1);
        self.pick_scroll = self.pick_scroll.min(list.len().saturating_sub(cap));
        let first = self.pick_scroll;
        let mut last = first;
        for (i, cam) in list.iter().enumerate().skip(first) {
            if y + h > r.bottom() - reserve {
                break;
            }
            let on = self.picked.contains(&cam.id);
            let label = format!("{} {} ({})", if on { "[x]" } else { "[ ]" }, cam.name, cam.status.word());
            crate::widgets::row(c, th, m, Rect::new(r.x, y, r.w, h), &label, on, self.base + A_PICK + i as u32);
            y += step;
            last = i + 1;
        }
        let before = first;
        let after = list.len() - last;
        if before + after > 0 {
            let word = match (before > 0, after > 0) {
                (true, true) => format!("{before} above and {after} below: scroll for more."),
                (true, false) => format!("{before} above: scroll up for more."),
                _ => format!("{after} more: scroll down for them."),
            };
            c.text(r.x, (r.bottom() - reserve - size * 1.3).max(y), size * 0.9, th.dim, &word, TextStyle::Regular);
        }
        let label = if self.picked.is_empty() { "Show (tick a camera)".to_string() } else { format!("Show {} camera{}", self.picked.len(), if self.picked.len() == 1 { "" } else { "s" }) };
        crate::widgets::button(c, th, m, Rect::new(r.x, (r.bottom() - h).max(y), r.w, h), &label, self.base + A_SHOW, !self.picked.is_empty());
    }

    fn draw_consent(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let Some(card) = self.card.clone() else {
            c.text(r.x, r.y, m.size(TypeRole::Body), th.muted, "Waiting for the question to be shown...", TextStyle::Regular);
            return;
        };
        let size = m.size(TypeRole::Label);
        let h = self.button_h(m);
        // the second choice takes one more row of buttons, so the card is that much shorter
        let rows = if card.choices { choice_rows(m, h, r.h) } else { 1 };
        let extra_rows: u8 = if card.choices { rows - 1 } else { u8::from(card.remember) };
        let extra = f32::from(extra_rows) * (h + m.gap(Space::Sm));
        let card_r = Rect::new(r.x, r.y, r.w, (r.h - h - extra - m.gap(Space::Lg)).max(0.0));
        c.rrect(card_r, m.radius(Radius::Md), th.card);
        c.outline(card_r, m.radius(Radius::Md), m.line(Line::Normal) * th.ring, th.border);
        let pad = m.gap(Space::Lg);
        let mut y = card_r.y + pad;
        c.clipped(card_r, &mut |cc| {
            for l in wrap(cc, size, TextStyle::Bold, &card.summary, card_r.w - 2.0 * pad) {
                cc.text(card_r.x + pad, y, size, th.text, &l, TextStyle::Bold);
                y += size * 1.35;
            }
            y += m.gap(Space::Xs);
            for l in wrap(cc, m.size(TypeRole::Small), TextStyle::Regular, &card.detail, card_r.w - 2.0 * pad) {
                cc.text(card_r.x + pad, y, m.size(TypeRole::Small), th.muted, &l, TextStyle::Regular);
                y += m.size(TypeRole::Small) * 1.3;
            }
        });
        let by = (r.bottom() - h).max(card_r.y);
        if card.choices {
            self.draw_choices(c, th, m, (r.x, by, r.w, h), rows);
            return;
        }
        let half = (r.w - m.gap(Space::Md)) / 2.0;
        crate::widgets::button(c, th, m, Rect::new(r.x, by, half, h), "Allow", self.base + A_ALLOW, true);
        crate::widgets::button(c, th, m, Rect::new(r.x + half + m.gap(Space::Md), by, half, h), "Deny", self.base + A_DENY, false);
        if card.remember {
            crate::widgets::button(c, th, m, Rect::new(r.x, by - h - m.gap(Space::Sm), r.w, h), LEGACY_REMEMBER_LABEL, self.base + A_REMEMBER, false);
        }
    }

    /// The yes buttons and Deny, one full-width row each, Deny at the bottom (`at` is x, y of Deny's row, width, button height; D-CAM-CONSENT-CHOICES-1211).
    /// `rows` is how many rows the pane has room for: 5 shows all four yes answers; with 4 the "always" row is left out, with 3 "just once" goes too, with 2 only the default Allow and
    /// Deny remain, and with 1 they sit side by side (the keys r and a still answer, and the next open asks again, which is the safe side).
    fn draw_choices(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32, f32, f32), rows: u8) {
        let (x, by, w, h) = at;
        let step = h + m.gap(Space::Sm);
        if rows <= 1 {
            let half = (w - m.gap(Space::Md)) / 2.0;
            crate::widgets::button(c, th, m, Rect::new(x, by, half, h), "Allow", self.base + A_ALLOW, true);
            crate::widgets::button(c, th, m, Rect::new(x + half + m.gap(Space::Md), by, half, h), "Deny", self.base + A_DENY, false);
            return;
        }
        let mut list: Vec<(&str, u32, bool)> = vec![(ALLOW_OPEN_LABEL, A_ALLOW, true)];
        if rows >= 3 {
            list.push((REMEMBER_LABEL, A_REMEMBER, false));
        }
        if rows >= 4 {
            list.push((ONCE_LABEL, A_ONCE, false));
        }
        if rows >= 5 {
            list.push((ALWAYS_LABEL, A_ALWAYS, false));
        }
        list.push(("Deny", A_DENY, false));
        let n = list.len();
        for (i, (label, a, primary)) in list.into_iter().enumerate() {
            crate::widgets::button(c, th, m, Rect::new(x, by - (n - 1 - i) as f32 * step, w, h), label, self.base + a, primary);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_message(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, title: &str, text: &str, back: bool) {
        let size = m.size(TypeRole::Label);
        c.text(r.x, r.y, size, th.text, title, TextStyle::Bold);
        let mut y = r.y + size * 1.5;
        for l in wrap(c, m.size(TypeRole::Body), TextStyle::Regular, text, r.w) {
            c.text(r.x, y, m.size(TypeRole::Body), th.muted, &l, TextStyle::Regular);
            y += m.size(TypeRole::Body) * 1.35;
        }
        if back {
            crate::widgets::button(c, th, m, Rect::new(r.x, y + m.gap(Space::Sm), r.w.min(m.em(13.3)), self.button_h(m)), "Back to the list", self.base + A_RETRY, true);
        }
    }

    /// Lay the toolbar buttons out in rows of the width `w`; returns `(label index, x, row)` and the number of rows.
    fn flow(c: &mut dyn Canvas, m: &Metrics, w: f32, labels: &[&str]) -> (Vec<(usize, f32, f32, usize)>, usize) {
        let size = m.size(TypeRole::Label);
        let (mut x, mut row) = (0.0f32, 0usize);
        let mut out = Vec::new();
        for (i, l) in labels.iter().enumerate() {
            let bw = (c.measure(size, l, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).max(m.control_h()).min(w);
            if x > 0.0 && x + bw > w {
                x = 0.0;
                row += 1;
            }
            out.push((i, x, bw, row));
            x += bw + m.gap(Space::Sm);
        }
        (out, row + 1)
    }

    fn draw_live(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, full: bool) {
        let h = self.button_h(m);
        let enlarged = self.enlarged().cloned();
        let mut labels: Vec<(&str, u32)> = Vec::new();
        if !full {
            labels.push(("Snapshot", A_SNAP));
            labels.push((if self.enlarged.is_some() { "Full screen" } else { "Enlarge" }, A_FULL));
            if enlarged.as_ref().is_some_and(|e| e.ptz) {
                labels.extend([("Left", A_PTZ), ("Right", A_PTZ + 1), ("Up", A_PTZ + 2), ("Down", A_PTZ + 3), ("Zoom in", A_PTZ + 4), ("Zoom out", A_PTZ + 5), ("Stop", A_PTZ + 6)]);
            }
            labels.push(("Close", A_CLOSE));
        } else {
            labels.push(("Exit full screen", A_FULL));
        }
        let names: Vec<&str> = labels.iter().map(|l| l.0).collect();
        let (placed, rows) = Self::flow(c, m, r.w, &names);
        let bar_h = if full { 0.0 } else { rows as f32 * (h + m.gap(Space::Sm)) };
        let grid = Rect::new(r.x, r.y, r.w, (r.h - bar_h).max(0.0));
        // the pictures first, so the full-screen button lies over them
        let cells = self.cell_rects(grid, m);
        for (i, cell) in cells {
            self.draw_cell(c, th, m, i, cell);
        }
        if let Some(card) = self.card.clone() {
            self.draw_inline_card(c, th, m, grid, &card);
        }
        if full {
            let (_, x, bw, _) = placed[0];
            let _ = x;
            let bw = bw.min((r.w - 2.0 * m.gap(Space::Md)).max(0.0));
            crate::widgets::button(c, th, m, Rect::new((r.right() - bw - m.gap(Space::Md)).max(r.x), r.y + m.gap(Space::Md), bw, h), labels[0].0, self.base + labels[0].1, false);
            return;
        }
        let by = grid.bottom() + m.gap(Space::Sm);
        for (i, x, bw, row) in placed {
            let (label, a) = labels[i];
            crate::widgets::button(c, th, m, Rect::new(r.x + x, by + row as f32 * (h + m.gap(Space::Sm)), bw, h), label, self.base + a, a == A_SNAP);
        }
    }

    fn draw_inline_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, card: &Card) {
        let size = m.size(TypeRole::Body);
        let h = self.button_h(m);
        let lines = wrap(c, size, TextStyle::Bold, &card.summary, (r.w - 2.0 * m.gap(Space::Xl)).max(m.gap(Space::Lg)));
        let rows = if card.choices { choice_rows(m, h, r.h) } else { 1 };
        let extra_rows: u8 = if card.choices { rows - 1 } else { u8::from(card.remember) };
        let extra = f32::from(extra_rows) * (h + m.gap(Space::Sm));
        let ch = (lines.len() as f32 * size * 1.35 + h + extra + 2.0 * m.gap(Space::Xl)).min(r.h);
        let cr = Rect::new(r.x + m.gap(Space::Md), r.bottom() - ch - m.gap(Space::Md), (r.w - 2.0 * m.gap(Space::Md)).max(0.0), ch);
        c.rrect(cr, m.radius(Radius::Md), th.card);
        c.outline(cr, m.radius(Radius::Md), m.line(Line::Thick), th.accent);
        let mut y = cr.y + m.gap(Space::Md);
        for l in lines {
            if y + size > cr.bottom() - h - m.gap(Space::Md) {
                break;
            }
            c.text(cr.x + m.gap(Space::Lg), y, size, th.text, &l, TextStyle::Bold);
            y += size * 1.35;
        }
        if card.choices {
            self.draw_choices(c, th, m, (cr.x + m.gap(Space::Lg), cr.bottom() - h - m.gap(Space::Md), cr.w - 2.0 * m.gap(Space::Lg), h), rows);
            return;
        }
        let half = (cr.w - 2.0 * m.gap(Space::Lg) - m.gap(Space::Md)) / 2.0;
        crate::widgets::button(c, th, m, Rect::new(cr.x + m.gap(Space::Lg), cr.bottom() - h - m.gap(Space::Md), half, h), "Allow", self.base + A_ALLOW, true);
        crate::widgets::button(c, th, m, Rect::new(cr.x + m.gap(Space::Lg) + m.gap(Space::Md) + half, cr.bottom() - h - m.gap(Space::Md), half, h), "Deny", self.base + A_DENY, false);
        if card.remember {
            crate::widgets::button(c, th, m, Rect::new(cr.x + m.gap(Space::Lg), cr.bottom() - 2.0 * h - m.gap(Space::Md) - m.gap(Space::Sm), cr.w - 2.0 * m.gap(Space::Lg), h), LEGACY_REMEMBER_LABEL, self.base + A_REMEMBER, false);
        }
    }

    /// The rectangle of each visible cell: one fills the area; two stack on a compact pane and sit side by side otherwise; three or four are 2 by 2.
    fn cell_rects(&self, r: Rect, m: &Metrics) -> Vec<(usize, Rect)> {
        let gap = m.gap(Space::Sm);
        if let Some(i) = self.enlarged.filter(|i| *i < self.shown.len()) {
            return vec![(i, r)];
        }
        let n = self.shown.len();
        match n {
            0 => vec![],
            1 => vec![(0, r)],
            2 if m.class == SizeClass::Compact => {
                let h = (r.h - gap) / 2.0;
                vec![(0, Rect::new(r.x, r.y, r.w, h)), (1, Rect::new(r.x, r.y + h + gap, r.w, h))]
            }
            2 => {
                let w = (r.w - gap) / 2.0;
                vec![(0, Rect::new(r.x, r.y, w, r.h)), (1, Rect::new(r.x + w + gap, r.y, w, r.h))]
            }
            _ => {
                let (w, h) = ((r.w - gap) / 2.0, (r.h - gap) / 2.0);
                (0..n).map(|i| (i, Rect::new(r.x + (i % 2) as f32 * (w + gap), r.y + (i / 2) as f32 * (h + gap), w, h))).collect()
            }
        }
    }

    fn draw_cell(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, cell: Rect) {
        let Some(cam) = self.shown.get(i).cloned() else { return };
        c.rrect(cell, m.radius(Radius::Sm), th.panel);
        let multi = self.shown.len() > 1;
        let frame = self.frames.get(&cam.id).cloned();
        let overlay = self.overlays.get(&cam.id).cloned();
        let err = self.cell_err.get(&cam.id).cloned();
        let size = m.size(TypeRole::Small);
        let (base, idx) = (self.base, i as u32);
        c.clipped(cell, &mut |cc| {
            if let Some(img) = &frame {
                let pic = contain(cell, img.width, img.height);
                cc.image(pic, img);
                if let Some(o) = &overlay {
                    Self::draw_overlay(cc, th, pic, o);
                }
            } else {
                let sentence = err.clone().unwrap_or_else(|| if cam.detail.is_empty() { cam.status.word().to_string() } else { format!("{}: {}", cam.status.word(), cam.detail) });
                let mut y = cell.y + (cell.h / 2.0 - size * 1.2).max(m.gap(Space::Xs));
                for l in wrap(cc, size, TextStyle::Regular, &sentence, (cell.w - 2.0 * m.gap(Space::Md)).max(m.gap(Space::Lg))).into_iter().take(4) {
                    let w = cc.measure(size, &l, TextStyle::Regular);
                    cc.text(cell.x + ((cell.w - w) / 2.0).max(m.gap(Space::Xs)), y, size, th.muted, &l, TextStyle::Regular);
                    y += size * 1.3;
                }
            }
            // the name strip and the marks
            let strip = Rect::new(cell.x, cell.bottom() - size * 1.8, cell.w, size * 1.8);
            cc.rect(strip, th.panel);
            let mut label = cam.name.clone();
            if cam.motion_watch {
                label.push_str(" (motion watch)");
            }
            let rec_w = if cam.recording { cc.measure(size, "REC", TextStyle::Bold) + m.gap(Space::Lg) } else { 0.0 };
            let t = fit(cc, size, &label, TextStyle::Regular, (strip.w - 2.0 * m.gap(Space::Lg) - rec_w).max(0.0));
            cc.text(strip.x + m.gap(Space::Sm), strip.y + size * 0.25, size, th.text, &t, TextStyle::Regular);
            if cam.recording {
                cc.text(strip.right() - rec_w, strip.y + size * 0.25, size, th.err, "REC", TextStyle::Bold);
            }
            let name = format!("{}, {}{}", cam.name, cam.status.word(), if cam.recording { ", recording" } else { "" });
            if multi {
                cc.hit(cell, Hit { action: base + A_CELL + idx, name: format!("{name}. Enlarge"), role: Role::Button, ..Default::default() });
            } else {
                cc.hit(cell, Hit { action: base + A_CELL + idx, name, role: Role::Image, ..Default::default() });
            }
        });
    }

    fn draw_overlay(c: &mut dyn Canvas, th: &Theme, pic: Rect, o: &Overlay) {
        let at = |p: (f32, f32)| (pic.x + p.0.clamp(0.0, 1.0) * pic.w, pic.y + p.1.clamp(0.0, 1.0) * pic.h);
        for z in &o.zones {
            let col = if z.mask { th.magenta } else if z.include { th.cyan } else { th.amber };
            for (k, p) in z.points.iter().enumerate() {
                let (a, b) = (at(*p), at(z.points[(k + 1) % z.points.len()]));
                c.line(a.0, a.1, b.0, b.1, 1.5, col);
            }
        }
        for mk in &o.marks {
            let (l, t) = at((mk.bbox[0], mk.bbox[1]));
            let (r, b) = at((mk.bbox[2], mk.bbox[3]));
            c.outline(Rect::new(l, t, (r - l).max(1.0), (b - t).max(1.0)), 0.0, if mk.active { 2.0 } else { 1.0 }, th.err);
        }
    }
}

/// A laptop's own camera shows one camera large: the core serves 1280 x 720 pixels as RGBA, 3.6 MB, more than the SDK's image limit of 1 MiB, and the view said "The
/// picture could not be read." (seen on a real Lenovo, 2026-12-03). An RGBA picture over the limit is shrunk here by the smallest whole number that fits (each block of
/// factor x factor pixels becomes their average); the picture is drawn into a rectangle anyway, so nothing a person can see is lost. A JPEG, a picture within the
/// limit and a picture whose bytes do not fit its size are returned as they are (the last one is refused by `check`, in words).
fn fit_to_limit(img: Image) -> Image {
    use crate::canvas::MAX_IMAGE_BYTES;
    let (w, h) = (img.width as usize, img.height as usize);
    if img.format != ImageFormat::Rgba || img.data.len() <= MAX_IMAGE_BYTES || w == 0 || h == 0 || img.data.len() != w * h * 4 {
        return img;
    }
    let mut f = 2usize;
    while (w / f).max(1) * (h / f).max(1) * 4 > MAX_IMAGE_BYTES && f < 64 {
        f += 1;
    }
    let (nw, nh) = ((w / f).max(1), (h / f).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            for dy in 0..f {
                for dx in 0..f {
                    let (sx, sy) = ((x * f + dx).min(w - 1), (y * f + dy).min(h - 1));
                    let i = (sy * w + sx) * 4;
                    for c in 0..4 {
                        sum[c] += img.data[i + c] as u32;
                    }
                }
            }
            let n = (f * f) as u32;
            out.extend(sum.iter().map(|v| (v / n) as u8));
        }
    }
    Image { format: ImageFormat::Rgba, width: nw as u32, height: nh as u32, seq: img.seq, data: std::sync::Arc::new(out) }
}
