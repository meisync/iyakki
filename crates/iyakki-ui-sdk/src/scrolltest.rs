//! The one shared scroll harness (F-SDK-870): every app's test walks each scrollable list or pane of the app with the wheel, a trackpad's steps,
//! a finger's drag and the keyboard, through the real `Host` (pointer, recogniser, gesture, event), and checks what a person sees.
//!
//! A region is a [`Probe`]: a name for the failure message, the area it is drawn in, and a point inside it where the pointer rests (the
//! wheel goes to the region under the pointer). [`check`] drives it and returns what it found or the first sentence that is wrong:
//!
//! 1. `Wheel(0)` and a wheel past the top change nothing;
//! 2. one wheel step towards the end moves what is shown in the area, and one step back returns to the first frame;
//! 3. a trackpad's steps (a stream of single steps with empty ones between, which is what the shell makes of a smooth delta) end where one
//!    event of the same size ends;
//! 4. the wheel reaches the end, and a big step back returns to the first frame (nothing is lost, nothing runs on for ever);
//! 5. a finger's drag moves the area and a drag back returns to the first frame, for an app that says `wants_touch` (any other app is given the
//!    finger as wheel steps by the shell, so the wheel checks stand for it: `Summary::touch` says which);
//! 6. with `keys`, the keyboard moves what is shown: the arrow key, else Page Down (which an app gets only when it says `wants_all_keys`).
//!
//! What is shown is read from the recorded frame: the texts and the named hit regions whose place is inside the area, so the check does not
//! depend on fonts or colours, and a region that changed only a thumb or a highlight does not count as scrolled.
//! [`check_isolated`] checks the other half of "the wheel goes to the region under the pointer": scrolling one region leaves another still.

use crate::app::UiApp;
use crate::event::{Mods, Phase, Pointer, UiEvent, UiKey};
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, Op};

/// The most wheel steps the end of a region is looked for.
const END_STEPS: usize = 4000;
/// A finger's drag is made of this many moves, this far apart in time (slow enough for no swipe).
const DRAG_MOVES: u32 = 10;
const DRAG_MS: u64 = 60;
/// The keys tried before the keyboard is said not to scroll.
const KEY_TRIES: usize = 60;
/// How far the finger goes up for the first drag, in tenths of the area's height, and how far back down (tens of areas: certainly the top).
const DRAG_UP_TENTHS: f32 = 5.0;
const TENTH: f32 = 10.0;
const DRAG_BACK_AREAS: f32 = 6.0;
/// The steps of the trackpad stream.
const STREAM: i32 = 4;
/// Where the pointer rests on a page: the shares of its height and of its width tried, in order, for a place with no control.
const REST_Y: [f32; 7] = [0.92, 0.85, 0.75, 0.6, 0.45, 0.3, 0.15];
const REST_X: [f32; 3] = [0.5, 0.25, 0.75];

/// One scrollable region of an app.
#[derive(Clone, Debug)]
pub struct Probe {
    pub label: String,
    /// Where the region is drawn (what is shown there is what is compared).
    pub area: Rect,
    /// Where the pointer rests while the region is driven (the middle of the area unless set).
    pub at: (f32, f32),
    /// Also drive it with the arrow keys.
    pub keys: bool,
    /// The region starts at its newest end (a chat transcript, a terminal): towards older content is "on", and the first frame is the end.
    pub from_end: bool,
}

impl Probe {
    pub fn new(label: &str, area: Rect) -> Probe {
        Probe { label: label.to_string(), area, at: (area.x + area.w / 2.0, area.y + area.h / 2.0), keys: false, from_end: false }
    }

    /// The pointer rests at a place of the area other than its middle (over a row, clear of a button).
    pub fn at(mut self, x: f32, y: f32) -> Probe {
        self.at = (x, y);
        self
    }

    /// The region shows its newest end first (a transcript or a terminal): the wheel goes on towards older content.
    pub fn from_end(mut self) -> Probe {
        self.from_end = true;
        self
    }

    /// Also check the arrow keys.
    pub fn with_keys(mut self) -> Probe {
        self.keys = true;
        self
    }
}

/// What a region did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Wheel steps from the top to the end.
    pub steps_to_end: usize,
    /// The finger's drag moved the region (the app asked for fingers), or the shell turns the finger into wheel steps (it did not).
    pub touch: Touch,
    pub keys: Keys,
}

