//! CHECK-UP as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): a guided hardware self-test. One list, one step open at a
//! time; the person starts a step and it ends as Pass, Fail or Skipped with plain advice and the same fix button DOCTOR would offer. As `UiApp` over a
//! [`CheckupPort`]; it does what the CHECK-UP tile (`iyakki-tile-checkup`) does.
//!
//! * Nothing runs by itself: the camera and the microphone start only on a press of their own button, show the same "Camera on" / "Microphone on" sign
//!   the browser shows (`port.sign`, click it to stop) and keep nothing: the two seconds of sound are measured and dropped, the one camera picture is
//!   shown and dropped when the person moves on.
//! * The result goes to Share diagnostics: the newest report is kept by the port, DOCTOR's bundle holds it as its "Check-up" section, and the Share button
//!   here asks the shell to open DOCTOR's preview (`take_request`): read it, then save it yourself. Nothing is sent anywhere.
//! * The app reads no fact of the machine, plays no sound and opens no device: the verdicts, the tone, the recording and the picture are the port's.
//!
//! The chat tools are in `chat_tools.rs` (F-SDK-982). Keys: Up/Down choose a step, Enter starts it (or does what the open step asks), y / n answer, k skips, f the fix, d opens DOCTOR, r checks everything
//! again, s shares the result, Esc cancels what is running, then leaves. Every colour is the Look's, every size the skin's; the page scrolls by wheel,
//! trackpad, a finger and keys.

use std::sync::Arc;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Image, ImageFormat, Role, TextStyle};
use iyakki_ui_sdk::checkup::{bits, summary, CamHeard, Check, CheckupPort, FixAction, MemCheckup, MicHeard, MicStart, Outcome, Said, StepId, StepResult};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "checkup";

/// The colour of the tile: the Look's "ok" (the older tile's mint green), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.ok
}

pub const HINT: &str = "↑↓ choose · Enter start · k skip · f fix · d DOCTOR · r again · s share · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "CHECK-UP walks through the hardware of this computer one step at a time. Each step ends as Pass, Fail or Skipped, with plain advice.",
    "Up / Down · choose a step      Enter · start it      k · skip it      r · check everything again",
    "Screen, touch, keyboard, mouse, speaker: you look, touch, press or listen and answer y (yes) or n (no).",
    "Microphone and camera start only when you press their button. The sign \"Microphone on\" or \"Camera on\" is lit while they work (click it to stop). The microphone is the one the Voice app uses. The 2 seconds of sound are measured and dropped, the picture is shown once and dropped when you move on: nothing is kept.",
    "Monitor, network, Wi-Fi, Bluetooth, battery, graphics card and USB read the computer and answer by themselves.",
    "f · the fix button of a failed step opens the Settings page, like DOCTOR's. d · open DOCTOR.",
    "s · Share result: opens DOCTOR's preview with this report inside \"Check-up\". You see exactly what would be saved, then save it yourself. Nothing is uploaded.",
];

// ---- action numbers (a hit region's action)
const A_AGAIN: u32 = 1;
const A_SHARE: u32 = 2;
const A_DOCTOR: u32 = 3;
const A_DISMISS: u32 = 4;
const A_RUN: u32 = 10;
const A_YES: u32 = 11;
const A_NO: u32 = 12;
const A_SKIP: u32 = 13;
const A_FIX: u32 = 14;
const A_ROW_DOCTOR: u32 = 15;
const A_STOP: u32 = 16;
const A_TARGET: u32 = 17;
const A_TONE_AGAIN: u32 = 18;
const A_SCROLL: u32 = 20;
/// A step's row is `A_ROW + i`.
const A_ROW: u32 = 100;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The height of the colour bars, the target and the meter panels, in text sizes.
const BARS_EM: f32 = 5.0;
const TARGET_EM: f32 = 7.0;
const METER_EM: f32 = 3.0;
const PREVIEW_EM: f32 = 12.0;
/// The bars of the screen test.
const BAR_COUNT: usize = 4;
/// The keys the keyboard test wants.
const KEYS_WANTED: usize = 3;
/// The inner target is this part of the outer circle.
const TARGET_INNER: f32 = 0.5;
/// A level as a percent.
const PERCENT: f32 = 100.0;
/// The level above which the meter warns (too loud).
const LOUD: f32 = 0.85;

/// What the open step is doing right now.
pub enum Active {
    /// Colour bars on screen; waiting for "did you see them".
    Bars,
    /// A target to touch or click.
    Target,
    /// Listening for keys: the different ones so far.
    Keys(Vec<String>),
    /// The tone was played (or could not be); waiting for "did you hear it".
    Tone { played: Result<(), String> },
    /// The microphone is recording.
    Record { name: String },
    /// The camera is taking a picture.
    Grab,
}

