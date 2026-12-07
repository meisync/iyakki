//! Which display a touch screen belongs to, and where on that display a finger lands.
//!
//! A touch screen or digitizer reports raw positions over its own range (0..4095, say). The shell shows several displays as one
//! extended desktop, so the raw range must be mapped onto the rectangle of the display the panel belongs to, not onto the whole
//! desktop (that sent a tap on a second monitor to the built-in screen) and not onto the primary.
//!
//! The owner display of a device is decided in this order:
//! 1. an explicit choice kept per device (Settings -> Displays: "Touch screen: <device> -> <display>"), found by the key
//!    `vendor:product@port path`;
//! 2. a built-in (not USB) panel belongs to the built-in (eDP, LVDS, DSI) display;
//! 3. with one display, that display;
//! 4. an external USB digitizer belongs to the one external display when exactly one is connected (which USB hub shares a cable
//!    with which monitor is not knowable from the kernel, so this is a rule, said so in the log: "auto: only external display");
//! 5. otherwise the first external display is used for now and the log says "calibrate": the one-time "Touch the highlighted
//!    screen" step (Settings -> Displays) shows a prompt on one display at a time and learns which display the next tap belongs
//!    to, like Windows' tablet identification. The answer is kept by device key.
//!
//! Pure logic lives in [`TouchMap`]; [`shared`] is the one instance the input thread and the Settings page meet at.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// How a display is turned. The sizes of an [`OutRect`] are as seen (after the turn); the device's raw range is of the panel's
/// own orientation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rot {
    #[default]
    R0,
    /// Turned 90 degrees clockwise.
    R90,
    R180,
    /// Turned 90 degrees counter-clockwise.
    R270,
}

/// A display in the extended desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutRect {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub internal: bool,
    pub rot: Rot,
}

/// An absolute input device that is a touch screen or digitizer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TouchDev {
    /// `vendor:product@port path`, what a saved choice is kept under.
    pub key: String,
    /// `27c0:0859`.
    pub id: String,
    pub name: String,
    /// On the USB bus (an external monitor's digitizer), else built in.
    pub usb: bool,
    /// Speaks the multi-touch protocol (slots); else ABS_X/ABS_Y with BTN_TOUCH.
    pub mt: bool,
    /// Raw (min, max) of the horizontal and vertical position axes.
    pub x: (i32, i32),
    pub y: (i32, i32),
}

/// The answer of [`resolve`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    /// Index into the displays that were given.
    pub display: Option<usize>,
    /// Why: "saved choice", "auto: only external display", ...
    pub how: String,
}

pub fn resolve(dev: &TouchDev, outs: &[OutRect], saved: &[(String, String)]) -> Mapping {
    let pick = |i: usize, how: &str| Mapping { display: Some(i), how: how.to_string() };
    if outs.is_empty() {
        return Mapping { display: None, how: "no display".into() };
    }
    let mut stale = String::new();
    if let Some((_, want)) = saved.iter().find(|s| s.0 == dev.key) {
        match outs.iter().position(|o| &o.name == want) {
            Some(i) => return pick(i, "saved choice"),
            None => stale = format!("; saved display {want} is not connected"),
        }
    }
    let mut m = auto(dev, outs);
    m.how.push_str(&stale);
    m
}

fn auto(dev: &TouchDev, outs: &[OutRect]) -> Mapping {
    let pick = |i: usize, how: &str| Mapping { display: Some(i), how: how.to_string() };
    if outs.len() == 1 {
        return pick(0, "auto: only display");
    }
    if !dev.usb {
        if let Some(i) = outs.iter().position(|o| o.internal) {
            return pick(i, "auto: built-in panel");
        }
    }
    let ext: Vec<usize> = (0..outs.len()).filter(|i| !outs[*i].internal).collect();
    match ext.len() {
        1 => pick(ext[0], "auto: only external display"),
        0 => pick(0, "auto: first display"),
        _ => pick(ext[0], "auto: several external displays, first one used; run the touch calibration"),
    }
}

