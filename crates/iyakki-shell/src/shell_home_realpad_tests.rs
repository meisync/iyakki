//! KI-4810 (owner, real HP Pavilion 16 trackpad, 2026-12-06, third report): "FIRST sweep works, then to make the second sweep work I have to
//! either move the mouse or click and then sweep". The earlier tests fed the pad's state machine by hand with a clock of their own and
//! never ran the scroll engine's clock, so the momentum after a sweep and what it does to the shell were never seen.
//!
//! This is a model of the REAL path, with one clock in milliseconds for all of it:
//! * a fake KERNEL (`KernelPad`): what hid-multitouch and the input core write to the event node for a list of contacts: a slot event
//!   only when the slot changes, a position only when it differs from the slot's last one (also across two contacts), tracking ids,
//!   `BTN_TOUCH`, `BTN_TOOL_*`, the single-touch `ABS_X/Y` copy, `MSC_TIMESTAMP`, `SYN_REPORT`;
//! * the INPUT THREAD's pass (`World::input_pass`): every event through `InputState::feed_pad_at`, then the scroll engine's steps
//!   (`scroll_tick_at`), each pass at least every 10 ms, everything sent over the channel;
//! * the MAIN LOOP (`World::main_step`): takes the channel empty through `Shell::handle`, the heartbeat every 33 ms, a picture when the
//!   shell is stale or its redraw time is over; a picture takes `render_ms` during which the channel fills.
//!
//! Only pad frames are sent between the two sweeps: no pointer event, no click.

use super::home_impl::set_slide_clock;
use super::tests::*;
use super::*;
use crate::input::{InputState, Raw, EV_ABS, EV_KEY, EV_REL, EV_SYN};
use crate::touchpad::PadRange;
use std::collections::VecDeque;

/// A precision touchpad of a laptop as hid-multitouch describes it (no contact size).
const PAD: PadRange = PadRange { x_min: 0, x_max: 1300, y_min: 0, y_max: 850, major_max: 0 };

const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_X: u16 = 0x35;
const ABS_MT_Y: u16 = 0x36;
const ABS_MT_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;
const BTN_TOOL: [u16; 5] = [0x145, 0x14d, 0x14e, 0x14f, 0x148];
const EV_MSC: u16 = 4;
const MSC_TIMESTAMP: u16 = 5;

#[derive(Clone, Copy)]
struct KSlot {
    id: i32,
    x: i32,
    y: i32,
}

/// The kernel's side of a multi-touch pad: contacts in, the events of one report out.
struct KernelPad {
    slots: [KSlot; 5],
    /// The slot the last slot event named.
    slot_sent: i32,
    next_id: i32,
    touch: bool,
    tool: Option<usize>,
    abs: (i32, i32),
    stamp: i32,
}

impl KernelPad {
    fn new() -> KernelPad {
        KernelPad { slots: [KSlot { id: -1, x: 0, y: 0 }; 5], slot_sent: 0, next_id: 40, touch: false, tool: None, abs: (0, 0), stamp: 0 }
    }