pub struct CheckupApp {
    port: Box<dyn CheckupPort>,
    results: Vec<StepResult>,
    sel: usize,
    active: Option<Active>,
    /// The step `active` belongs to.
    active_step: usize,
    /// The answer to the last action: (text, ok).
    msg: Option<(String, bool)>,
    /// The camera picture, shown until the person moves to another step.
    preview: Option<Image>,
    preview_seq: u64,
    level: f32,
    progress: f32,
    request: Option<(String, String)>,
    scroll: ScrollArea,
    /// Where each row was drawn last frame (top, height) in content coordinates, so a key can keep the chosen one in view.
    tops: Vec<(f32, f32)>,
    touchscreens: usize,
    ticks: u32,
}

impl CheckupApp {
    /// The app over a port; the machine is read once now.
    pub fn new(mut port: Box<dyn CheckupPort>) -> CheckupApp {
        let touchscreens = port.refresh();
        let mut a = CheckupApp {
            port,
            results: StepId::ALL.iter().map(|i| StepResult::pending(*i)).collect(),
            sel: 0,
            active: None,
            active_step: 0,
            msg: None,
            preview: None,
            preview_seq: 0,
            level: 0.0,
            progress: 0.0,
            request: None,
            scroll: ScrollArea::new(A_SCROLL),
            tops: Vec::new(),
            touchscreens,
            ticks: 0,
        };
        a.keep_report();
        a
    }

    /// An app over the in-memory machine: what a host shows before it has the core.
    pub fn empty() -> CheckupApp {
        CheckupApp::new(Box::new(MemCheckup::demo()))
    }