/// The pixel of the desktop for a raw position of `dev` on the display `o`.
pub fn map_point(dev: &TouchDev, o: &OutRect, rx: i32, ry: i32) -> (i32, i32) {
    let norm = |v: i32, r: (i32, i32)| -> f64 {
        let span = (r.1 - r.0).max(1) as f64;
        ((v - r.0) as f64 / span).clamp(0.0, 1.0)
    };
    let (fx, fy) = (norm(rx, dev.x), norm(ry, dev.y));
    let (sx, sy) = match o.rot {
        Rot::R0 => (fx, fy),
        Rot::R90 => (1.0 - fy, fx),
        Rot::R180 => (1.0 - fx, 1.0 - fy),
        Rot::R270 => (fy, 1.0 - fx),
    };
    (o.x + (sx * (o.w - 1).max(0) as f64).round() as i32, o.y + (sy * (o.h - 1).max(0) as f64).round() as i32)
}

// ------------------------------------------------------------------------------------------------ calibration

/// Seconds a display waits for its tap before the step goes on to the next display.
pub const STEP_MS: u64 = 12_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Calib {
    names: Vec<String>,
    step: usize,
    deadline: u64,
    /// Devices already placed in this run (a device gets one display).
    placed: Vec<String>,
}

/// One touch device as the Settings page and the log show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevLine {
    pub key: String,
    pub id: String,
    pub name: String,
    pub display: Option<String>,
    pub how: String,
    /// The choice kept for it, if any.
    pub saved: Option<String>,
}

impl DevLine {
    /// The developer-mode log line: `touch: 27c0:0859 TouchScreen -> DP-4 (auto: only external display)`.
    pub fn log_line(&self) -> String {
        format!("touch: {} {} -> {} ({})", self.id, self.name, self.display.as_deref().unwrap_or("no display"), self.how)
    }
}

#[derive(Default)]
pub struct TouchMap {
    saved: Vec<(String, String)>,
    calib: Option<Calib>,
    lines: Vec<DevLine>,
    dir: Option<PathBuf>,
    gen: u64,
    /// What the shell counted per device (events, when opened), for the touch report (KI-4045).
    stats: Vec<Stat>,
    /// [`refresh`] has run: the shell's input thread is there, so an empty report means "found none", not "nobody looked".
    looked: bool,
    /// Where the report goes: set by [`init`] (the real shell), unset in tests and in a program that is not the shell.
    publish_file: Option<PathBuf>,
    published: Option<Published>,
    /// Input nodes that failed to open: (path, error).
    problems: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct Stat {
    key: String,
    bus: &'static str,
    events: u64,
    opened_unix: u64,
    last_unix: Option<u64>,
}

#[derive(Clone, Debug)]
struct Published {
    at_ms: u64,
    devices: Vec<crate::touchfacts::TouchFact>,
    problems: Vec<String>,
}

/// The least time between two writes of the report file, and the longest a report that did not change stays unwritten (its age stays true).
const PUBLISH_MIN_MS: u64 = 2_000;
const PUBLISH_KEEPALIVE_MS: u64 = 30_000;

#[derive(Serialize, Deserialize, Default)]
struct FileData {
    saved: Vec<(String, String)>,
}

const FILE: &str = "touch-map.json";

impl TouchMap {
    pub fn load(&mut self, dir: &Path) {
        self.dir = Some(dir.to_path_buf());
        self.saved = std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str::<FileData>(&t).ok()).unwrap_or_default().saved;
        self.gen += 1;
    }

    fn persist(&self) {
        if let Some(d) = &self.dir {
            let data = FileData { saved: self.saved.clone() };
            if let Err(e) = std::fs::write(d.join(FILE), serde_json::to_string_pretty(&data).unwrap_or_default()) {
                log::warn!("touch: could not keep the touch screen choices: {e}");
            }
        }
    }

    pub fn saved(&self) -> &[(String, String)] {
        &self.saved
    }

    /// Keep (or with `None` forget) the display a device belongs to.
    pub fn set_choice(&mut self, key: &str, display: Option<&str>) {
        self.saved.retain(|s| s.0 != key);
        if let Some(d) = display {
            self.saved.push((key.to_string(), d.to_string()));
        }
        self.gen += 1;
        self.persist();
    }

    /// Bumps whenever a choice or the calibration changes (the input thread then looks at the mapping again).
    pub fn generation(&self) -> u64 {
        self.gen
    }

    pub fn set_lines(&mut self, lines: Vec<DevLine>) {
        self.lines = lines;
    }

    pub fn lines(&self) -> &[DevLine] {
        &self.lines
    }