/// What the keyboard did (asked for with [`Probe::with_keys`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    Skipped,
    /// The arrow key scrolls (or moves the cursor through the rows, and the rows follow it).
    Arrows,
    /// The arrow key moved nothing the person can see, but Page Down (and Page Up, Home, End) scrolls: a page whose arrows move a selection.
    PageKeysOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Dragged,
    ViaWheel,
}

/// A host around an app at a pane size, for a test that has no host of its own (the dock and wallpaper are the in-memory ones).
pub fn host_for<A: UiApp>(app: A, w: u32, h: u32) -> Host<A> {
    use crate::desktop::{Arrangement, MemDock, MemWallpaper};
    let id = app.id();
    Host::new(app, crate::look::Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[id])), Box::new(MemWallpaper::default()))
}

/// What is shown in an area: its texts and its named hit regions, in drawing order, with their places.
pub fn signature(l: &DisplayList, area: Rect) -> Vec<String> {
    let mut out = Vec::new();
    for o in &l.ops {
        match o {
            Op::Text { x, y, text, .. } | Op::TextEx { x, y, text, .. } | Op::TextC { x, y, text, .. } if area.contains(*x, *y) => {
                out.push(format!("{text}@{:.0},{:.0}", x, y));
            }
            Op::Hit(r, h) if !h.name.is_empty() && area.contains(r.x + r.w / 2.0, r.y + r.h / 2.0) => {
                out.push(format!("[{}|{}]@{:.0},{:.0}", h.name, h.state, r.x, r.y));
            }
            _ => {}
        }
    }
    out
}

/// The place of the named control of a frame (its accessibility node), for an app test that wants a region by something it shows.
pub fn area_of(l: &DisplayList, name: &str) -> Option<Rect> {
    l.a11y().into_iter().find(|n| n.name == name).map(|n| n.rect)
}

/// The place of the rows of a list or a transcript by what they are called: the box around every control of the frame whose name starts with
/// `prefix` (the rows of "Station 00", "Station 01", ... are one region).
pub fn area_of_prefix(l: &DisplayList, prefix: &str) -> Option<Rect> {
    area_where(l, |n| n.name.starts_with(prefix))
}

/// The box around every control of the frame the test picks (for rows that have no common name: by role and by the side of the pane they are on).
pub fn area_where(l: &DisplayList, pick: impl Fn(&crate::list::A11yNode) -> bool) -> Option<Rect> {
    let mut it = l.a11y().into_iter().filter(|n| pick(n)).map(|n| n.rect);
    let first = it.next()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.right(), first.bottom());
    for r in it {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.right());
        y1 = y1.max(r.bottom());
    }
    Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The whole pane as a region when the frame has a scroll bar (a `ScrollArea` page whose content is taller than the pane), else `None`: the
/// page fits, and there is nothing to scroll. Draw the page twice before asking: a page learns its height from its first frame.
pub fn page_probe(l: &DisplayList, label: &str) -> Option<Probe> {
    let bar = l.a11y().into_iter().any(|n| n.name == "Scroll bar");
    // the pointer rests low on the page, on a place with no control (a finger that begins on a slider is the slider's): a list that sits higher up
    // in the page is not under it, so the wheel and the finger are the page's wherever the page is scrolled to
    let spot = REST_Y.iter().flat_map(|y| REST_X.iter().map(move |x| (l.width * x, l.height * y))).find(|(x, y)| l.hit_test(*x, *y).is_none()).unwrap_or((l.width / 2.0, l.height * REST_Y[0]));
    bar.then(|| Probe::new(label, Rect::new(0.0, 0.0, l.width, l.height)).at(spot.0, spot.1).with_keys())
}

fn shown<A: UiApp>(h: &mut Host<A>, p: &Probe) -> Vec<String> {
    let l = h.record();
    signature(&l, p.area)
}

fn rest<A: UiApp>(h: &mut Host<A>, p: &Probe, t: &mut u64) {
    *t += DRAG_MS;
    h.mouse(p.at.0, p.at.1, Phase::Move, *t);
    h.record();
}