    // ---- what a test reads
    pub fn results(&self) -> &[StepResult] {
        &self.results
    }
    pub fn selected(&self) -> usize {
        self.sel
    }
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }
    pub fn active(&self) -> Option<&Active> {
        self.active.as_ref()
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn has_preview(&self) -> bool {
        self.preview.is_some()
    }
    pub fn touchscreens(&self) -> usize {
        self.touchscreens
    }
    pub fn step(&self, i: usize) -> StepId {
        StepId::ALL[i.min(StepId::ALL.len() - 1)]
    }

    fn keep_report(&mut self) {
        let r = self.results.clone();
        self.port.keep_report(&r);
    }

    fn ok(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), true));
    }

    fn fail(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), false));
    }

    /// The step ended: keep its result, drop what was running, move to the next step that is not done.
    pub fn finish(&mut self, i: usize, r: StepResult) {
        self.end_active();
        self.results[i] = r;
        self.keep_report();
        // the camera step stays open: its picture is shown there until the person moves on
        if self.step(i) != StepId::Camera {
            if let Some(n) = (i + 1..self.results.len()).find(|n| self.results[*n].outcome == Outcome::Pending) {
                self.select(n);
            }
        }
    }

    /// Stop whatever runs: the tone goes quiet, the recording and the picture are dropped unread, the sign goes out.
    pub fn end_active(&mut self) {
        match self.active.take() {
            Some(Active::Tone { .. }) => self.port.tone_stop(),
            Some(Active::Record { .. }) => {
                self.port.mic_stop();
                self.port.sign(0);
            }
            Some(Active::Grab) => {
                self.port.camera_stop();
                self.port.sign(0);
            }
            _ => {}
        }
        self.level = 0.0;
        self.progress = 0.0;
    }

    pub fn select(&mut self, i: usize) {
        let i = i.min(self.results.len() - 1);
        if i != self.sel {
            if self.active.is_some() && self.active_step != i {
                self.end_active();
            }
            if self.step(i) != StepId::Camera {
                self.preview = None;
            }
            self.sel = i;
        }
        if let Some(&(top, h)) = self.tops.get(self.sel) {
            self.scroll.ensure_visible(top, h);
        }
    }

    /// Check everything again from the start (the machine is read again; pictures and recordings are already gone).
    pub fn again(&mut self) {
        self.end_active();
        self.preview = None;
        self.touchscreens = self.port.refresh();
        self.results = StepId::ALL.iter().map(|i| StepResult::pending(*i)).collect();
        self.sel = 0;
        self.msg = None;
        self.scroll.to_top();
        self.keep_report();
    }

    // ---- starting a step

    /// The person started step `i` (a press on its button or Enter).
    pub fn begin(&mut self, i: usize) {
        self.select(i);
        self.end_active();
        self.msg = None;
        self.active_step = i;
        let id = self.step(i);
        // the machine is read again, so a plugged-in microphone or a joined network counts
        if !id.asks_the_person() || id == StepId::Touch {
            self.touchscreens = self.port.refresh();
        }
        match id {
            StepId::Display => self.active = Some(Active::Bars),
            StepId::Touch => {
                if self.touchscreens == 0 {
                    let r = self.port.verdict(&Check::Touch(Said::No));
                    self.finish(i, r);
                } else {
                    self.active = Some(Active::Target);
                }
            }
            StepId::Pointer => self.active = Some(Active::Target),
            StepId::Keyboard => self.active = Some(Active::Keys(Vec::new())),
            StepId::Speaker => {
                let played = self.port.tone_start();
                self.active = Some(Active::Tone { played });
            }
            StepId::Microphone => self.start_microphone(),
            StepId::Camera => self.start_camera(),
            StepId::Monitor | StepId::Network | StepId::Wifi | StepId::Bluetooth | StepId::Power | StepId::Gpu | StepId::Usb => {
                let r = self.port.verdict(&Check::Machine(id));
                self.finish(i, r);
            }
        }
    }

    fn start_microphone(&mut self) {
        let i = self.active_step;
        match self.port.mic_start() {
            Ok(name) => {
                self.port.audit("checkup.microphone", "");
                self.port.sign(bits::MICROPHONE);
                self.level = 0.0;
                self.progress = 0.0;
                self.active = Some(Active::Record { name });
            }
            Err(MicStart::NoMic(why)) => {
                let r = self.port.verdict(&Check::Microphone { heard: MicHeard::NoMic(why), name: String::new() });
                self.finish(i, r);
            }
            Err(MicStart::Failed(e)) => {
                let r = self.port.verdict(&Check::Microphone { heard: MicHeard::Failed(e), name: String::new() });
                self.finish(i, r);
            }
        }
    }

    fn start_camera(&mut self) {
        let i = self.active_step;
        match self.port.camera_start() {
            Ok(()) => {
                self.port.audit("checkup.camera", "");
                self.port.sign(bits::CAMERA);
                self.active = Some(Active::Grab);
            }
            Err(why) => {
                let r = self.port.verdict(&Check::Camera(CamHeard::Failed { name: "the camera".into(), why }));
                self.finish(i, r);
            }
        }
    }

    // ---- live work

    /// Move the running step along: the recording's level and end, the camera's picture, the sign's stop click.
    pub fn poll(&mut self) {
        let i = self.active_step;
        if matches!(self.active, Some(Active::Record { .. } | Active::Grab)) && self.port.stop_asked() {
            self.end_active();
            self.ok("Stopped. Nothing was kept.");
            return;
        }
        if let Some(Active::Record { name }) = &self.active {
            let name = name.clone();
            // keep the sign lit while recording (it holds two seconds after the last beat)
            self.port.sign(bits::MICROPHONE);
            match self.port.mic_poll() {
                Some(p) => {
                    self.level = p.level;
                    self.progress = p.progress.clamp(0.0, 1.0);
                    if let Some(heard) = p.finished {
                        self.active = None;
                        self.port.sign(0);
                        let r = self.port.verdict(&Check::Microphone { heard, name });
                        self.finish(i, r);
                    }
                }
                None => {
                    self.active = None;
                    self.port.sign(0);
                    let r = self.port.verdict(&Check::Microphone { heard: MicHeard::Failed("The recording stopped.".into()), name });
                    self.finish(i, r);
                }
            }
            return;
        }
        if matches!(self.active, Some(Active::Grab)) {
            self.port.sign(bits::CAMERA);
            if let Some(shot) = self.port.camera_poll() {
                self.active = None;
                self.port.sign(0);
                self.preview_seq += 1;
                self.preview = shot.picture.and_then(|(w, h, rgba)| picture(w, h, rgba, self.preview_seq));
                let r = self.port.verdict(&Check::Camera(shot.heard));
                self.finish(i, r);
            }
        }
    }

    // ---- answers

    pub fn answer(&mut self, said: Said) {
        let i = self.active_step;
        let check = match (&self.active, self.step(i)) {
            (Some(Active::Bars), _) => Check::Display(said),
            (Some(Active::Tone { played }), _) => Check::Speaker { played: played.clone(), said },
            (Some(Active::Target), StepId::Touch) => Check::Touch(said),
            (Some(Active::Target), _) => Check::Pointer { clicked: said == Said::Yes, said },
            (Some(Active::Keys(keys)), _) => Check::Keyboard { keys: keys.len(), said: if said == Said::Skip { Said::Skip } else { Said::Yes } },
            _ => return,
        };
        let r = self.port.verdict(&check);
        self.finish(i, r);
    }

    fn skip(&mut self) {
        let i = self.sel;
        self.end_active();
        let r = self.port.verdict(&Check::Skipped(self.step(i)));
        self.finish(i, r);
    }

    pub fn do_fix(&mut self) {
        let Some(fix) = self.results.get(self.sel).and_then(|r| r.fix.clone()) else { return };
        let id = self.step(self.sel).id();
        self.port.audit("checkup.fix", id);
        match fix.action {
            FixAction::Settings(item) => self.request = Some(("settings".into(), item.into())),
            FixAction::ExtendDeveloperMode => self.request = Some(("settings".into(), "tab:developer".into())),
            FixAction::Store(item) => self.request = Some(("store".into(), item.into())),
        }
    }

    pub fn open_doctor(&mut self) {
        self.request = Some(("doctor".into(), String::new()));
    }

    /// Hand the report to DOCTOR's share preview. Nothing is sent anywhere; the person saves the file.
    pub fn share(&mut self) {
        if self.results.iter().all(|r| r.outcome == Outcome::Pending) {
            self.fail("Nothing has been checked yet. Start a step first.");
            return;
        }
        self.keep_report();
        self.request = Some(("doctor".into(), "share".into()));
    }

    /// The step's main action: start it, or what the open panel asks.
    fn primary(&mut self) {
        // 0: nothing runs, 1: the open step waits for a yes, 2: something else runs (a recording, a target)
        let state = match &self.active {
            Some(Active::Bars | Active::Tone { .. } | Active::Keys(_)) if self.active_step == self.sel => 1,
            Some(_) if self.active_step == self.sel => 2,
            _ => 0,
        };
        match state {
            1 => self.answer(Said::Yes),
            0 => self.begin(self.sel),
            _ => {}
        }
    }

    /// Keys while the keyboard test listens: every key counts once; three different ones end it.
    fn keys_event(&mut self, ev: &UiEvent) -> bool {
        let Some(Active::Keys(keys)) = &mut self.active else { return false };
        match ev {
            UiEvent::Key(UiKey::Esc) => self.end_active(),
            UiEvent::Key(UiKey::Enter) | UiEvent::Action(A_YES | A_RUN) => self.answer(Said::Yes),
            UiEvent::Key(_) | UiEvent::KeyMod(..) => {
                let name = match ev {
                    UiEvent::Key(k) => format!("{k:?}"),
                    UiEvent::KeyMod(k, m) => format!("{k:?}{}{}{}", if m.ctrl { "+ctrl" } else { "" }, if m.shift { "+shift" } else { "" }, if m.alt { "+alt" } else { "" }),
                    _ => String::new(),
                };
                if !keys.contains(&name) {
                    keys.push(name);
                }
                if keys.len() >= KEYS_WANTED {
                    self.answer(Said::Yes);
                }
            }
            UiEvent::Action(A_NO) => self.answer(Said::No),
            UiEvent::Action(A_SKIP) => self.skip(),
            _ => return false,
        }
        true
    }

    fn event_inner(&mut self, ev: &UiEvent) -> Flow {
        if self.keys_event(ev) {
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.active.is_some() {
                    self.end_active();
                } else {
                    return Flow::Back;
                }
            }
            UiEvent::Action(A_DISMISS) => self.msg = None,
            UiEvent::Action(A_AGAIN) | UiEvent::Key(UiKey::Char('r')) => self.again(),
            UiEvent::Action(A_SHARE) | UiEvent::Key(UiKey::Char('s')) => self.share(),
            UiEvent::Action(A_DOCTOR | A_ROW_DOCTOR) | UiEvent::Key(UiKey::Char('d')) => self.open_doctor(),
            UiEvent::Action(A_RUN) | UiEvent::Key(UiKey::Enter) => self.primary(),
            UiEvent::Action(A_TONE_AGAIN) => self.begin(self.sel),
            UiEvent::Action(A_YES) | UiEvent::Key(UiKey::Char('y')) => self.answer(Said::Yes),
            UiEvent::Action(A_NO) | UiEvent::Key(UiKey::Char('n')) => self.answer(Said::No),
            UiEvent::Action(A_TARGET) => self.answer(Said::Yes),
            UiEvent::Action(A_SKIP) | UiEvent::Key(UiKey::Char('k')) => self.skip(),
            UiEvent::Action(A_STOP) => {
                self.end_active();
                self.ok("Stopped. Nothing was kept.");
            }
            UiEvent::Action(A_FIX) | UiEvent::Key(UiKey::Char('f')) => self.do_fix(),
            UiEvent::Action(a) if (A_ROW..A_ROW + StepId::ALL.len() as u32).contains(a) => self.select((*a - A_ROW) as usize),
            UiEvent::Key(UiKey::Up) => self.select(self.sel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.select(self.sel + 1),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }
}

