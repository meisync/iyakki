//! Touch conformance for any SDK app (F-SDK-440): push real finger events through the real path (`Host::pointer` -> the recogniser -> `UiEvent::Gesture`
//! and `UiEvent::Action` -> the app) at the centre of every hit region of the first frame, and check what a person with a finger would see: the region's
//! action arrives, only that one, nothing panics, the frame still draws, and a control a finger presses is big enough.
//!
//! `app-check` and the app crates call [`assert_touchable`] with a function that makes a fresh app over its fake ports:
//!
//! ```ignore
//! #[test]
//! fn every_control_answers_a_finger() {
//!     iyakki_ui_sdk::touchcheck::assert_touchable(&|| RadioApp::new(Box::new(MemRadio::new())));
//! }
//! ```
//!
//! Each region is tapped on its own fresh app (a tap may open a page or a dialog), at the five sizes of the widget tests and text 1x and 3x, always
//! with touch metrics: a finger never needs a hover, a key or a mouse to reach a control.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Role};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, DockStatus, MemDock, MemWallpaper};
use crate::event::{Phase, Pointer, UiEvent};
use crate::host::Host;
use crate::list::Op;
use crate::look::Look;
use crate::refresh::Refresh;
use crate::size::Metrics;

/// Width and height of the five sizes every app is tapped at (a phone, a tall phone, a small window, a desktop pane, a large screen). All of them with
/// touch metrics: a touch laptop has a desktop pane.
pub const SIZES: [(f32, f32); 5] = [(320.0, 480.0), (360.0, 740.0), (800.0, 480.0), (1280.0, 720.0), (1600.0, 900.0)];
/// The text size factors the check runs at.
pub const SCALES: [f32; 2] = [1.0, 3.0];

/// What one run found when nothing was wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TouchReport {
    /// Hit regions of the first frame.
    pub regions: usize,
    /// Regions tapped at the centre, whose action arrived.
    pub tapped: usize,
    /// Regions whose centre another region covers (the tap goes to the one on top, which is tapped on its own).
    pub shadowed: usize,
    /// Regions whose centre is cut away by a clip or lies outside the pane (content scrolled out of view): a finger cannot reach it there.
    pub clipped: usize,
    /// Taps after which the app asked to leave.
    pub back: usize,
}

/// The app with a log of the actions it was given.
struct Spy<A> {
    inner: A,
    log: Rc<RefCell<Vec<u32>>>,
}

impl<A: UiApp> UiApp for Spy<A> {
    fn id(&self) -> &'static str {
        self.inner.id()
    }
    fn title(&self) -> String {
        self.inner.title()
    }
    fn dock_status(&self) -> Option<DockStatus> {
        self.inner.dock_status()
    }
    fn wants_keyboard(&self) -> bool {
        self.inner.wants_keyboard()
    }
    fn open_item(&mut self, item: &str) {
        self.inner.open_item(item)
    }
    fn hint(&self) -> String {
        self.inner.hint()
    }
    fn help(&self) -> Vec<String> {
        self.inner.help()
    }
    fn take_request(&mut self) -> Option<(String, String)> {
        self.inner.take_request()
    }
    fn wants_hover(&self) -> bool {
        self.inner.wants_hover()
    }
    fn wants_all_keys(&self) -> bool {
        self.inner.wants_all_keys()
    }
    fn wants_walk_keys(&self) -> bool {
        self.inner.wants_walk_keys()
    }
    fn refresh_plan(&self) -> Vec<Refresh> {
        self.inner.refresh_plan()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Action(a) = ev {
            self.log.borrow_mut().push(*a);
        }
        self.inner.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.inner.view(canvas, cx)
    }
}

fn host_of<A: UiApp>(make: &dyn Fn() -> A, w: f32, h: f32, text_scale: f32) -> (Host<Spy<A>>, Rc<RefCell<Vec<u32>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut host = Host::new(Spy { inner: make(), log: log.clone() }, Look::default(), Arrangement::single(w as u32, h as u32), Box::new(MemDock::default()), Box::new(MemWallpaper::default()));
    host.touch = true;
    host.text_scale = text_scale;
    host.resize(w, h);
    // the first heartbeat: the app reads its ports
    host.tick(1);
    (host, log)
}

fn finger(host: &mut Host<impl UiApp>, phase: Phase, x: f32, y: f32, t_ms: u64) -> Flow {
    host.pointer(Pointer { id: 1, x, y, phase, t_ms })
}