    /// `n` input events arrived from the touch device `key` at `now_unix` (a device the map does not hold is not counted).
    pub fn note_events(&mut self, key: &str, n: u64, now_unix: u64) {
        if n == 0 {
            return;
        }
        if let Some(s) = self.stats.iter_mut().find(|s| s.key == key) {
            if s.events == 0 {
                log::info!("touch: first event from {key} ({n} in the first read)");
            }
            s.events += n;
            s.last_unix = Some(now_unix);
        }
    }

    /// What the shell knows about its touch devices now: the mapping lines and the counts together.
    pub fn report(&self, now_unix: u64) -> crate::touchfacts::TouchReport {
        crate::touchfacts::TouchReport { written_unix: now_unix, devices: self.facts(), problems: self.problem_lines() }
    }

    fn problem_lines(&self) -> Vec<String> {
        self.problems.iter().map(|(p, e)| format!("{p}: not opened: {e}")).collect()
    }

    /// An input node could not be opened (`error`): shown by `dev info` until it opens.
    pub fn note_problem(&mut self, path: &str, error: &str) {
        match self.problems.iter_mut().find(|p| p.0 == path) {
            Some(p) => p.1 = error.to_string(),
            None => self.problems.push((path.to_string(), error.to_string())),
        }
    }

    /// The node opened (or is gone): no longer a problem.
    pub fn clear_problem(&mut self, path: &str) {
        self.problems.retain(|p| p.0 != path);
    }

    fn facts(&self) -> Vec<crate::touchfacts::TouchFact> {
        self.lines
            .iter()
            .filter_map(|l| {
                let s = self.stats.iter().find(|s| s.key == l.key)?;
                Some(crate::touchfacts::TouchFact { name: l.name.clone(), id: l.id.clone(), bus: s.bus.to_string(), display: l.display.clone(), how: l.how.clone(), events: s.events, opened_unix: s.opened_unix, last_event_unix: s.last_unix })
            })
            .collect()
    }

    /// Write the report file when something changed (at most every two seconds) or when it has not been written for 30 s. `Ok(false)`: nothing written.
    /// An empty report is written too: "no touch device found" is an answer.
    pub fn publish_to(&mut self, file: &Path, now_ms: u64, now_unix: u64) -> Result<bool, String> {
        let devices = self.facts();
        let problems = self.problem_lines();
        if let Some(p) = &self.published {
            let age = now_ms.saturating_sub(p.at_ms);
            if age < PUBLISH_MIN_MS || (p.devices == devices && p.problems == problems && age < PUBLISH_KEEPALIVE_MS) {
                return Ok(false);
            }
        }
        crate::touchfacts::write(file, &crate::touchfacts::TouchReport { written_unix: now_unix, devices: devices.clone(), problems: problems.clone() })?;
        self.published = Some(Published { at_ms: now_ms, devices, problems });
        Ok(true)
    }

    /// Forget what was published (a test starts again).
    pub fn reset_publishing(&mut self) {
        self.published = None;
    }

    pub fn start_calibration(&mut self, names: Vec<String>, now: u64) {
        if names.is_empty() {
            return;
        }
        self.calib = Some(Calib { names, step: 0, deadline: now + STEP_MS, placed: Vec::new() });
        self.gen += 1;
    }

    pub fn cancel_calibration(&mut self) {
        if self.calib.take().is_some() {
            self.gen += 1;
        }
    }

    /// The name of the display that shows the highlighted prompt now.
    pub fn calibrating(&self) -> Option<&str> {
        self.calib.as_ref().and_then(|c| c.names.get(c.step)).map(String::as_str)
    }

    fn advance(&mut self, now: u64) {
        if let Some(c) = &mut self.calib {
            c.step += 1;
            c.deadline = now + STEP_MS;
            if c.step >= c.names.len() {
                self.calib = None;
            }
            self.gen += 1;
        }
    }

    /// Nobody touched this display (Esc, or time ran out): on to the next.
    pub fn skip_calibration(&mut self, now: u64) {
        self.advance(now);
    }

    pub fn tick(&mut self, now: u64) {
        if self.calib.as_ref().is_some_and(|c| now >= c.deadline) {
            self.advance(now);
        }
    }

    /// A finger came down on the device `key` while calibrating: it belongs to the highlighted display. Returns
    /// `(device key, display)` when that was learned.
    pub fn tap(&mut self, key: &str, now: u64) -> Option<(String, String)> {
        let c = self.calib.as_ref()?;
        if c.placed.iter().any(|p| p == key) {
            return None; // already placed in this run
        }
        let name = c.names.get(c.step)?.clone();
        if let Some(c) = &mut self.calib {
            c.placed.push(key.to_string());
        }
        self.saved.retain(|s| s.0 != key);
        self.saved.push((key.to_string(), name.clone()));
        self.persist();
        self.advance(now);
        Some((key.to_string(), name))
    }
}

