//! KI-4071 (owner, real HP trackpad, 2026-12-06): "trackpad sweep works only after click, or after a mouse move second time". The Home sweep is
//! driven here through the whole path a real pad takes: raw multi-touch events -> `InputState::feed_pad_at` -> the shell's `handle` (with
//! the heartbeat and a frame drawn between the pad frames, like the real loop), starting from a Home that has had NO pointer event.

use super::tests::*;
use super::*;
use crate::input::{InputState, Raw, EV_ABS, EV_KEY, EV_SYN};
use crate::touchpad::PadRange;

const PAD: PadRange = PadRange { x_min: -5087, x_max: 8270, y_min: -182, y_max: 6749, major_max: 5000 };

fn choose(on: bool, fingers: u8) {
    crate::input::home_swipe_for_this_thread(Some((on, fingers)));
}

/// A shell on Home, a pad, a clock in ms and a count of pad frames.
struct Rig {
    sh: Shell,
    g: Gfx,
    st: InputState,
    t: u64,
    frames: u64,
    /// The slots that hold a finger (their tracking id is set).
    down: [bool; 5],
    swipes: Vec<bool>,
}

impl Rig {
    fn new() -> Rig {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let (mut sh, _) = shell_with_users(&format!("firstsweep{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let mut g = Gfx::new(1280, 720);
        login(&mut sh, "alice", "alicepass1");
        sh.render(&mut g);
        Rig { sh, g, st: InputState::new(1280, 720), t: 1000, frames: 0, down: [false; 5], swipes: Vec::new() }
    }

    fn send(&mut self, evs: Vec<crate::ui::Event>) {
        for e in evs {
            if let crate::ui::Event::Swipe { back, .. } = e {
                self.swipes.push(back);
            }
            self.sh.handle(&e);
        }
    }

    /// One pad frame `ms` after the last: `fingers` are the contacts (slot, x, y); every other slot lifts. The shell gets its heartbeat
    /// about every 33 ms and a picture is drawn every few frames, as the real loop does.
    fn frame(&mut self, ms: u64, fingers: &[(i32, i32, i32)]) {
        self.t += ms;
        let mut raws = Vec::new();
        for slot in 0..5i32 {
            match fingers.iter().find(|f| f.0 == slot) {
                Some(&(_, x, y)) => {
                    raws.push((0x2f, slot));
                    if !self.down[slot as usize] {
                        raws.push((0x39, 100 + slot + self.frames as i32 * 10));
                        self.down[slot as usize] = true;
                    }
                    raws.extend([(0x35, x), (0x36, y), (0x30, 600)]);
                }
                None if self.down[slot as usize] => {
                    raws.extend([(0x2f, slot), (0x39, -1)]);
                    self.down[slot as usize] = false;
                }
                None => {}
            }
        }
        let mut evs = Vec::new();
        for (c, v) in raws {
            evs.extend(self.st.feed_pad_at(Raw { typ: EV_ABS, code: c, value: v }, &PAD, self.t));
        }
        evs.extend(self.st.feed_pad_at(Raw { typ: EV_SYN, code: 0, value: 0 }, &PAD, self.t));
        self.send(evs);
        self.frames += 1;
        if self.frames % 2 == 0 {
            self.sh.handle(&crate::ui::Event::Tick);
        }
        if self.frames % 4 == 0 {
            self.sh.render(&mut self.g);
        }
    }

    /// `n` fingers land one frame after the other and rest.
    fn land(&mut self, n: i32) {
        for k in 1..=n {
            let f: Vec<(i32, i32, i32)> = (0..k).map(|s| (s, 1000 + 900 * s, 3000)).collect();
            self.frame(16, &f);
        }
        for _ in 0..4 {
            let f: Vec<(i32, i32, i32)> = (0..n).map(|s| (s, 1000 + 900 * s, 3000)).collect();
            self.frame(16, &f);
        }
    }

    /// `n` fingers glide from `from` to `to` (sideways shift) in `steps` frames; they stay down.
    fn glide(&mut self, n: i32, from: i32, to: i32, steps: i32) {
        for i in 1..=steps {
            let mx = from + (to - from) * i / steps;
            let f: Vec<(i32, i32, i32)> = (0..n).map(|s| (s, 1000 + 900 * s + mx, 3000)).collect();
            self.frame(16, &f);
        }
    }

    fn lift(&mut self) {
        for _ in 0..3 {
            self.frame(16, &[]);
        }
    }

    /// Time passes with nothing on the pad (heartbeats only).
    fn idle(&mut self, ms: u64) {
        for _ in 0..ms / 33 {
            self.t += 33;
            self.sh.handle(&crate::ui::Event::Tick);
        }
        self.sh.render(&mut self.g);
    }

    fn page(&self) -> usize {
        self.sh.home_page()
    }
}

fn sweeps_work_from_a_fresh_home(fingers: u8) {
    choose(true, fingers);
    let mut r = Rig::new();
    let n = fingers as i32;
    let p = r.page();
    // fingers land and sweep left at once: the next group, with no pointer event before
    r.land(n);
    r.glide(n, 0, -4000, 12);
    assert_eq!(r.page(), p + 1, "the very first sweep turns the page ({fingers} fingers); swipes {:?}", r.swipes);
    // fingers kept down: right, left, right each turn
    r.glide(n, -4000, 200, 12);
    assert_eq!(r.page(), p, "right without lifting");
    r.glide(n, 200, -4000, 12);
    assert_eq!(r.page(), p + 1, "left without lifting");
    r.glide(n, -4000, 200, 12);
    assert_eq!(r.page(), p, "right again");
    // lift, land again, sweep
    r.lift();
    r.idle(100);
    r.land(n);
    r.glide(n, 0, -4000, 12);
    assert_eq!(r.page(), p + 1, "after a lift and a new landing");
    r.lift();
    r.idle(300);
    r.land(n);
    r.glide(n, 0, 4000, 12);
    assert_eq!(r.page(), p, "and the other way after the next landing");
    assert!(r.sh.mouse == (0, 0) || !r.swipes.is_empty());
    crate::input::home_swipe_for_this_thread(None);
}

#[test]
fn three_fingers_sweep_from_a_fresh_home_without_a_click_or_a_pointer_move_and_back_and_forth() {
    sweeps_work_from_a_fresh_home(3);
}

#[test]
fn two_fingers_sweep_from_a_fresh_home_without_a_click_or_a_pointer_move_and_back_and_forth() {
    sweeps_work_from_a_fresh_home(2);
}

#[test]
fn a_sweep_turns_after_the_pointer_was_moved_once_and_the_pad_was_idle() {
    choose(true, 3);
    let mut r = Rig::new();
    let p = r.page();
    // one finger moves the pointer, lifts
    for i in 0..10 {
        r.frame(16, &[(0, 1000 + 120 * i, 3000)]);
    }
    r.lift();
    r.idle(2000);
    r.land(3);
    r.glide(3, 0, -4000, 12);
    assert_eq!(r.page(), p + 1, "a sweep after a pointer move and two idle seconds");
    // and a click (the physical button) on an empty spot of Home (the pointer is put where no control is drawn)
    r.lift();
    r.idle(2000);
    let free = (0..72).flat_map(|i| (0..40).map(move |j| (8 + i * 17, 8 + j * 17))).find(|&(x, y)| !r.sh.hits.iter().any(|h| h.rect.contains(x, y))).expect("an empty spot on Home");
    (r.st.x, r.st.y) = free;
    for v in [1, 0] {
        let evs = r.st.feed_pad_at(Raw { typ: EV_KEY, code: 0x110, value: v }, &PAD, r.t);
        r.send(evs);
    }
    assert!(matches!(r.sh.screen, Screen::Launcher) && !r.sh.overlay_open(), "the click on an empty spot leaves Home as it is");
    r.idle(500);
    r.land(3);
    r.glide(3, 0, 4000, 12);
    assert_eq!(r.page(), p, "a sweep after a click");
    crate::input::home_swipe_for_this_thread(None);
}

/// Real fingers do not land still: two are already moving when the third arrives, and a sweep turns the page ONCE (not zero times, not twice
/// by the pad's swipe and the two-finger sideways scroll that precede it).
#[test]
fn fingers_that_land_while_moving_still_turn_the_page_exactly_once() {
    choose(true, 3);
    let mut r = Rig::new();
    let p = r.page();
    // finger 0 lands, then 1 (both already gliding left a little each frame), then 2
    r.frame(16, &[(0, 1000, 3000)]);
    r.frame(16, &[(0, 900, 3000), (1, 1900, 3000)]);
    for k in 0..6 {
        r.frame(16, &[(0, 800 - 150 * k, 3000), (1, 1800 - 150 * k, 3000)]);
    }
    for k in 0..5 {
        let m = -900 - 300 * k;
        r.frame(16, &[(0, 1000 + m, 3000), (1, 1900 + m, 3000), (2, 2800 + m + 300, 3000)]);
    }
    r.glide(3, -2400, -4600, 8);
    assert_eq!(r.page(), p + 1, "one sweep, one page; swipes {:?}", r.swipes);
    r.lift();
    r.idle(500);
    assert_eq!(r.page(), p + 1, "nothing turns while the fingers lift and the momentum dies");
    crate::input::home_swipe_for_this_thread(None);
}

/// Fingers drift down a little as they settle (an arc of the hand) before the sweep.
#[test]
fn a_settling_drift_does_not_cancel_the_sweep() {
    choose(true, 3);
    let mut r = Rig::new();
    let p = r.page();
    r.land(3);
    for k in 1..=6 {
        let f: Vec<(i32, i32, i32)> = (0..3).map(|s| (s, 1000 + 900 * s, 3000 + 100 * k)).collect();
        r.frame(16, &f); // drifts down 600 units (0.045 of the pad's width)
    }
    for i in 1..=12 {
        let m = -4000 * i / 12;
        let f: Vec<(i32, i32, i32)> = (0..3).map(|s| (s, 1000 + 900 * s + m, 3600)).collect();
        r.frame(16, &f);
    }
    assert_eq!(r.page(), p + 1, "the sweep turns the page; swipes {:?}", r.swipes);
    crate::input::home_swipe_for_this_thread(None);
}

/// A fourth contact flickers for two frames while the fingers land.
#[test]
fn a_flickering_extra_contact_does_not_cancel_the_sweep() {
    choose(true, 3);
    let mut r = Rig::new();
    let p = r.page();
    r.land(3);
    let mut f: Vec<(i32, i32, i32)> = (0..3).map(|s| (s, 1000 + 900 * s, 3000)).collect();
    f.push((3, 4000, 5000));
    r.frame(16, &f);
    r.frame(16, &f);
    f.pop();
    r.frame(16, &f);
    for i in 1..=12 {
        let m = -4000 * i / 12;
        let f: Vec<(i32, i32, i32)> = (0..3).map(|s| (s, 1000 + 900 * s + m, 3000)).collect();
        r.frame(16, &f);
    }
    assert_eq!(r.page(), p + 1, "the sweep turns the page; swipes {:?}", r.swipes);
    crate::input::home_swipe_for_this_thread(None);
}

/// The fingers lift one by one at the end of a sweep, still moving: the page turned once, the two that are left do not turn another.
#[test]
fn fingers_lifting_one_by_one_at_the_end_of_a_sweep_do_not_turn_another_page() {
    choose(true, 3);
    let mut r = Rig::new();
    let p = r.page();
    r.land(3);
    r.glide(3, 0, -4000, 12);
    assert_eq!(r.page(), p + 1);
    for k in 1..=4 {
        let m = -4000 - 500 * k;
        r.frame(16, &[(0, 1000 + m, 3000), (1, 1900 + m, 3000)]);
    }
    r.frame(16, &[(0, 1000 - 6500, 3000)]);
    r.lift();
    r.idle(600);
    assert_eq!(r.page(), p + 1, "one sweep, one page");
    crate::input::home_swipe_for_this_thread(None);
}