/// Tap the centre of every hit region of the first frame at one size and text scale. `make` builds a fresh app (over fresh fake ports) each time it is
/// called. Returns what was found, or every problem as a line.
pub fn tap_every_region<A: UiApp>(make: &dyn Fn() -> A, w: f32, h: f32, text_scale: f32) -> Result<TouchReport, Vec<String>> {
    let (mut first, _) = host_of(make, w, h, text_scale);
    let frame = first.record();
    let regions: Vec<_> = frame.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { Some((*r, hit.clone())) } else { None }).collect();
    let m = Metrics::new(w, h, 1.0, text_scale, true);
    let mut rep = TouchReport { regions: regions.len(), ..TouchReport::default() };
    let mut bad = Vec::new();
    let at = format!("at {w}x{h}, text {text_scale}x");
    for (r, hit) in regions {
        let name = format!("{:?} (action {})", hit.name, hit.action);
        if r.w <= 0.0 || r.h <= 0.0 {
            if matches!(hit.role, Role::Text | Role::Image) {
                // a label for a screen reader that has no room at this size (the zoom label of EDIT and CLI): nothing a finger presses
                rep.clipped += 1;
                continue;
            }
            bad.push(format!("{name} has no area {at}: a finger cannot press it"));
            continue;
        }
        if matches!(hit.role, Role::Button | Role::Tab | Role::Field | Role::ListItem | Role::Link) && r.h < m.min_target() - 0.5 {
            bad.push(format!("{name} is only {} high {at}: a finger needs {}", r.h, m.min_target()));
        }
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if x < 0.0 || y < 0.0 || x > w || y > h {
            rep.clipped += 1;
            continue;
        }
        let Some(top) = frame.hit_test(x, y) else {
            rep.clipped += 1;
            continue;
        };
        if top.action != hit.action || top.name != hit.name {
            rep.shadowed += 1;
            continue;
        }
        let run = catch_unwind(AssertUnwindSafe(|| {
            let (mut host, log) = host_of(make, w, h, text_scale);
            let f = host.record();
            if f.hit_test(x, y).map(|t| t.action) != Some(hit.action) {
                return Err(format!("{name} is not under its own centre in a fresh frame {at}"));
            }
            finger(&mut host, Phase::Down, x, y, 1000);
            let flow = finger(&mut host, Phase::Up, x, y, 1080);
            let got = log.borrow().clone();
            if got != vec![hit.action] {
                return Err(format!("{name}: a tap at its centre gave the actions {got:?}, wanted only [{}] {at}", hit.action));
            }
            if flow == Flow::Back {
                return Ok(true);
            }
            if host.record().ops.is_empty() {
                return Err(format!("{name}: the frame is empty after the tap {at}"));
            }
            Ok(false)
        }));
        match run {
            Ok(Ok(back)) => {
                rep.tapped += 1;
                rep.back += usize::from(back);
            }
            Ok(Err(e)) => bad.push(e),
            Err(_) => bad.push(format!("{name}: the app panicked on a tap at its centre {at}")),
        }
    }
    if bad.is_empty() {
        Ok(rep)
    } else {
        Err(bad)
    }
}

/// Run [`tap_every_region`] at every size and both text scales; panics with the numbered list of problems (WHAT and FIX, the form `app-check` prints)
/// and returns the number of taps made otherwise. The app must draw at least one hit region at every size.
pub fn assert_touchable<A: UiApp>(make: &dyn Fn() -> A) -> usize {
    let mut all = Vec::new();
    let mut taps = 0;
    for (w, h) in SIZES {
        for s in SCALES {
            match tap_every_region(make, w, h, s) {
                Ok(r) => {
                    if r.regions == 0 {
                        all.push(format!("no control has a hit region at {w}x{h}, text {s}x"));
                    }
                    taps += r.tapped;
                }
                Err(e) => all.extend(e),
            }
        }
    }
    if !all.is_empty() {
        let list: Vec<String> = all.iter().enumerate().map(|(i, p)| format!("{}. {p}", i + 1)).collect();
        panic!("WHAT: a finger cannot use every control:\n{}\nFIX: give each control a hit region of its own (`c.hit`) at least the smallest target high, handle `UiEvent::Action` for it, and do not panic on a tap", list.join("\n"));
    }
    taps
}