/// The map the input thread and the Settings page share.
pub fn shared() -> std::sync::MutexGuard<'static, TouchMap> {
    static S: OnceLock<Mutex<TouchMap>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(TouchMap::default())).lock().unwrap_or_else(|p| p.into_inner())
}

/// The report of the shell's touch devices, `None` while the shell's input thread has not looked yet (Settings then does not claim "none found").
pub fn current_report() -> Option<crate::touchfacts::TouchReport> {
    let m = shared();
    m.looked.then(|| m.report(crate::touchfacts::unix_now()))
}

/// Count events of a touch device and keep the report file `dev info` reads up to date; called by the input layer on each pass. A failed write
/// is logged once per run of failures, never silently dropped.
pub fn note_and_publish(counts: &[(String, u64)]) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let (now_ms, now_unix) = (now_ms(), crate::touchfacts::unix_now());
    let mut m = shared();
    for (k, n) in counts {
        m.note_events(k, *n, now_unix);
    }
    let Some(file) = m.publish_file.clone() else { return };
    if !m.looked {
        return;
    }
    match m.publish_to(&file, now_ms, now_unix) {
        Ok(_) => SAID.store(false, std::sync::atomic::Ordering::Relaxed),
        Err(e) => {
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!("touch: could not write the touch device report for `dev info`: {e}");
            }
        }
    }
}

/// Milliseconds on a clock that only goes forward, the same on every thread.
pub fn now_ms() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Read the kept choices from the folder of the display files (once the shell starts driving the displays).
pub fn init(dir: &Path) {
    let mut m = shared();
    m.load(dir);
    m.publish_file = Some(PathBuf::from(crate::touchfacts::FACTS_FILE));
}

/// Turn the output rectangles of the plan into what the mapper needs.
pub fn outs_of_plan(plan: &crate::dispdev::outputs::Plan) -> Vec<OutRect> {
    plan.outputs.iter().map(|o| OutRect { name: o.name.clone(), x: o.x, y: o.y, w: o.w(), h: o.h(), internal: crate::dispdev::outputs::is_internal(&o.name), rot: Rot::R0 }).collect()
}

/// Work out the mapping of every touch device against the displays, publish the lines for Settings and log the changes
/// (`logged` holds the last line of each device).
pub fn refresh(devs: &[std::sync::Arc<TouchDev>], outs: &[OutRect], logged: &mut Vec<(String, String)>) -> Vec<(String, Option<OutRect>)> {
    let mut m = shared();
    m.looked = true;
    let saved = m.saved().to_vec();
    let now_unix = crate::touchfacts::unix_now();
    for d in devs {
        if !m.stats.iter().any(|s| s.key == d.key) {
            m.stats.push(Stat { key: d.key.clone(), bus: crate::touchfacts::bus_kind(d.usb, &d.key), events: 0, opened_unix: now_unix, last_unix: None });
        }
    }
    m.stats.retain(|s| devs.iter().any(|d| d.key == s.key));
    let mut lines = Vec::new();
    let mut targets = Vec::new();
    for d in devs {
        let r = resolve(d, outs, &saved);
        let line = DevLine {
            key: d.key.clone(),
            id: d.id.clone(),
            name: d.name.clone(),
            display: r.display.map(|i| outs[i].name.clone()),
            how: r.how,
            saved: saved.iter().find(|s| s.0 == d.key).map(|s| s.1.clone()),
        };
        let text = line.log_line();
        match logged.iter_mut().find(|l| l.0 == d.key) {
            Some(l) if l.1 == text => {}
            Some(l) => {
                log::info!("{text}");
                l.1 = text;
            }
            None => {
                log::info!("{text}");
                logged.push((d.key.clone(), text));
            }
        }
        targets.push((d.key.clone(), r.display.map(|i| outs[i].clone())));
        lines.push(line);
    }
    logged.retain(|l| devs.iter().any(|d| d.key == l.0));
    m.set_lines(lines);
    targets
}

/// Tests that use the shared map take this first (the map is one per process).
#[cfg(any(test, feature = "test-support"))]
pub static SHARED_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
#[path = "touchmap_tests.rs"]
mod tests;