/// A finger's drag from `from` to `to` through the pointer path (finger 1), as the recogniser makes gestures of it.
fn finger_drag<A: UiApp>(h: &mut Host<A>, from: (f32, f32), to: (f32, f32), t: &mut u64) {
    let at = |h: &mut Host<A>, x: f32, y: f32, phase: Phase, t: &mut u64| {
        *t += DRAG_MS;
        h.pointer(Pointer { id: 1, x, y, phase, t_ms: *t });
    };
    at(h, from.0, from.1, Phase::Down, t);
    for i in 1..=DRAG_MOVES {
        let f = i as f32 / DRAG_MOVES as f32;
        at(h, from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f, Phase::Move, t);
    }
    at(h, to.0, to.1, Phase::Up, t);
    h.record();
}

/// F-SDK-740 (lane LD): a finger's drags up, one after another, reach the end of the region, and the row named `last` is then on screen.
/// Each drag starts at the pointer's rest place and pulls the content by the amount `check` uses. `Ok(n)`: the frame stopped changing after
/// `n` moving drags. `Err` names the region when the first drag moves nothing (the app does not take fingers), or when `last` is not shown.
/// Only meaningful for an app that says `wants_touch`; the shell turns a finger into wheel steps for any other app.
pub fn finger_to_end<A: UiApp>(h: &mut Host<A>, p: &Probe, last: &str) -> Result<usize, String> {
    let mut t = 9_000_000u64;
    let height = p.area.h.max(TENTH);
    let dir: f32 = if p.from_end { 1.0 } else { -1.0 };
    let pulled = (p.at.0, p.at.1 + dir * height * DRAG_UP_TENTHS / TENTH);
    let mut drags = 0usize;
    loop {
        let before = shown(h, p);
        finger_drag(h, p.at, pulled, &mut t);
        drags += 1;
        if shown(h, p) == before {
            if drags == 1 {
                return Err(format!("{}: a finger's drag does not scroll it", p.label));
            }
            break;
        }
        if drags >= END_STEPS {
            return Err(format!("{}: a finger's drags do not reach the end", p.label));
        }
    }
    let l = h.record();
    // a text entry reads "<text>@<x>,<y>": the row is on screen when the text before its place contains `last` (a long text may be cut short
    // to fit the pane, so `last` can be its start)
    let shown_on_screen = |s: &String| s.rsplit_once('@').is_some_and(|(text, _)| text.contains(last));
    if !signature(&l, p.area).iter().any(shown_on_screen) {
        return Err(format!("{}: the last row \"{last}\" is not on screen after the finger reached the end", p.label));
    }
    Ok(drags - 1)
}