/// The words of a step before it is started.
fn blurb(id: StepId) -> &'static str {
    match id {
        StepId::Display => "Shows four colour bars and a frame. You say whether you can see them all.",
        StepId::Touch => "Asks you to touch a circle. Skipped when the computer lists no touch screen.",
        StepId::Keyboard => "Asks you to press three different keys.",
        StepId::Pointer => "Asks you to move the pointer onto a circle and click it.",
        StepId::Speaker => "Plays a short tone through the IYAKKI mixer and asks whether you heard it.",
        StepId::Microphone => "Starts only when you press the button: records 2 seconds from the microphone the Voice app uses and shows its level. The sound is dropped, nothing is kept.",
        StepId::Camera => "Starts only when you press the button: shows one picture from the camera and drops it when you move on.",
        StepId::Monitor => "Lists the screens that are connected, the built-in one and any external monitor.",
        StepId::Network => "Looks for a network adapter, a link and a way out to other networks.",
        StepId::Wifi => "Looks for the Wi-Fi adapter and whether it is switched on.",
        StepId::Bluetooth => "Looks for the Bluetooth adapter and whether it is switched on.",
        StepId::Power => "Reads the battery (charge, charger, how worn it is) or says there is none.",
        StepId::Gpu => "Looks for a graphics card a local model could use and, when the dev cluster runs, asks it whether it sees the card.",
        StepId::Usb => "Lists the USB devices that are plugged in and whether the system has a driver for each.",
    }
}