    /// One report: `contacts` are (slot, x, y); a slot that held a contact and is not named lifts.
    fn report(&mut self, contacts: &[(usize, i32, i32)]) -> Vec<Raw> {
        let mut ev: Vec<(u16, u16, i32)> = Vec::new();
        for s in 0..5 {
            let named = contacts.iter().find(|c| c.0 == s);
            let mut out: Vec<(u16, u16, i32)> = Vec::new();
            match named {
                Some(&(_, x, y)) => {
                    if self.slots[s].id < 0 {
                        self.slots[s].id = self.next_id;
                        self.next_id += 1;
                        out.push((EV_ABS, ABS_MT_ID, self.slots[s].id));
                    }
                    // the input core drops a value that equals the slot's last one, also when that was another contact's
                    if self.slots[s].x != x {
                        self.slots[s].x = x;
                        out.push((EV_ABS, ABS_MT_X, x));
                    }
                    if self.slots[s].y != y {
                        self.slots[s].y = y;
                        out.push((EV_ABS, ABS_MT_Y, y));
                    }
                }
                None if self.slots[s].id >= 0 => {
                    self.slots[s].id = -1;
                    out.push((EV_ABS, ABS_MT_ID, -1));
                }
                None => {}
            }
            if !out.is_empty() {
                if self.slot_sent != s as i32 {
                    self.slot_sent = s as i32;
                    ev.push((EV_ABS, ABS_MT_SLOT, s as i32));
                }
                ev.extend(out);
            }
        }
        // the pointer emulation of the kernel: touch, the finger-count tool and the oldest contact's place
        let down: Vec<usize> = (0..5).filter(|s| self.slots[*s].id >= 0).collect();
        if self.touch != !down.is_empty() {
            self.touch = !down.is_empty();
            ev.push((EV_KEY, BTN_TOUCH, self.touch as i32));
        }
        let tool = down.len().checked_sub(1).map(|n| n.min(4));
        if tool != self.tool {
            if let Some(t) = self.tool {
                ev.push((EV_KEY, BTN_TOOL[t], 0));
            }
            if let Some(t) = tool {
                ev.push((EV_KEY, BTN_TOOL[t], 1));
            }
            self.tool = tool;
        }
        if let Some(s) = down.iter().min_by_key(|s| self.slots[**s].id) {
            let at = (self.slots[*s].x, self.slots[*s].y);
            if at.0 != self.abs.0 {
                ev.push((EV_ABS, ABS_X, at.0));
            }
            if at.1 != self.abs.1 {
                ev.push((EV_ABS, ABS_Y, at.1));
            }
            self.abs = at;
        }
        if ev.is_empty() {
            return Vec::new(); // nothing changed: the kernel writes no report
        }
        self.stamp += 7000;
        ev.push((EV_MSC, MSC_TIMESTAMP, self.stamp));
        ev.push((EV_SYN, 0, 0));
        ev.into_iter().map(|(typ, code, value)| Raw { typ, code, value }).collect()
    }
}

/// One sweep of a hand.
#[derive(Clone, Copy, Debug)]
struct Sweep {
    /// The fingers move right (the previous group) or left (the next).
    right: bool,
    /// Contacts the pad reports for the three fingers (3, or 2 when it does not count one).
    contacts: usize,
    /// Milliseconds between reports and how many reports the stroke takes.
    frame_ms: u64,
    frames: i32,
    /// Share of the pad's width the stroke travels, in percent.
    travel_pct: i32,
    /// Reports between one finger's landing and the next one's, and the same for the lift (0: together). The hand moves the whole time.
    land_gap: i32,
    lift_gap: i32,
}

impl Sweep {
    const FAST: Sweep = Sweep { right: false, contacts: 3, frame_ms: 7, frames: 16, travel_pct: 45, land_gap: 0, lift_gap: 0 };
    const SLOW: Sweep = Sweep { right: false, contacts: 3, frame_ms: 8, frames: 60, travel_pct: 45, land_gap: 0, lift_gap: 0 };
}

struct World {
    sh: Shell,
    g: Gfx,
    st: InputState,
    k: KernelPad,
    /// The channel between the input thread and the main loop.
    chan: VecDeque<Event>,
    now: u64,
    last_poll: u64,
    last_tick: u64,
    last_render: u64,
    /// The main loop is drawing until then.
    busy_until: u64,
    render_ms: u64,
    /// The small steps the pad's mouse-like node sends beside the touch frames (0: none), and which way the next one goes.
    jitter: bool,
    jit: i32,
    /// Sweeps the pad sent and pictures drawn, for the failure text.
    swipes: Vec<bool>,
    pictures: u32,
    /// Lands the hand a few units elsewhere each time, as a person does.
    lands: i32,
}