/// Drive one region with every way a person scrolls. `Err` is the first thing that is wrong, in a sentence naming the region.
pub fn check<A: UiApp>(h: &mut Host<A>, p: &Probe) -> Result<Summary, String> {
    let mut t = 1_000_000u64;
    let name = &p.label;
    // a page that scrolls draws its bar from the second frame on (it learns its height from the first)
    h.record();
    // the wheel step that goes on into the content, and the one that goes back
    let on: i32 = if p.from_end { 1 } else { -1 };
    let back = -on;
    h.record();
    rest(h, p, &mut t);
    let top = shown(h, p);
    if top.is_empty() {
        return Err(format!("{name}: nothing is shown in {:?}", p.area));
    }
    // 1. an empty step and a step past the top change nothing
    h.event(&UiEvent::Wheel(0));
    if shown(h, p) != top {
        return Err(format!("{name}: Wheel(0) moved the region"));
    }
    h.event(&UiEvent::Wheel(back * STREAM));
    if shown(h, p) != top {
        return Err(format!("{name}: a wheel step past the start moved the region"));
    }
    // 2. one step on moves it, one step back returns
    h.event(&UiEvent::Wheel(on));
    if shown(h, p) == top {
        return Err(format!("{name}: the wheel does not scroll it (Wheel({on}) at {:?})", p.at));
    }
    h.event(&UiEvent::Wheel(back));
    if shown(h, p) != top {
        return Err(format!("{name}: one wheel step back does not return to the first frame"));
    }
    // 3. a trackpad's stream of single steps and empty steps ends where one event of the same size does
    for _ in 0..STREAM {
        h.event(&UiEvent::Wheel(on));
        h.event(&UiEvent::Wheel(0));
    }
    let streamed = shown(h, p);
    h.event(&UiEvent::Wheel(back * crate::scrollroute::WHEEL_CLAMP));
    if shown(h, p) != top {
        return Err(format!("{name}: a big wheel step back does not return to the first frame"));
    }
    h.event(&UiEvent::Wheel(on * STREAM));
    if shown(h, p) != streamed {
        return Err(format!("{name}: {STREAM} single trackpad steps end elsewhere than one step of {STREAM}"));
    }
    // 4. the wheel reaches the end, and a big step back returns to the first frame
    h.event(&UiEvent::Wheel(back * crate::scrollroute::WHEEL_CLAMP));
    let mut prev = shown(h, p);
    let mut steps_to_end = None;
    for i in 0..END_STEPS {
        h.event(&UiEvent::Wheel(on));
        let now = shown(h, p);
        if now == prev {
            steps_to_end = Some(i);
            break;
        }
        prev = now;
    }
    let Some(steps_to_end) = steps_to_end else { return Err(format!("{name}: the wheel does not reach an end in {END_STEPS} steps")) };
    h.event(&UiEvent::Wheel(back * crate::scrollroute::WHEEL_CLAMP));
    if shown(h, p) != top {
        return Err(format!("{name}: scrolling back from the end does not return to the first frame"));
    }
    // 5. a finger
    let touch = if h.wants_touch() {
        let height = p.area.h.max(TENTH);
        // the content follows the finger: pulling up shows the later part (the older part for a region that starts at its newest end)
        let dir: f32 = if p.from_end { 1.0 } else { -1.0 };
        let pulled = (p.at.0, p.at.1 + dir * height * DRAG_UP_TENTHS / TENTH);
        finger_drag(h, p.at, pulled, &mut t);
        if shown(h, p) == top {
            return Err(format!("{name}: a finger's drag upward does not scroll it"));
        }
        finger_drag(h, p.at, (p.at.0, p.at.1 - dir * height * DRAG_BACK_AREAS), &mut t);
        if shown(h, p) != top {
            return Err(format!("{name}: a finger's drag back down does not return to the first frame"));
        }
        Touch::Dragged
    } else {
        Touch::ViaWheel
    };
    // 6. the keyboard: the arrow key, else Page Down (given only to an app that says `wants_all_keys`)
    let mut keys = Keys::Skipped;
    if p.keys {
        let (arrow, page) = if p.from_end { (UiKey::Up, UiKey::PageUp) } else { (UiKey::Down, UiKey::PageDown) };
        let tries = |h: &mut Host<A>, k: UiKey| {
            for _ in 0..KEY_TRIES {
                h.key(k, Mods::NONE);
                if shown(h, p) != top {
                    return true;
                }
            }
            false
        };
        keys = if tries(h, arrow) {
            Keys::Arrows
        } else if tries(h, page) {
            Keys::PageKeysOnly
        } else {
            return Err(format!("{name}: neither the arrow key nor Page Down scrolls it"));
        };
        h.event(&UiEvent::Wheel(back * crate::scrollroute::WHEEL_CLAMP));
    }
    Ok(Summary { steps_to_end, touch, keys })
}

/// The wheel over `mover` scrolls `mover` and leaves `still` where it was (the wheel goes to the region under the pointer, not to the one
/// that has the keys or the one drawn first).
pub fn check_isolated<A: UiApp>(h: &mut Host<A>, mover: &Probe, still: &Probe) -> Result<(), String> {
    let mut t = 2_000_000u64;
    h.record();
    rest(h, mover, &mut t);
    let (a0, b0) = (shown(h, mover), shown(h, still));
    let (on, back) = if mover.from_end { (1, -crate::scrollroute::WHEEL_CLAMP) } else { (-1, crate::scrollroute::WHEEL_CLAMP) };
    h.event(&UiEvent::Wheel(on));
    if shown(h, mover) == a0 {
        return Err(format!("{}: the wheel over it did not scroll it", mover.label));
    }
    if shown(h, still) != b0 {
        return Err(format!("{}: the wheel over {} also scrolled {}", still.label, mover.label, still.label));
    }
    h.event(&UiEvent::Wheel(back));
    Ok(())
}

/// Check every region and say all that is wrong at once (an app test reads better with the whole list than with the first).
pub fn check_all<A: UiApp>(h: &mut Host<A>, probes: &[Probe]) -> Result<Vec<Summary>, String> {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for p in probes {
        match check(h, p) {
            Ok(s) => ok.push(s),
            Err(e) => bad.push(e),
        }
    }
    if bad.is_empty() {
        Ok(ok)
    } else {
        Err(bad.join("\n"))
    }
}