fn start_label(id: StepId, done: bool) -> &'static str {
    if done {
        return "Run again";
    }
    match id {
        StepId::Display => "Show the test picture",
        StepId::Touch => "Start the touch test",
        StepId::Keyboard => "Start the keyboard test",
        StepId::Pointer => "Start the pointer test",
        StepId::Speaker => "Play the tone",
        StepId::Microphone => "Record 2 seconds",
        StepId::Camera => "Take a picture",
        _ => "Check now",
    }
}

/// A camera picture as an SDK image: opaque, and cut down by whole steps until it is within what a display list carries.
fn picture(w: u32, h: u32, mut rgba: Vec<u8>, seq: u64) -> Option<Image> {
    if w == 0 || h == 0 {
        return None;
    }
    rgba.resize(w as usize * h as usize * 4, u8::MAX);
    for p in rgba.chunks_exact_mut(4) {
        p[3] = u8::MAX;
    }
    let mut k = 1usize;
    while (w as usize / k) * (h as usize / k) * 4 > iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES || w as usize / k > iyakki_ui_sdk::canvas::MAX_IMAGE_SIDE as usize || h as usize / k > iyakki_ui_sdk::canvas::MAX_IMAGE_SIDE as usize {
        k += 1;
    }
    let (nw, nh) = ((w as usize / k).max(1), (h as usize / k).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let at = ((y * k) * w as usize + x * k) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    Some(Image { format: ImageFormat::Rgba, width: nw as u32, height: nh as u32, seq, data: Arc::new(out) })
}

fn outcome_color(th: &Theme, o: Outcome) -> [u8; 4] {
    match o {
        Outcome::Pass => th.ok,
        Outcome::Fail => th.err,
        Outcome::Skipped => th.amber,
        Outcome::Pending => th.dim,
    }
}

/// What a row of the list is made of at a width.
struct RowPlan {
    h: f32,
    lines: Vec<(String, u8)>,
    panel: f32,
    btns: Vec<(String, u32, Kind)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Plain,
    Danger,
}

const TEXT_MAIN: u8 = 0;
const TEXT_MUTED: u8 = 1;

impl CheckupApp {
    /// The words of the running step.
    fn prompt(&self, i: usize) -> Option<String> {
        if self.active_step != i {
            return None;
        }
        Some(match self.active.as_ref()? {
            Active::Bars => "Do you see four colour bars inside a frame?".to_string(),
            Active::Target => if self.step(i) == StepId::Touch { "Touch the circle with your finger." } else { "Move the pointer onto the circle and click it." }.to_string(),
            Active::Keys(k) => format!("Press three different keys. {} so far.", k.len()),
            Active::Tone { played: Ok(()) } => "A short two-note tone was played through the speaker. Did you hear it?".to_string(),
            Active::Tone { played: Err(e) } => format!("The tone could not be played: {e}"),
            Active::Record { name } => {
                if name.is_empty() {
                    "Recording 2 seconds. Speak now.".to_string()
                } else {
                    format!("Recording 2 seconds from {name}. Speak now.")
                }
            }
            Active::Grab => "Taking one picture...".to_string(),
        })
    }

    fn buttons(&self, i: usize) -> Vec<(String, u32, Kind)> {
        let id = self.step(i);
        let r = &self.results[i];
        let b = |l: &str, a: u32, k: Kind| (l.to_string(), a, k);
        if self.active.is_some() && self.active_step == i {
            return match &self.active {
                Some(Active::Bars) => vec![b("Yes, I see them", A_YES, Kind::Primary), b("No", A_NO, Kind::Danger), b("Skip", A_SKIP, Kind::Plain)],
                Some(Active::Tone { .. }) => vec![b("Yes, I heard it", A_YES, Kind::Primary), b("No", A_NO, Kind::Danger), b("Play again", A_TONE_AGAIN, Kind::Plain), b("Skip", A_SKIP, Kind::Plain)],
                Some(Active::Target) => vec![b("It did not work", A_NO, Kind::Danger), b("Skip", A_SKIP, Kind::Plain)],
                Some(Active::Keys(_)) => vec![b("Done", A_RUN, Kind::Primary), b("Skip", A_SKIP, Kind::Plain)],
                Some(Active::Record { .. }) | Some(Active::Grab) => vec![b("Stop", A_STOP, Kind::Danger)],
                None => vec![],
            };
        }
        let mut v = vec![b(start_label(id, r.outcome != Outcome::Pending), A_RUN, Kind::Primary)];
        if r.outcome == Outcome::Pending && (id.asks_the_person() || id.is_capture()) {
            v.push(b("Skip", A_SKIP, Kind::Plain));
        }
        if r.outcome == Outcome::Fail {
            if let Some(f) = &r.fix {
                v.push(b(f.label, A_FIX, Kind::Plain));
            }
            v.push(b("Open DOCTOR", A_ROW_DOCTOR, Kind::Plain));
        }
        v
    }

    fn panel_height(&self, m: &Metrics, i: usize) -> f32 {
        match &self.active {
            Some(Active::Bars) if self.active_step == i => m.em(BARS_EM),
            Some(Active::Target) if self.active_step == i => m.em(TARGET_EM),
            Some(Active::Record { .. }) if self.active_step == i => m.em(METER_EM),
            Some(Active::Grab) if self.active_step == i => m.control_h(),
            _ if self.step(i) == StepId::Camera && self.preview.is_some() => m.em(PREVIEW_EM),
            _ => 0.0,
        }
    }

    /// The height of a button flow in rows at a width (same rule as `button_flow`).
    fn flow_height(c: &mut dyn Canvas, m: &Metrics, btns: &[(String, u32, Kind)], w: f32) -> f32 {
        if btns.is_empty() {
            return 0.0;
        }
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut rows) = (0.0f32, 1usize);
        for (l, _, _) in btns {
            let bw = widgets::button_width(c, m, l).min(w);
            if x > 0.0 && x + bw > w + 0.5 {
                x = 0.0;
                rows += 1;
            }
            x += bw + gap;
        }
        rows as f32 * h + (rows - 1) as f32 * gap
    }

    fn plan(&self, c: &mut dyn Canvas, m: &Metrics, i: usize, w: f32) -> RowPlan {
        if i != self.sel {
            return RowPlan { h: m.min_target(), lines: vec![], panel: 0.0, btns: vec![] };
        }
        let body = m.size(TypeRole::Body);
        let r = &self.results[i];
        let pad = m.gap(Space::Md);
        let inner = (w - BOTH_SIDES * pad - m.gap(Space::Xl)).max(m.em(1.0));
        let mut text: Vec<(String, u8)> = Vec::new();
        if let Some(p) = self.prompt(i) {
            text.push((p, TEXT_MAIN));
        } else if r.outcome == Outcome::Pending {
            text.push((blurb(self.step(i)).to_string(), TEXT_MUTED));
        }
        if self.active.is_none() || self.active_step != i {
            if !r.note.is_empty() {
                text.push((r.note.clone(), TEXT_MAIN));
            }
            if !r.advice.is_empty() && r.outcome != Outcome::Pass {
                text.push((r.advice.clone(), TEXT_MUTED));
            }
        }
        let mut lines = Vec::new();
        for (t, k) in text {
            for l in wrap(c, body, TextStyle::Regular, &t, inner) {
                lines.push((l, k));
            }
        }
        let panel = self.panel_height(m, i);
        let btns = self.buttons(i);
        let flow = Self::flow_height(c, m, &btns, inner);
        let h = m.min_target() + lines.len() as f32 * m.leading(body) + if panel > 0.0 { panel + m.gap(Space::Sm) } else { 0.0 } + if flow > 0.0 { flow + m.gap(Space::Sm) } else { 0.0 } + pad;
        RowPlan { h, lines, panel, btns }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, p: &RowPlan, at: (f32, f32), w: f32) {
        let (body, label) = (m.size(TypeRole::Body), m.size(TypeRole::Label));
        let pad = m.gap(Space::Md);
        let res = &self.results[i];
        let on = i == self.sel;
        let r = Rect::new(at.0, at.1, w, p.h);
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Md, false);
        if on {
            c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
        }
        let col = outcome_color(th, res.outcome);
        let head = Rect::new(r.x, r.y, r.w, m.min_target());
        c.hit(head, Hit::new(A_ROW + i as u32, res_title(i), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(res.outcome.word()));
        let dot = m.gap(Space::Md);
        c.rrect(Rect::new(r.x + pad, head.y + (head.h - dot) / 2.0, dot, dot), dot / 2.0, col);
        let tx = r.x + pad + dot + m.gap(Space::Md);
        let word = res.outcome.word();
        let ww = c.measure(label, word, TextStyle::Bold);
        c.text(r.right() - pad - ww, head.y + (head.h - label) / 2.0, label, col, word, TextStyle::Bold);
        let title = fit(c, body, res_title(i), TextStyle::Bold, (r.right() - pad - ww - pad - tx).max(0.0));
        c.text(tx, head.y + (head.h - body) / 2.0, body, th.text, &title, TextStyle::Bold);
        if !on {
            return;
        }
        let mut y = head.bottom();
        for (l, k) in &p.lines {
            c.text(tx, y, body, if *k == TEXT_MUTED { th.muted } else { th.text }, l, TextStyle::Regular);
            y += m.leading(body);
        }
        let inner = (r.right() - pad - tx).max(0.0);
        if p.panel > 0.0 {
            self.draw_panel(c, th, m, Rect::new(tx, y + m.gap(Space::Xxs), inner, p.panel), i);
            y += p.panel + m.gap(Space::Sm);
        }
        let (bh, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut by) = (tx, y);
        for (k, (l, a, kind)) in p.btns.iter().enumerate() {
            let bw = widgets::button_width(c, m, l).min(inner);
            if x > tx && x + bw > tx + inner + 0.5 {
                x = tx;
                by += bh + gap;
            }
            let spec = ButtonSpec { danger: *kind == Kind::Danger, ..ButtonSpec::new(l, *a, *kind == Kind::Primary && k == 0) };
            widgets::button_with(c, th, m, Rect::new(x, by, bw, bh), &spec);
            x += bw + gap;
        }
    }

    /// The sign: the words of the browser's sign ("Camera on") with a blinking dot, as wide as it needs.
    fn sign(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32), bits: u8) -> f32 {
        let (small, dot) = (m.size(TypeRole::Small), m.gap(Space::Md));
        let text = self.sign_words(bits);
        let blink = (self.ticks / 15) % 2 == 0;
        c.rrect(Rect::new(at.0, at.1 + (m.leading(small) - dot) / 2.0, dot, dot), dot / 2.0, if blink { th.err } else { th.dim });
        let w = c.text(at.0 + dot + m.gap(Space::Sm), at.1, small, th.err, &text, TextStyle::Bold);
        dot + m.gap(Space::Sm) + w
    }

    fn sign_words(&self, bits: u8) -> String {
        match bits {
            b if b == self::bits::MICROPHONE => "Microphone on".into(),
            b if b == self::bits::CAMERA => "Camera on".into(),
            _ => "Capturing".into(),
        }
    }

    fn draw_panel(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, i: usize) {
        match &self.active {
            Some(Active::Bars) if self.active_step == i => {
                let colours = [iyakki_ui_sdk::theme::LIGHT.card, th.err, th.ok, th.accent];
                let bw = r.w / BAR_COUNT as f32;
                for (k, col) in colours.iter().enumerate() {
                    c.rect(Rect::new(r.x + bw * k as f32, r.y, bw.ceil(), r.h), *col);
                }
                c.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), iyakki_ui_sdk::theme::LIGHT.card);
            }
            Some(Active::Target) if self.active_step == i => {
                let d = r.h.min(r.w).max(m.min_target());
                let t = Rect::new(r.x + (r.w - d) / 2.0, r.y + (r.h - d) / 2.0, d, d);
                c.rrect(t, d / 2.0, th.accent);
                let inner = d * TARGET_INNER;
                c.rrect(Rect::new(t.x + (d - inner) / 2.0, t.y + (d - inner) / 2.0, inner, inner), inner / 2.0, th.bg_bottom);
                c.hit(t, Hit::new(A_TARGET, "Target", Role::Button));
            }
            Some(Active::Record { .. }) if self.active_step == i => {
                let sw = self.sign(c, th, m, (r.x, r.y), bits::MICROPHONE);
                let small = m.size(TypeRole::Small);
                c.text(r.x + sw + m.gap(Space::Md), r.y, small, th.muted, "press Stop to end it", TextStyle::Regular);
                // the level meter and how far the 2 seconds are
                let bar = m.gap(Space::Md);
                let meter = Rect::new(r.x, r.y + m.leading(small) + m.gap(Space::Xs), r.w, bar);
                c.rrect(meter, bar / 2.0, th.well);
                let lw = (meter.w * self.level.clamp(0.0, 1.0)).max(if self.level > 0.0 { bar } else { 0.0 });
                if lw > 0.0 {
                    c.rrect(Rect::new(meter.x, meter.y, lw.min(meter.w), bar), bar / 2.0, if self.level > LOUD { th.amber } else { th.ok });
                }
                let thin = m.gap(Space::Xs);
                c.rect(Rect::new(meter.x, meter.bottom() + m.gap(Space::Xs), meter.w * self.progress.clamp(0.0, 1.0), thin), th.accent);
                c.hit(Rect::new(r.x, meter.y, r.w, meter.h), Hit::new(0, "Microphone level", Role::Text).with_value(format!("{} percent", (self.level.clamp(0.0, 1.0) * PERCENT).round())));
            }
            Some(Active::Grab) if self.active_step == i => {
                self.sign(c, th, m, (r.x, r.y), bits::CAMERA);
            }
            _ => {
                if let Some(img) = &self.preview {
                    let fit_r = iyakki_ui_sdk::canvas::contain(r, img.width, img.height);
                    c.rrect(Rect::new(fit_r.x - m.gap(Space::Xxs), fit_r.y - m.gap(Space::Xxs), fit_r.w + BOTH_SIDES * m.gap(Space::Xxs), fit_r.h + BOTH_SIDES * m.gap(Space::Xxs)), m.radius(Radius::Sm), th.well);
                    c.image(fit_r, img);
                    c.hit(fit_r, Hit::new(0, "Camera picture", Role::Image));
                }
            }
        }
    }
}

