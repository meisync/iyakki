//! The host: the one piece that drives an app on any target. It owns the app and its context data, turns raw pointers into gestures and
//! taps into actions (through the hit regions of the last frame), resizes and moves the pane, and publishes the dock status.
//! The desktop shell, the browser preview and the tests all use this same driver, so an app behaves the same everywhere.

use iyakki_uikit::look::Look;
use crate::typeface::TypeStyle;

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::{Hover, UiCx};
use crate::desktop::{Arrangement, DockPort, Pane, ViewInfo, WallpaperPort};
use crate::event::{Gesture, Mods, Phase, Pointer, UiEvent, UiKey};
use crate::gesture::Recognizer;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::tokens::{Line, Radius};
use crate::refresh::Refresher;

/// An event (or heartbeat) that takes the app longer than this is written to the log with the app's name: the thread that draws and reads the mouse
/// was busy that long (the lag of Stereo, Cameras and Radio, 2026-12-20).
pub const SLOW_EVENT_MS: u64 = 50;

static LONGEST: std::sync::Mutex<std::collections::BTreeMap<(&'static str, bool), u64>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// At most one slow line for each app and kind (heartbeat or event) in this many milliseconds; the ones kept back are counted in the next line.
pub const SLOW_LINE_EVERY_MS: u64 = 1000;
/// An app whose heartbeats made the program's memory grow by this much since its last memory line gets a line of its own.
pub const MEMORY_LINE_STEP_KB: i64 = 16 * 1024;

/// What the host keeps for each app beside the longest times: when its last slow line was written and how many were kept back (per kind), and
/// how much the program's memory grew while this app's heartbeats ran.
#[derive(Default)]
struct AppNote {
    last_line_ms: [Option<u64>; 2],
    kept_back: [u32; 2],
    grown_kb: i64,
    told_kb: i64,
}

static NOTES: std::sync::Mutex<std::collections::BTreeMap<&'static str, AppNote>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
static MEMORY_PROBE: std::sync::OnceLock<fn() -> u64> = std::sync::OnceLock::new();

/// The shell gives the host a way to read how much memory the program holds now (resident, in kB). The SDK reads nothing of the machine itself.
/// With it, each app's heartbeat is measured (memory before and after) and the slow line says the program's memory and the app's share of
/// its growth; an app that grows gets a line of its own every [`MEMORY_LINE_STEP_KB`]. All apps of a program share one memory, so the share
/// is what grew WHILE the app's heartbeat ran: a good hint, not an exact count. Set once.
pub fn set_memory_probe(f: fn() -> u64) {
    let _ = MEMORY_PROBE.set(f);
}

fn memory_kb() -> Option<u64> {
    MEMORY_PROBE.get().map(|f| f())
}

/// How much the program's memory grew during this app's heartbeats, in kB (0 without a probe; it can be negative when memory was given back).
pub fn memory_grown_kb(app: &str) -> i64 {
    NOTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().filter(|(a, _)| **a == app).map(|(_, n)| n.grown_kb).sum()
}

/// The words of a slow line: the app, the time, the lines kept back since the last one, and the memory when a probe is set.
pub fn slow_line(app: &str, tick: bool, ms: u64, kept_back: u32, memory: Option<(u64, i64)>) -> String {
    let more = if kept_back > 0 { format!("; {kept_back} more slow ones since the last line") } else { String::new() };
    let mem = match memory {
        Some((rss, grown)) => format!("; memory {} MB, {}{} MB during this app's heartbeats", rss / 1024, if grown >= 0 { "+" } else { "" }, grown / 1024),
        None => String::new(),
    };
    format!("iyakki-ui: slow {} in {app}: {ms} ms (the UI thread was busy; a view must read a mailbox, not wait for the core){more}{mem}", if tick { "tick" } else { "event" })
}

/// Whether a slow line may be written now for this app and kind, and how many were kept back since the last (the rate limit). `None`: keep it back.
fn slow_line_due(app: &'static str, tick: bool, now_ms: u64) -> Option<u32> {
    let mut all = NOTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let n = all.entry(app).or_default();
    let k = tick as usize;
    if n.last_line_ms[k].is_some_and(|t| now_ms.saturating_sub(t) < SLOW_LINE_EVERY_MS) {
        n.kept_back[k] += 1;
        return None;
    }
    n.last_line_ms[k] = Some(now_ms);
    Some(std::mem::take(&mut n.kept_back[k]))
}

/// A heartbeat of `app` ran while the program's memory went from `before` to `after` kB: the growth is added to the app's share, and a line
/// is due (its words are returned) each time the share passed another [`MEMORY_LINE_STEP_KB`].
fn note_memory(app: &'static str, before: u64, after: u64) -> Option<String> {
    let mut all = NOTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let n = all.entry(app).or_default();
    n.grown_kb += after as i64 - before as i64;
    if n.grown_kb - n.told_kb >= MEMORY_LINE_STEP_KB {
        n.told_kb = n.grown_kb;
        return Some(format!("iyakki-ui: memory: {app} grew by {} MB during its heartbeats (the program holds {} MB)", n.grown_kb / 1024, after / 1024));
    }
    None
}

/// F-PERF-04: the upper edges (microseconds) of the buckets in which the host counts the event times of each app; the last one has no edge.
const BUCKET_EDGES_US: [u64; 15] = [250, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 128_000, 256_000, 512_000, 1_024_000, 2_048_000, u64::MAX];
/// A line with the event statistics of every app that had new events is written at most this often (milliseconds).
pub const STATS_LINE_EVERY_MS: u64 = 30_000;

#[derive(Default, Clone)]
struct Hist {
    counts: [u64; 15],
    total: u64,
    /// How many events were counted when the stats line of this app was last written.
    told: u64,
}

static HIST: std::sync::Mutex<std::collections::BTreeMap<(&'static str, bool), Hist>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
static LAST_STATS_MS: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// What the host knows of the event times of one app and kind: how many, the median and the p95 (the upper edge of the bucket the 95th percent fell in, never above the
/// longest) and the longest, all in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct EventStat {
    pub app: String,
    pub tick: bool,
    pub count: u64,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub max_ms: f32,
}

fn percentile_us(h: &Hist, pct: u64, max_us: u64) -> u64 {
    let rank = (h.total * pct).div_ceil(100).max(1);
    let mut cum = 0;
    for (i, c) in h.counts.iter().enumerate() {
        cum += c;
        if cum >= rank {
            return BUCKET_EDGES_US[i].min(max_us);
        }
    }
    max_us
}

fn stat_of(app: &str, tick: bool, h: &Hist, max_us: u64) -> EventStat {
    EventStat { app: app.to_string(), tick, count: h.total, p50_ms: percentile_us(h, 50, max_us) as f32 / 1000.0, p95_ms: percentile_us(h, 95, max_us) as f32 / 1000.0, max_ms: max_us as f32 / 1000.0 }
}

/// Count one event (or heartbeat) of `app` that took `us` microseconds: the longest time and the histogram are updated. The host calls this for every event it gives an app.
pub fn record_event_us(app: &'static str, tick: bool, us: u64) {
    let mut m = LONGEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let e = m.entry((app, tick)).or_insert(0);
    *e = (*e).max(us);
    drop(m);
    let mut h = HIST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let h = h.entry((app, tick)).or_default();
    let i = BUCKET_EDGES_US.iter().position(|e| us <= *e).unwrap_or(BUCKET_EDGES_US.len() - 1);
    h.counts[i] += 1;
    h.total += 1;
}

/// The statistics of one app's events (`tick` false) or heartbeats (`tick` true); `None` when none was counted yet.
pub fn event_stat(app: &str, tick: bool) -> Option<EventStat> {
    let h = HIST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (_, hist) = h.iter().find(|((a, t), _)| *a == app && *t == tick)?;
    let max_us = (longest_event_ms(app, tick) * 1000.0).round() as u64;
    Some(stat_of(app, tick, hist, max_us))
}

/// The statistics of every app and kind counted so far (what the SYSTEM app's performance report reads).
pub fn all_event_stats() -> Vec<EventStat> {
    let keys: Vec<(&'static str, bool)> = HIST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().copied().collect();
    keys.into_iter().filter_map(|(a, t)| event_stat(a, t)).collect()
}

/// The words of a stats line; dist/qemu/measure-runtime.py reads this exact shape.
pub fn stats_line(s: &EventStat) -> String {
    format!("iyakki-ui: event stats: app={} events={} p50={:.1} p95={:.1} max={:.1}", s.app, s.count, s.p50_ms, s.p95_ms, s.max_ms)
}

/// Whether a stats line is due: none was written yet, or `every` milliseconds passed since the last.
pub fn stats_due(last: Option<u64>, now_ms: u64, every: u64) -> bool {
    last.is_none_or(|t| now_ms.saturating_sub(t) >= every)
}

/// The stats lines to write now (for the apps with events since the last line), or none when it is too soon.
fn stats_lines_due(now_ms: u64) -> Vec<String> {
    let mut last = LAST_STATS_MS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !stats_due(*last, now_ms, STATS_LINE_EVERY_MS) {
        return Vec::new();
    }
    *last = Some(now_ms);
    drop(last);
    let mut out = Vec::new();
    let mut h = HIST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for ((app, tick), hist) in h.iter_mut() {
        if !*tick && hist.total > hist.told {
            hist.told = hist.total;
            let max_us = LONGEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&(*app, *tick)).copied().unwrap_or(0);
            out.push(stats_line(&stat_of(app, *tick, hist, max_us)));
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn note_event_time(app: &'static str, tick: bool, took: std::time::Duration, now_ms: u64) {
    let us = took.as_micros() as u64;
    record_event_us(app, tick, us);
    for line in stats_lines_due(now_ms) {
        eprintln!("{line}");
    }
    if us >= SLOW_EVENT_MS * 1000 {
        if let Some(kept_back) = slow_line_due(app, tick, now_ms) {
            let memory = memory_kb().map(|rss| (rss, memory_grown_kb(app)));
            eprintln!("{}", slow_line(app, tick, us / 1000, kept_back, memory));
        }
    }
}

/// The longest heartbeat (`tick`) or event of an app in this process, in milliseconds (0 when none yet): what the owner reads to see the stalls are gone.
pub fn longest_event_ms(app: &str, tick: bool) -> f32 {
    let m = LONGEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    m.iter().filter(|((a, t), _)| *a == app && *t == tick).map(|(_, us)| *us as f32 / 1000.0).fold(0.0, f32::max)
}

pub struct Host<A: UiApp> {
    pub app: A,
    pub look: Look,
    pub arrangement: Arrangement,
    pub pane: Pane,
    pub view: ViewInfo,
    pub touch: bool,
    pub text_scale: f32,
    /// The person's type choices (family, line height, letter spacing, tabular figures); the shell sets them from the core's settings.
    pub type_style: TypeStyle,
    /// The width (pane units) of the bottom-right corner the host keeps for a button of its own, such as the on-screen keyboard's; 0 when none. What `UiCx::corner_reserve` tells the app.
    pub corner_reserve: f32,
    pub dock: Box<dyn DockPort>,
    pub wallpaper: Box<dyn WallpaperPort>,
    recognizer: Recognizer,
    last: Option<DisplayList>,
    /// Where the current drag began and the action of the hit region under it (for drag and drop).
    drag: Option<((f32, f32), Option<u32>)>,
    /// The pointer over the pane with no button or finger down, and the hit region of the last frame under it.
    hover: Hover,
    /// The clock of the last heartbeat (`tick`), in milliseconds: what `UiCx::now_ms` tells the app.
    now_ms: u64,
    /// When each port the app asked about was last refreshed, and whether the pane is shown (nothing is refreshed while it is not).
    refresher: Refresher,
    active: bool,
    /// A long press was made since the flag was last taken (the shell reads it to keep its own long-press menu from opening on top).
    long_pressed: bool,
    /// The action of the control the keyboard walk is on (F-SDK-284), when the app asked for the walk and the person pressed Tab.
    walk: Option<u32>,
    /// F-SDK-8906: the last heartbeat changed nothing (the app said so, no gesture or port refresh came with it) and no event has come since.
    quiet: bool,
    /// F-SDK-740 (lane W6-1): a finger's drag that is still going on after the lift (a fling): see [`Coast`].
    coast: Option<Coast>,
    /// The host clock until which a veil is still easing (the pointer crossed the edge of a control a moment ago): the host is not quiet before it (F-SDK-814).
    eased_until: u64,
}

/// F-SDK-740 (W6-1): a vertical drag the host keeps going after the finger lifted. The host tells the app what a finger still moving would: a `DragStart` at
/// the place of the lift, then on each beat a `Drag` whose distance grows with a speed that dies away, and a `DragEnd` when it is slow; so every scroll area,
/// list and view that follows a drag coasts with no change of its own. A new finger, the wheel, a key or a resize ends it at once. It is not a drag and
/// drop (the host's own drop is not made from it). To remove: this struct, the `coast` field and the lines marked F-SDK-740 here.
#[derive(Clone, Copy, Debug)]
struct Coast {
    x: f32,
    y: f32,
    /// Units a second, up is negative.
    v: f32,
    /// How far the coasting drag has gone since its start.
    dy: f32,
    /// The heartbeat clock of the last step.
    at: u64,
}

/// The time constant of the slowing (ms): the drag goes about the speed times this far; below the stop speed (units a second) it ends; one beat counts for at
/// most this long (a stalled screen does not jump).
const COAST_TAU_MS: f32 = 325.0;
const COAST_STOP: f32 = 40.0;
const COAST_MAX_DT_MS: u64 = 64;

/// How long after the pointer crossed a control's edge frames are wanted: longer than the slowest motion time of a skin (320 ms).
const EASE_WINDOW_MS: u64 = 400;

/// A control as big as this share of the pane each way is a backdrop, not a button (the keyboard walk skips it).
const WALK_BACKDROP: f32 = 0.9;

impl<A: UiApp> Host<A> {
    /// The pane starts as the whole primary screen in the view "main".
    pub fn new(app: A, look: Look, arrangement: Arrangement, dock: Box<dyn DockPort>, wallpaper: Box<dyn WallpaperPort>) -> Host<A> {
        let s = arrangement.primary().clone();
        let (w, h) = s.logical_size();
        Host {
            app,
            look,
            pane: Pane { screen: s.id, view: "main".into(), w, h },
            view: ViewInfo { name: "main".into(), index: 0, count: 1 },
            arrangement,
            touch: false,
            text_scale: 1.0,
            type_style: TypeStyle::default(),
            corner_reserve: 0.0,
            dock,
            wallpaper,
            recognizer: Recognizer::new(),
            last: None,
            drag: None,
            hover: Hover::default(),
            now_ms: 0,
            refresher: Refresher::new(),
            active: true,
            long_pressed: false,
            walk: None,
            quiet: false,
            eased_until: 0,
            coast: None,
        }
    }

    /// The controls the keyboard walk visits: the buttons, links and tabs of the last frame that are not disabled and not as big as the pane (a backdrop),
    /// one for each action, in the order they were drawn.
    fn walk_targets(&self) -> Vec<(Rect, u32)> {
        let Some(l) = self.last.as_ref() else { return Vec::new() };
        let mut out: Vec<(Rect, u32)> = Vec::new();
        for op in &l.ops {
            if let Op::Hit(r, h) = op {
                let kind_ok = matches!(h.role, Role::Button | Role::Link | Role::Tab | Role::Switch | Role::Slider);
                let backdrop = r.w >= l.width * WALK_BACKDROP && r.h >= l.height * WALK_BACKDROP;
                if kind_ok && h.state & Hit::DISABLED == 0 && !backdrop && r.w > 0.0 && r.h > 0.0 && !out.iter().any(|(_, a)| *a == h.action) {
                    out.push((*r, h.action));
                }
            }
        }
        out
    }

    /// The names of the controls the keyboard walk visits, in order (for a test and a screen reader).
    pub fn walk_names(&self) -> Vec<String> {
        let Some(l) = self.last.as_ref() else { return Vec::new() };
        let targets = self.walk_targets();
        targets.iter().filter_map(|(_, a)| l.ops.iter().find_map(|op| if let Op::Hit(_, h) = op { (h.action == *a).then(|| h.name.clone()) } else { None })).collect()
    }

    /// The name of the control the keyboard walk is on (for a test and for a screen reader's focus).
    pub fn walk_name(&self) -> Option<String> {
        let a = self.walk?;
        let l = self.last.as_ref()?;
        l.ops.iter().find_map(|op| if let Op::Hit(_, h) = op { (h.action == a && matches!(h.role, Role::Button | Role::Link | Role::Tab | Role::Switch | Role::Slider)).then(|| h.name.clone()) } else { None })
    }

    /// Move the ring one control on (or back); false when the screen has no control to walk to.
    fn walk_step(&mut self, back: bool) -> bool {
        let t = self.walk_targets();
        if t.is_empty() {
            return false;
        }
        let at = self.walk.and_then(|a| t.iter().position(|(_, x)| *x == a));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => t.len() - 1,
            (Some(i), false) => (i + 1) % t.len(),
            (Some(i), true) => (i + t.len() - 1) % t.len(),
        };
        self.walk = Some(t[next].1);
        true
    }

    /// The keyboard walk: true when the key was the walk's (the app is not told).
    fn walk_key(&mut self, k: UiKey, mods: Mods) -> Option<Flow> {
        match k {
            UiKey::Tab if mods == Mods::NONE || mods == Mods::SHIFT => self.walk_step(mods == Mods::SHIFT).then_some(Flow::Stay),
            UiKey::Enter | UiKey::Char(' ') if mods == Mods::NONE => {
                let a = self.walk.filter(|a| self.walk_targets().iter().any(|(_, x)| x == a))?;
                Some(self.event_to_app(&UiEvent::Action(a)))
            }
            UiKey::Esc if mods == Mods::NONE && self.walk.is_some() => {
                self.walk = None;
                Some(Flow::Stay)
            }
            _ => None,
        }
    }

    /// Give the app one event. An app that asked for the keyboard walk ([`UiApp::wants_walk`]) is not told the keys the walk uses.
    pub fn event(&mut self, ev: &UiEvent) -> Flow {
        // F-SDK-740: anything but the heartbeat and a gesture ends a coasting drag (a wheel step, a key, a resize, a press)
        if self.coast.is_some() && !matches!(ev, UiEvent::Tick | UiEvent::Gesture(_)) {
            self.stop_coast();
        }
        // F-SDK-7495: the second walk key (Ctrl+Tab, F6) works while a text field has the keyboard; the app is never told it
        if self.app.wants_walk_keys() {
            if let Some((k, m)) = ev.key_parts() {
                if let Some(back) = second_walk_key(k, m) {
                    self.walk_step(back);
                    return Flow::Stay;
                }
                // with the ring on from the second key, Enter uses the control and Esc takes the ring away, field or not
                if self.walk.is_some() && m == Mods::NONE && matches!(k, UiKey::Enter | UiKey::Esc) {
                    if let Some(f) = self.walk_key(k, m) {
                        return f;
                    }
                }
            }
        }
        if self.app.wants_walk() {
            let walked = match ev {
                UiEvent::Key(k) if !self.app.wants_keyboard() => self.walk_key(*k, Mods::NONE),
                UiEvent::KeyMod(k, m) if !self.app.wants_keyboard() => self.walk_key(*k, *m),
                // a pointer takes the ring away: the person is using the pointer now
                UiEvent::Pointer(p) if p.phase == Phase::Down => {
                    self.walk = None;
                    None
                }
                _ => None,
            };
            if let Some(f) = walked {
                return f;
            }
        } else if self.app.wants_walk_keys() {
            if let UiEvent::Pointer(p) = ev {
                if p.phase == Phase::Down {
                    self.walk = None;
                }
            }
        }
        self.event_to_app(ev)
    }

    fn event_to_app(&mut self, ev: &UiEvent) -> Flow {
        // F-SDK-8906: anything but the heartbeat is a change the screen has not drawn yet (the heartbeat sets the flag again at its end)
        if !matches!(ev, UiEvent::Tick) {
            self.quiet = false;
        }
        let Host { app, look, arrangement, pane, view, touch, text_scale, type_style, dock, wallpaper, now_ms, hover, corner_reserve, .. } = self;
        let flow = {
            let mut cx = UiCx { look, arrangement, pane, view, touch: *touch, text_scale: *text_scale, type_style: *type_style, now_ms: *now_ms, hover: *hover, corner_reserve: *corner_reserve, dock: &mut **dock, wallpaper: &mut **wallpaper };
            // a wasm tile has no clock to read here (`Instant::now` traps there): the timing is for the native shell and program only
            #[cfg(not(target_arch = "wasm32"))]
            let t = std::time::Instant::now();
            // the memory is read around a heartbeat only (four a second, not every move of the mouse)
            #[cfg(not(target_arch = "wasm32"))]
            let before = if matches!(ev, UiEvent::Tick) { memory_kb() } else { None };
            let flow = app.event(ev, &mut cx);
            #[cfg(not(target_arch = "wasm32"))]
            {
                if let (Some(b), Some(a)) = (before, memory_kb()) {
                    if let Some(line) = note_memory(app.id(), b, a) {
                        eprintln!("{line}");
                    }
                }
                note_event_time(app.id(), matches!(ev, UiEvent::Tick), t.elapsed(), *now_ms);
            }
            flow
        };
        if let Some(st) = app.dock_status() {
            dock.set_status(app.id(), st);
        }
        flow
    }

    /// The action of the hit region of the last frame at a place: what a tap there would be told (the tile adapter uses it to tell a tap
    /// the host already resolved from the tile ABI's `Hit` event for the same tap).
    pub fn action_at(&self, x: f32, y: f32) -> Option<u32> {
        self.last.as_ref().and_then(|l| l.hit_test(x, y)).map(|h| h.action)
    }

    /// Whether the app wants the on-screen keyboard now (a field is in focus). The shell, the tile adapter and the browser read this after
    /// each event and show or hide the keyboard.
    pub fn wants_keyboard(&self) -> bool {
        self.app.wants_keyboard()
    }

    /// KI-50904: a press at (x, y) that is not on a text box of the last frame, while a text box has the keys: the app lets go of it (`UiApp::blur_text`).
    fn blur_outside(&mut self, x: f32, y: f32) {
        if !self.app.wants_keyboard() {
            return;
        }
        let on_field = self.last.as_ref().and_then(|l| l.hit_test(x, y)).is_some_and(|h| h.role == crate::canvas::Role::Field);
        if !on_field {
            self.app.blur_text();
        }
    }

    /// A raw pointer: it goes to the app, and the gestures it makes follow; a tap on a hit region of the last frame is its `Action`.
    pub fn pointer(&mut self, p: Pointer) -> Flow {
        if p.phase == Phase::Down {
            self.blur_outside(p.x, p.y);
        }
        self.track_hover(&p);
        let mut flow = self.event(&UiEvent::Pointer(p));
        for g in self.recognizer.feed(&p) {
            flow = self.gesture(g, flow);
        }
        flow
    }

    /// A finger of a touch screen, in the app's own units: only the gestures come out (drag, swipe, long press, pinch), never `Tap`, and the app
    /// is not told a `Pointer`. The desktop shell makes the click of a tap itself from its hit regions (`Event::Row`), and `Pointer` would be a
    /// second press; so a tap through here is not an `Action` a second time. The mouse is `Host::mouse`, which keeps its tap.
    pub fn finger(&mut self, x: f32, y: f32, phase: Phase, t_ms: u64) -> Flow {
        let p = Pointer { id: 1, x, y, phase, t_ms };
        let mut flow = Flow::Stay;
        if phase == Phase::Down {
            self.blur_outside(x, y);
        }
        // F-SDK-740: a finger that comes down stops what is still coasting
        if matches!(phase, Phase::Down | Phase::Cancel) {
            self.stop_coast();
        }
        for g in self.recognizer.feed(&p) {
            match g {
                Gesture::Tap { .. } => {}
                // F-SDK-740: a fast lift of an up or down drag goes on for a while
                Gesture::Fling { vy, vx } if vy.abs() >= vx.abs() && self.app.wants_fling() => self.start_coast(x, y, vy),
                Gesture::Fling { .. } => {}
                _ => flow = self.gesture(g, flow),
            }
        }
        flow
    }

    /// F-SDK-740 (W6-1): start a drag that goes on at `v` (units a second) from the place of the lift.
    fn start_coast(&mut self, x: f32, y: f32, v: f32) {
        self.stop_coast();
        self.event_to_app(&UiEvent::Gesture(Gesture::DragStart { x, y }));
        self.coast = Some(Coast { x, y, v, dy: 0.0, at: self.now_ms });
    }

    /// F-SDK-740 (W6-1): end a coasting drag where it is.
    fn stop_coast(&mut self) {
        if let Some(c) = self.coast.take() {
            let _ = (c.x, c.y);
            self.event_to_app(&UiEvent::Gesture(Gesture::DragEnd { dx: 0.0, dy: c.dy }));
        }
    }

    /// F-SDK-740 (W6-1): one beat of a coasting drag; true when there was one.
    fn coast_step(&mut self, now: u64) -> bool {
        let Some(mut c) = self.coast.take() else { return false };
        let dt = now.saturating_sub(c.at).clamp(1, COAST_MAX_DT_MS) as f32;
        c.at = now;
        c.dy += c.v * dt / 1000.0;
        c.v *= (-dt / COAST_TAU_MS).exp();
        if c.v.abs() < COAST_STOP {
            self.event_to_app(&UiEvent::Gesture(Gesture::DragEnd { dx: 0.0, dy: c.dy }));
        } else {
            self.event_to_app(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: c.dy }));
            self.coast = Some(c);
        }
        true
    }

    /// Keep the hover: the place of the mouse (id 0, not a finger) after every press, move and lift; a cancel or a touch host has none.
    fn track_hover(&mut self, p: &Pointer) {
        if self.touch || p.phase == Phase::Cancel {
            self.hover = Hover::default();
        } else if p.id == 0 {
            self.hover.at = Some((p.x, p.y));
            let over = self.action_at(p.x, p.y);
            self.set_hover_action(over);
            match p.phase {
                Phase::Down => {
                    self.hover.pressed = self.hover.action;
                    self.hover.pressed_at = Some((p.x, p.y));
                    self.hover.pressed_ms = self.now_ms;
                }
                _ => {
                    self.hover.pressed = None;
                    self.hover.pressed_at = None;
                }
            }
        }
    }

    /// Set the control the pointer is over; coming over another one stamps the clock, so the hover veil can ease in from then (F-SDK-814).
    fn set_hover_action(&mut self, over: Option<u32>) {
        if over != self.hover.action {
            self.hover.since_ms = self.now_ms;
            self.eased_until = self.now_ms + EASE_WINDOW_MS;
            // the control the pointer leaves fades out (F-SDK-814); coming over a control keeps the one left before until it has faded
            if let Some(was) = self.hover.action {
                self.hover.left = Some(was);
                self.hover.left_ms = self.now_ms;
            }
        }
        self.hover.action = over;
    }

    /// The pointer left the pane (the mouse went over the header or another pane): nothing is hovered any more.
    pub fn pointer_left(&mut self) {
        self.hover = Hover::default();
    }

    /// Where the pointer is over the pane and what it is over (what `UiCx::hover` tells the app).
    pub fn hover(&self) -> Hover {
        self.hover
    }

    /// The pane is shown (true, the start) or hidden (false: another view, a screen that is off): while it is hidden no port is refreshed, and when it is shown
    /// again a port whose time passed is refreshed at the next heartbeat.
    pub fn set_active(&mut self, on: bool) {
        self.active = on;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// A port of the app's plan has news (a push from the core or the shell): the app is told now (`UiEvent::Refresh`) and the port's timer starts again.
    /// False, and nothing is sent, for a port that is not in the app's plan or while the pane is hidden (the next refresh after it is shown reads the news).
    pub fn port_ready(&mut self, port: &str) -> bool {
        if !self.active {
            return false;
        }
        let Some(r) = self.app.refresh_plan().into_iter().find(|r| r.port == port) else { return false };
        self.refresher.touched(r.port, self.now_ms);
        self.event(&UiEvent::Refresh(r.port));
        true
    }

    /// A key press with the modifiers held, from any host: an app that says `wants_all_keys` gets `UiEvent::key_with` (a plain press is still `Key`);
    /// any other app gets what it always did: a plain press, Shift with an arrow as the arrow, and nothing for Ctrl, Alt, Home, End, Page Up, Page Down
    /// and the function keys.
    pub fn key(&mut self, k: UiKey, m: Mods) -> Flow {
        if self.app.wants_all_keys() {
            self.event(&UiEvent::key_with(k, m))
        } else if self.app.wants_walk_keys() && second_walk_key(k, m).is_some() {
            self.event(&UiEvent::KeyMod(k, m))
        } else if k.is_extended() || m.ctrl || m.alt {
            Flow::Stay
        } else {
            self.event(&UiEvent::Key(k))
        }
    }

    /// Whether the app opted in to the second walk key (`UiApp::wants_walk_keys`, F-SDK-7495): a host gives it Ctrl+Tab and F6 and nothing else beyond the plain keys.
    pub fn wants_walk_keys(&self) -> bool {
        self.app.wants_walk_keys()
    }

    /// Whether the app wants the keys beyond the plain ones (`UiApp::wants_all_keys`): a host with its own key map asks before it maps them.
    pub fn wants_all_keys(&self) -> bool {
        self.app.wants_all_keys()
    }

    /// Whether the app wants the raw pointer over its pictures (`UiApp::wants_pointer`).
    pub fn wants_pointer(&self) -> bool {
        self.app.wants_pointer()
    }

    /// KI-31000: whether the app selects text with the mouse (`UiApp::wants_text_select`).
    pub fn wants_text_select(&self) -> bool {
        self.app.wants_text_select()
    }

    /// KI-31101: whether words are selected in an app that offers the shell's Copy / Select all menu (`UiApp::text_selected`).
    pub fn text_selected(&self) -> Option<bool> {
        self.app.text_selected()
    }

    /// F-SDK-7908: whether the app wants a right click anywhere in its pane (`UiApp::wants_secondary`).
    pub fn wants_secondary(&self) -> bool {
        self.app.wants_secondary()
    }

    /// Whether the app sends Alt on to a remote program (`UiApp::wants_alt`).
    pub fn wants_alt(&self) -> bool {
        self.app.wants_alt()
    }

    /// Whether the app handles the finger's gestures (`UiApp::wants_touch`): the shell asks before it sends fingers.
    pub fn wants_touch(&self) -> bool {
        self.app.wants_touch()
    }

    /// KI-41400: whether the app takes the mouse's drag as a finger's (`UiApp::wants_mouse_drag`).
    pub fn wants_mouse_drag(&self) -> bool {
        self.app.wants_mouse_drag()
    }

    /// Whether a long press was made since the last call (and forget it).
    pub fn take_long_press(&mut self) -> bool {
        std::mem::take(&mut self.long_pressed)
    }

    /// KI-9700: whether the app walks its controls with the keyboard (`UiApp::wants_walk`, or the second walk key): a host that draws on pixels keeps the
    /// controls of each frame for the host ([`Host::set_last`]) for such an app, since the ring is found from them.
    pub fn wants_walk(&self) -> bool {
        self.app.wants_walk() || self.app.wants_walk_keys()
    }

    /// Whether the app wants pointer moves (`UiApp::wants_hover`): the shell asks before it sends them.
    pub fn wants_hover(&self) -> bool {
        // a skin with state layers (the Material family) draws a hover and a press on every control, so every app of it wants the moves
        // KI-22201: a drag selects only if the moves of the held button arrive, so an app that selects with the mouse is sent them whether or not it draws a hover
        self.app.wants_hover() || self.app.wants_text_select() || crate::skin::Skin::of(&self.look).layers.any()
    }

    fn gesture(&mut self, g: Gesture, so_far: Flow) -> Flow {
        // F-SDK-740: the speed of a lift is the host's own (see `finger`); a mouse drag never flings
        if matches!(g, Gesture::Fling { .. }) {
            return so_far;
        }
        let mut flow = so_far;
        if matches!(g, Gesture::LongPress { .. }) {
            self.long_pressed = true;
        }
        let action = match g {
            Gesture::Tap { x, y } => self.last.as_ref().and_then(|l| l.hit_test(x, y)).map(|h| h.action),
            _ => None,
        };
        if self.event(&UiEvent::Gesture(g)) == Flow::Back {
            flow = Flow::Back;
        }
        // drag and drop: a drag that starts on a hit region and ends over a different one is a Drop of the first onto the second
        match g {
            Gesture::DragStart { x, y } => self.drag = Some(((x, y), self.action_at(x, y))),
            Gesture::DragEnd { dx, dy } => {
                if let Some(((sx, sy), Some(from))) = self.drag.take() {
                    if let Some(to) = self.action_at(sx + dx, sy + dy).filter(|t| *t != from) {
                        if self.event(&UiEvent::Drop { from, to }) == Flow::Back {
                            flow = Flow::Back;
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(a) = action {
            if self.event(&UiEvent::Action(a)) == Flow::Back {
                flow = Flow::Back;
            }
        }
        flow
    }

    /// Whether the app shows something that moves on its own (see `UiApp::wants_frames`): the shell keeps drawing while it does.
    pub fn wants_frames(&self) -> bool {
        // a dialog that is growing or fading needs the next frame whether or not the app knows it (F-SDK-811)
        self.app.wants_frames() || crate::modal::dialog_moving()
    }

    /// F-SDK-8906: true when the last heartbeat changed nothing on the screen and nothing has happened since: the shell may then draw at the slow net.
    pub fn quiet(&self) -> bool {
        self.quiet
    }

    /// The clock moved on (long presses) and the heartbeat.
    pub fn tick(&mut self, now_ms: u64) -> Flow {
        self.now_ms = now_ms;
        let mut flow = Flow::Stay;
        // F-SDK-740: a coasting drag moves on at each beat and keeps the screen awake
        let mut other = self.coast_step(now_ms);
        for g in self.recognizer.tick(now_ms) {
            other = true;
            flow = self.gesture(g, flow);
        }
        if self.event(&UiEvent::Tick) == Flow::Back {
            flow = Flow::Back;
        }
        // the ports the app asked to be told about (F-SDK-343): the host keeps the time, the app is told when it is due
        let plan = self.app.refresh_plan();
        if !plan.is_empty() || !self.refresher.is_empty() {
            for port in self.refresher.due(now_ms, &plan, self.active) {
                other = true;
                if self.event(&UiEvent::Refresh(port)) == Flow::Back {
                    flow = Flow::Back;
                }
            }
        }
        // F-SDK-8906: quiet only when the app says the tick changed nothing and nothing else (a gesture, a port refreshed) came with it
        // a veil that is easing in or out wants a frame at each beat, whatever the app says about its tick (F-SDK-814)
        self.quiet = !other && now_ms >= self.eased_until && !self.app.changed_by_tick();
        flow
    }

    /// Mouse press, release and move are `Pointer`s too (id 0).
    pub fn mouse(&mut self, x: f32, y: f32, phase: Phase, t_ms: u64) -> Flow {
        self.pointer(Pointer { id: 0, x, y, phase, t_ms })
    }

    /// The pane was resized (a window drag, a rotation).
    pub fn resize(&mut self, w: f32, h: f32) {
        if (self.pane.w, self.pane.h) != (w, h) {
            self.pane.w = w;
            self.pane.h = h;
            self.event(&UiEvent::Resized);
        }
    }

    /// The pane moved to another screen and view (size from the screen unless the caller resizes it after).
    pub fn move_to(&mut self, screen: u32, view: ViewInfo) {
        let s = self.arrangement.resolve(screen).clone();
        let (w, h) = s.logical_size();
        self.pane = Pane { screen: s.id, view: view.name.clone(), w, h };
        self.view = view;
        self.event(&UiEvent::Resized);
    }

    /// The shell's pane manager says where this app is drawn now: the pane (screen, view, size in logical units) and the view's place in the
    /// person's views. `Resized` is sent only when something changed (so a still pane costs the app nothing). True when it did.
    pub fn place(&mut self, pane: Pane, view: ViewInfo) -> bool {
        if self.pane == pane && self.view == view {
            return false;
        }
        self.pane = pane;
        self.view = view;
        self.event(&UiEvent::Resized);
        true
    }

    /// A screen was unplugged: a pane that was on it moves back to the primary screen, so nothing is lost.
    pub fn unplug_screen(&mut self, id: u32) -> bool {
        if !self.arrangement.unplug(id) {
            return false;
        }
        if self.pane.screen == id {
            let v = self.view.clone();
            let p = self.arrangement.primary().id;
            self.move_to(p, v);
        }
        true
    }

    /// Draw the frame on a canvas (the pane takes the canvas's size).
    pub fn draw(&mut self, canvas: &mut dyn Canvas) {
        let (w, h) = canvas.size();
        self.pane.w = w;
        self.pane.h = h;
        let Host { app, look, arrangement, pane, view, touch, text_scale, type_style, dock, wallpaper, now_ms, hover, corner_reserve, walk, last, .. } = self;
        let cx = UiCx { look, arrangement, pane, view, touch: *touch, text_scale: *text_scale, type_style: *type_style, now_ms: *now_ms, hover: crate::cx::Hover { focus: *walk, ..*hover }, corner_reserve: *corner_reserve, dock: &mut **dock, wallpaper: &mut **wallpaper };
        crate::modal::clear_moving();
        canvas.set_type(cx.type_style.opts());
        // a plain `Canvas::icon` of the app draws with the skin's icon weight (F-SDK-3903)
        canvas.set_icon_weight(cx.metrics().skin.icon_weight);
        app.view(canvas, &cx);
        // the keyboard walk's ring over the control it is on (the places come from the last frame, which has the same layout unless the screen just changed)
        if let Some(a) = *walk {
            if let Some((r, _)) = last.as_ref().map(|l| l.ops.iter().filter_map(|op| if let Op::Hit(r, h) = op { Some((*r, h)) } else { None }).find(|(_, h)| h.action == a && matches!(h.role, Role::Button | Role::Link | Role::Tab | Role::Switch | Role::Slider))).flatten() {
                let m = cx.metrics();
                let grow = m.line(Line::Normal);
                canvas.outline(Rect::new(r.x - grow, r.y - grow, r.w + 2.0 * grow, r.h + 2.0 * grow), m.radius(Radius::Md), m.line(Line::Thick), cx.colors().accent);
            }
        }
        canvas.finish_frame();
        canvas.set_type(Default::default());
        canvas.set_icon_weight(1.0);
    }

    /// Draw the frame as a display list (what a browser or client gets) and keep it for hit testing.
    /// Switch the skin (the Look) live: the app keeps its state and the next frame is drawn with the new one. The person's choice per
    /// account is kept by the core (`look_registry`), not here.
    pub fn set_look(&mut self, look: Look) {
        self.look = look;
    }

    /// The person's type choices changed (Settings): the next frame uses them.
    pub fn set_type_style(&mut self, t: TypeStyle) {
        self.type_style = t;
    }

    pub fn record(&mut self) -> DisplayList {
        let mut c = ListCanvas::new(self.pane.w, self.pane.h);
        self.draw(&mut c);
        let list = c.finish();
        self.last = Some(list.clone());
        self.refresh_hover();
        list
    }

    /// The new frame may have put another control under a pointer that did not move (a list scrolled, a row appeared).
    fn refresh_hover(&mut self) {
        if let Some((x, y)) = self.hover.at {
            let over = self.action_at(x, y);
            self.set_hover_action(over);
        }
    }

    /// Remember a frame drawn some other way (the raster path records the same hits) for tap resolution.
    pub fn set_last(&mut self, list: DisplayList) {
        self.last = Some(list);
        self.refresh_hover();
    }
}

/// F-SDK-7495: the second keyboard-walk key: Ctrl+Tab or F6, Shift with either walks backwards. `Some(back)` when `k` with `m` is one.
pub fn second_walk_key(k: UiKey, m: Mods) -> Option<bool> {
    match k {
        UiKey::F(6) if !m.ctrl && !m.alt => Some(m.shift),
        UiKey::Tab if m.ctrl && !m.alt => Some(m.shift),
        _ => None,
    }
}