impl World {
    fn new(render_ms: u64, jitter: bool) -> World {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let (mut sh, _) = shell_with_users(&format!("realpad{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let mut g = Gfx::new(800, 500);
        login(&mut sh, "alice", "alicepass1");
        set_slide_clock(Some(1000));
        sh.render(&mut g);
        World { sh, g, st: InputState::new(800, 500), k: KernelPad::new(), chan: VecDeque::new(), now: 1000, last_poll: 1000, last_tick: 1000, last_render: 1000, busy_until: 0, render_ms: render_ms.max(8), jitter, jit: 1, swipes: Vec::new(), pictures: 0, lands: 0 }
    }

    /// The input thread's pass over what the devices said (`backend.rs` and `backend_kms.rs`: every event of the pad through
    /// `feed_pad`, then the scroll steps that are due), each result sent over the channel.
    fn input_pass(&mut self, raws: &[Raw]) {
        self.last_poll = self.now;
        for r in raws {
            for ev in self.st.feed_pad_at(*r, &PAD, self.now) {
                if let Event::Swipe { back, .. } = ev {
                    self.swipes.push(back);
                }
                self.chan.push_back(ev);
            }
        }
        if self.jitter && !raws.is_empty() {
            // the mouse-like node of the same pad: a relative step now and then, through the pointer path
            self.jit = -self.jit;
            for (code, value) in [(0u16, self.jit), (0, 0)] {
                let raw = if value == 0 { Raw { typ: EV_SYN, code: 0, value: 0 } } else { Raw { typ: EV_REL, code, value } };
                for ev in self.st.feed(raw, None) {
                    self.chan.push_back(ev);
                }
            }
        }
        for ev in self.st.scroll_tick_at(self.now) {
            self.chan.push_back(ev);
        }
    }

    /// One turn of the main loop (`backend.rs`): the channel, the heartbeat, a picture when one is due.
    fn main_step(&mut self) {
        if self.now < self.busy_until {
            return; // still drawing the last picture: the channel fills meanwhile
        }
        set_slide_clock(Some(self.now));
        let mut dirty = false;
        while let Some(ev) = self.chan.pop_front() {
            self.sh.handle(&ev);
            dirty |= self.sh.take_stale();
        }
        if self.now - self.last_tick >= 33 {
            self.last_tick = self.now;
            self.sh.handle(&Event::Tick);
            dirty |= self.sh.take_stale();
        } else if self.sh.fast_poll() {
            dirty |= self.sh.poll_live();
        }
        let timed = self.now - self.last_render >= self.sh.redraw_interval_ms();
        if dirty || timed {
            self.sh.render(&mut self.g);
            self.pictures += 1;
            self.last_render = self.now;
            self.busy_until = self.now + self.render_ms;
        }
    }

    /// The clock runs to `t`: the input thread polls at least every 10 ms, the main loop turns.
    fn run_to(&mut self, t: u64) {
        while self.now < t {
            self.now += 1;
            if self.now - self.last_poll >= 10 {
                self.input_pass(&[]);
            }
            self.main_step();
        }
    }

    fn pause(&mut self, ms: u64) {
        self.run_to(self.now + ms);
    }

    /// The pad reports `contacts` now.
    fn report(&mut self, contacts: &[(usize, i32, i32)]) {
        let raws = self.k.report(contacts);
        self.input_pass(&raws);
        self.main_step();
    }

    /// A whole sweep: the fingers land (one after the other with `land_gap`), travel, and lift (with `lift_gap`), moving all the time.
    fn sweep(&mut self, s: Sweep) {
        self.lands += 1;
        let w = PAD.x_max - PAD.x_min;
        let travel = w * s.travel_pct / 100 * if s.right { 1 } else { -1 };
        // start where the stroke has room, a little elsewhere each time
        let x0 = if s.right { 150 } else { 750 } + 7 * self.lands;
        let y0 = 380 + 5 * self.lands;
        let n = s.contacts as i32;
        let end = s.frames + s.lift_gap * (n - 1);
        for f in 0..=end + 1 {
            self.run_to(self.now + s.frame_ms);
            let moved = travel * f.min(end) / s.frames;
            // the arc of a hand: a few units down in the middle of the stroke
            let arc = 12 * (f.min(s.frames) * (s.frames - f.min(s.frames))) / (s.frames * s.frames / 4).max(1);
            let c: Vec<(usize, i32, i32)> = (0..n).filter(|i| f >= i * s.land_gap && f < s.frames + 1 + i * s.lift_gap).map(|i| (i as usize, x0 + 130 * i + moved, y0 + 9 * i + arc)).collect();
            self.report(&c);
        }
        self.report(&[]);
    }
}

/// What a run of two sweeps did, or the first thing that went wrong.
fn two_sweeps(name: &str, setting: u8, render_ms: u64, jitter: bool, first: Sweep, pause_ms: u64, second: Sweep) -> Result<(), String> {
    crate::input::home_swipe_for_this_thread(Some((true, setting)));
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    let mut w = World::new(render_ms, jitter);
    let pages = w.sh.home_pages();
    let step = |right: bool| if right { -1i32 } else { 1 };
    // start on a page with room for both sweeps
    let start = match (first.right, second.right) {
        (false, false) => 0,
        (true, true) => pages - 1,
        (false, true) => 0,
        (true, false) => pages - 1,
    };
    w.sh.show_page(start);
    w.pause(400);
    let mut res = Ok(());
    let p0 = w.sh.home_page() as i32;
    let mut check = |w: &World, want: i32, when: &str| {
        let got = w.sh.home_page() as i32;
        if got != want && res.is_ok() {
            res = Err(format!("{name}: {when}: page {got}, expected {want} (started on {p0} of {pages}; the pad sent sweeps {:?}; {} pictures)", w.swipes, w.pictures));
        }
    };
    if pages < 3 || p0 != start as i32 {
        return Err(format!("{name}: the test Home has {pages} pages and shows {p0}, wanted {start}"));
    }
    w.sweep(first);
    w.pause(120); // the main loop may still be drawing: the sweep waits in the channel for at most one picture
    check(&w, p0 + step(first.right), "right after the first sweep");
    w.pause(pause_ms);
    check(&w, p0 + step(first.right), "after the pause (the first sweep is one page, not two)");
    w.sweep(second);
    w.pause(120);
    check(&w, p0 + step(first.right) + step(second.right), "after the SECOND sweep (no pointer event since the first)");
    w.pause(2500);
    check(&w, p0 + step(first.right) + step(second.right), "2.5 s later (the second sweep is one page, not two)");
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
    crate::input::home_swipe_for_this_thread(None);
    res
}

fn run_all(cases: Vec<(String, Result<(), String>)>) {
    let failed: Vec<String> = cases.iter().filter_map(|(_, r)| r.clone().err()).collect();
    assert!(failed.is_empty(), "{} of {} variants fail:\n{}", failed.len(), cases.len(), failed.join("\n"));
}

/// The fake kernel itself: a slot event only when the slot changes, a position only when it changes, a lift as tracking id -1.
#[test]
fn the_fake_kernel_writes_what_the_input_core_writes() {
    let mut k = KernelPad::new();
    let codes = |v: &[Raw]| v.iter().map(|r| (r.typ, r.code, r.value)).collect::<Vec<_>>();
    let a = codes(&k.report(&[(0, 100, 200)]));
    assert_eq!(a, vec![(EV_ABS, ABS_MT_ID, 40), (EV_ABS, ABS_MT_X, 100), (EV_ABS, ABS_MT_Y, 200), (EV_KEY, BTN_TOUCH, 1), (EV_KEY, BTN_TOOL[0], 1), (EV_ABS, ABS_X, 100), (EV_ABS, ABS_Y, 200), (EV_MSC, MSC_TIMESTAMP, 7000), (EV_SYN, 0, 0)]);
    assert!(k.report(&[(0, 100, 200)]).is_empty(), "nothing moved: no report");
    let b = codes(&k.report(&[(0, 100, 200), (1, 300, 200)]));
    assert_eq!(&b[..4], &[(EV_ABS, ABS_MT_SLOT, 1), (EV_ABS, ABS_MT_ID, 41), (EV_ABS, ABS_MT_X, 300), (EV_ABS, ABS_MT_Y, 200)]);
    assert!(b.contains(&(EV_KEY, BTN_TOOL[0], 0)) && b.contains(&(EV_KEY, BTN_TOOL[1], 1)));
    let c = codes(&k.report(&[]));
    assert_eq!(&c[..4], &[(EV_ABS, ABS_MT_SLOT, 0), (EV_ABS, ABS_MT_ID, -1), (EV_ABS, ABS_MT_SLOT, 1), (EV_ABS, ABS_MT_ID, -1)]);
    assert!(c.contains(&(EV_KEY, BTN_TOUCH, 0)));
    // a new contact in slot 0 at the same x as the last one there: the x is not written again
    let d = codes(&k.report(&[(0, 100, 250)]));
    assert_eq!(&d[..3], &[(EV_ABS, ABS_MT_SLOT, 0), (EV_ABS, ABS_MT_ID, 42), (EV_ABS, ABS_MT_Y, 250)]);
}

/// Three contacts counted, landing and lifting together: every direction, speed and pause.
#[test]
fn two_three_finger_sweeps_with_a_lift_between_and_no_pointer_event_each_turn_one_page() {
    let mut cases = Vec::new();
    for (dirs, a, b) in [("left then left", false, false), ("right then right", true, true), ("left then right", false, true), ("right then left", true, false)] {
        for (speed, base) in [("fast", Sweep::FAST), ("slow", Sweep::SLOW)] {
            for pause in [300u64, 1200, 3000] {
                let name = format!("3 fingers, {dirs}, {speed}, pause {pause} ms");
                let r = two_sweeps(&name, 3, 16, false, Sweep { right: a, ..base }, pause, Sweep { right: b, ..base });
                cases.push((name, r));
            }
        }
    }
    run_all(cases);
}

/// The same with a slow picture (45 ms a frame, the channel fills while the shell draws) and with the pad's mouse-like node sending small steps.
#[test]
fn slow_pictures_and_a_jittering_mouse_node_do_not_lose_the_second_sweep() {
    let mut cases = Vec::new();
    for (render, jitter) in [(45u64, false), (16, true), (90, true)] {
        for pause in [300u64, 1200] {
            let name = format!("3 fingers, left then left, fast, pause {pause} ms, picture {render} ms, jitter {jitter}");
            let r = two_sweeps(&name, 3, render, jitter, Sweep::FAST, pause, Sweep::FAST);
            cases.push((name, r));
        }
    }
    run_all(cases);
}

/// Real fingers do not land or lift together: one after the other, with the hand moving all the time.
#[test]
fn fingers_that_land_and_lift_one_after_the_other_still_turn_one_page_per_sweep() {
    let mut cases = Vec::new();
    for (land, lift) in [(1, 0), (0, 1), (0, 3), (2, 2), (4, 0), (8, 3)] {
        for pause in [300u64, 1200] {
            for right in [false, true] {
                let name = format!("3 fingers, {} twice, fast, landing gap {land}, lift gap {lift}, pause {pause} ms", if right { "right" } else { "left" });
                let s = Sweep { right, land_gap: land, lift_gap: lift, ..Sweep::FAST };
                let r = two_sweeps(&name, 3, 16, false, s, pause, s);
                cases.push((name, r));
            }
        }
    }
    run_all(cases);
}

/// The pad counts only two of the fingers (or the person sweeps with two): on Home the sideways two-finger scroll turns the group, and a
/// second sweep after a lift is a NEW gesture, however soon it follows and whatever momentum the first one left.
#[test]
fn a_sweep_the_pad_counts_as_two_fingers_turns_again_after_a_lift_without_a_pointer_event() {
    let mut cases = Vec::new();
    for (dirs, a, b) in [("left then left", false, false), ("right then right", true, true), ("left then right", false, true)] {
        for (speed, base) in [("fast", Sweep::FAST), ("slow", Sweep::SLOW)] {
            for pause in [300u64, 800, 1500, 3000] {
                let name = format!("2 contacts (setting: 3 fingers), {dirs}, {speed}, pause {pause} ms");
                let r = two_sweeps(&name, 3, 16, false, Sweep { right: a, contacts: 2, ..base }, pause, Sweep { right: b, contacts: 2, ..base });
                cases.push((name, r));
            }
        }
    }
    run_all(cases);
}

/// Two fingers chosen in Settings: the pad's own sweep and the sideways scroll run side by side and still turn one page per sweep.
#[test]
fn two_finger_sweeps_when_two_are_chosen_each_turn_one_page() {
    let mut cases = Vec::new();
    for (dirs, a, b) in [("left then left", false, false), ("left then right", false, true)] {
        for pause in [300u64, 1200, 3000] {
            let name = format!("2 fingers chosen, {dirs}, fast, pause {pause} ms");
            let r = two_sweeps(&name, 2, 16, false, Sweep { right: a, contacts: 2, ..Sweep::FAST }, pause, Sweep { right: b, contacts: 2, ..Sweep::FAST });
            cases.push((name, r));
        }
    }
    run_all(cases);
}

/// The sweep trace (`iyakki dev pad trace`): every decision of the pad and the shell's answer to it, in plain words.
#[test]
fn the_trace_says_what_each_sweep_did_and_why_one_was_ignored() {
    crate::input::home_swipe_for_this_thread(Some((true, 3)));
    crate::padtrace::with(|r| r.clear());
    let mut w = World::new(16, false);
    w.sh.show_page(0);
    w.pause(400);
    let lines = || crate::padtrace::with(|r| r.decisions()).iter().map(crate::padtrace::line).collect::<Vec<_>>();
    // three fingers left: the next group
    w.sweep(Sweep::FAST);
    w.pause(400);
    let l = lines();
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].contains(" 3 fingers left, ") && l[0].contains("% of the pad: turned the page (idle -> settling -> swiping)"), "{l:?}");
    // three fingers right twice: back to the first page, then there is no group further that way
    w.sweep(Sweep { right: true, ..Sweep::FAST });
    w.pause(400);
    w.sweep(Sweep { right: true, ..Sweep::FAST });
    w.pause(400);
    let l = lines();
    assert!(l[1].contains("3 fingers right") && l[1].contains("turned the page"), "{l:?}");
    assert!(l[2].contains("3 fingers right") && l[2].contains("ignored: there is no group further that way (page 1 of "), "{l:?}");
    // a short stroke: the pad itself says why it sent nothing
    w.sweep(Sweep { travel_pct: 10, ..Sweep::FAST });
    w.pause(400);
    let l = lines();
    assert!(l[3].contains("3 fingers left, ") && l[3].contains("ignored: too short: ") && l[3].ends_with("-> idle)"), "{l:?}");
    // only two contacts counted: the sideways scroll turns the group, and the pad's line says how many fingers it counted
    w.sweep(Sweep { contacts: 2, ..Sweep::FAST });
    w.pause(400);
    let l = lines();
    assert!(l.iter().any(|x| x.contains("sideways scroll left: turned the page")), "{l:?}");
    assert!(l.iter().any(|x| x.contains("2 fingers left") && x.contains("the pad counted 2 finger(s) at most, never the 3 a sweep is set to")), "{l:?}");
    // an open menu refuses, and the reason names it
    w.sh.help = true;
    w.sweep(Sweep { right: true, ..Sweep::FAST });
    w.pause(400);
    let l = lines();
    assert!(l.last().unwrap().contains("ignored: the help card is open"), "{l:?}");
    // no line holds a coordinate: counts, percents and words only
    assert!(l.iter().all(|x| !x.contains("x=") && !x.contains("y=")), "{l:?}");
    set_slide_clock(None);
    crate::input::home_swipe_for_this_thread(None);
}