fn res_title(i: usize) -> &'static str {
    StepId::ALL[i].title()
}

impl UiApp for CheckupApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        CheckupApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Check-up".into()
    }

    fn hint(&self) -> String {
        match &self.active {
            Some(Active::Keys(_)) => "press keys · Enter done · Esc stop".into(),
            Some(Active::Bars) | Some(Active::Tone { .. }) => "y yes · n no · Esc stop".into(),
            Some(Active::Record { .. }) | Some(Active::Grab) => "Esc stop · nothing is kept".into(),
            Some(Active::Target) => "click the circle · n it did not work · Esc stop".into(),
            None => HINT.into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn wants_all_keys(&self) -> bool {
        // the keyboard test counts every key, Home and the function keys too
        matches!(self.active, Some(Active::Keys(_)))
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7487): Tab and Shift+Tab move a focus ring over the buttons of CHECK-UP, Enter or Space press the focused one.
    /// The screen uses no Tab; its own Enter and Space keys still reach it while no control is focused (the walk takes them only after Tab). Remove this
    /// method (and the test `the_keyboard_walk_reaches_every_button*`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            self.ticks = self.ticks.wrapping_add(1);
            self.poll();
            return Flow::Stay;
        }
        self.event_inner(ev)
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.poll();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        // the summary
        let big = m.size(TypeRole::Large);
        let failed = self.results.iter().any(|r| r.outcome == Outcome::Fail);
        let done = self.results.iter().all(|r| r.outcome != Outcome::Pending);
        let col = if failed {
            th.err
        } else if done {
            th.ok
        } else {
            th.text
        };
        let head = fit(c, big, &summary(&self.results), TextStyle::Bold, width);
        c.text(x, y, big, col, &head, TextStyle::Bold);
        c.hit(Rect::new(x, y, width, m.leading(big)), Hit::new(0, head.clone(), Role::Text));
        y += m.leading(big) + gap;

        // the buttons: Check again, Share result, Open DOCTOR
        let specs = [
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Check again", A_AGAIN, false) },
            ButtonSpec { key_hint: Some("s"), ..ButtonSpec::new("Share result", A_SHARE, true) },
            ButtonSpec { key_hint: Some("d"), ..ButtonSpec::new("Open DOCTOR", A_DOCTOR, false) },
        ];
        let end = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + gap;

        // the answer to the last action
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let rows = wrap(c, cap, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(3) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        // the steps
        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut tops = Vec::new();
        scroll.draw(c, &th, &m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut yy = 0.0;
            for i in 0..self.results.len() {
                let plan = self.plan(&mut cc, &m, i, view.w);
                tops.push((yy, plan.h));
                if yy + plan.h >= view.top && yy <= view.top + view.h {
                    self.draw_row(&mut cc, &th, &m, i, &plan, (0.0, yy), view.w);
                }
                yy += plan.h + m.gap(Space::Sm);
            }
            yy
        });
        self.scroll = scroll;
        self.tops = tops;
    }
}

#[cfg(test)]
mod tests;
