//! F-KBD-24 (owner, real HP Pavilion 16 touch screen and Mac mini touch screen, 2026-12-06: "pinch zoom not working"): two fingers that
//! spread or close zoom the app in front, on a touch screen and on a touchpad, through the real path: fake kernel reports -> the real
//! `Touches` / `Touchpad` state machines (`InputState`) -> `Shell::handle` -> the app. The app here records what it hears.

use super::tests::*;
use super::*;
use crate::input::{InputState, Raw, EV_ABS, EV_KEY, EV_SYN};
use crate::touchmap::TouchDev;
use crate::touchpad::PadRange;
use std::sync::{Arc, Mutex};

#[derive(Default, Debug)]
struct Heard {
    plus: u32,
    minus: u32,
    pinches: Vec<u32>,
    ends: Vec<u32>,
    clicks: u32,
    scroll: i32,
    swipes: u32,
}

struct Recorder(Arc<Mutex<Heard>>);

impl App for Recorder {
    fn title(&self) -> &'static str {
        "REC"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "rec".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        let mut h = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match ev {
            Event::Key(Key::Ctrl('+')) => h.plus += 1,
            Event::Key(Key::Ctrl('-')) => h.minus += 1,
            Event::Pinch { scale_milli, .. } => h.pinches.push(*scale_milli),
            Event::PinchEnd { scale_milli } => h.ends.push(*scale_milli),
            Event::MouseDown(..) => h.clicks += 1,
            Event::Scroll(n) => h.scroll += n,
            Event::Swipe { .. } => h.swipes += 1,
            _ => {}
        }
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
}

fn world(tag: &str) -> (Shell, Arc<Mutex<Heard>>) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "alice", "alicepass1");
    let heard = Arc::new(Mutex::new(Heard::default()));
    sh.show_app_for_test(Box::new(Recorder(heard.clone())), PApp::Browser);
    crate::padtrace::with(|r| r.clear());
    (sh, heard)
}

fn lines() -> Vec<String> {
    crate::padtrace::with(|r| r.decisions()).iter().map(crate::padtrace::line).collect()
}

const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const SLOT: u16 = 0x2f;
const MT_X: u16 = 0x35;
const MT_Y: u16 = 0x36;
const MT_ID: u16 = 0x39;
const MAX: i32 = 32767;

// ---- touch screen

fn screen_dev() -> TouchDev {
    TouchDev { key: "04f3:2b2b@i2c-hp-touch".into(), id: "04f3:2b2b".into(), name: "ELAN Touchscreen".into(), usb: false, mt: true, x: (0, MAX), y: (0, MAX) }
}

struct Screen {
    sh: Shell,
    st: InputState,
    dev: TouchDev,
    t0: std::time::Instant,
    ms: u64,
    ids: [i32; 2],
    next: i32,
}

impl Screen {
    fn new(tag: &str) -> (Screen, Arc<Mutex<Heard>>) {
        let (sh, heard) = world(tag);
        let mut st = InputState::new(1920, 1080);
        st.set_touch_gestures(true);
        let t0 = std::time::Instant::now();
        st.set_touch_clock(Some(t0));
        (Screen { sh, st, dev: screen_dev(), t0, ms: 0, ids: [-1; 2], next: 100 }, heard)
    }

    fn send(&mut self, raws: Vec<(u16, u16, i32)>) {
        for (typ, code, value) in raws {
            for e in self.st.feed_touch_full(Raw { typ, code, value }, &self.dev) {
                self.sh.handle(&e);
            }
        }
    }

    /// One report: the contacts (slot, x, y) in units of the device; a slot not named lifts.
    fn report(&mut self, contacts: &[(usize, i32, i32)]) {
        self.ms += 8;
        self.st.set_touch_clock(Some(self.t0 + std::time::Duration::from_millis(self.ms)));
        let mut ev = Vec::new();
        for s in 0..2 {
            match contacts.iter().find(|c| c.0 == s) {
                Some(&(_, x, y)) => {
                    ev.push((EV_ABS, SLOT, s as i32));
                    if self.ids[s] < 0 {
                        self.ids[s] = self.next;
                        self.next += 1;
                        ev.push((EV_ABS, MT_ID, self.ids[s]));
                    }
                    ev.push((EV_ABS, MT_X, x));
                    ev.push((EV_ABS, MT_Y, y));
                }
                None if self.ids[s] >= 0 => {
                    ev.push((EV_ABS, SLOT, s as i32));
                    ev.push((EV_ABS, MT_ID, -1));
                    self.ids[s] = -1;
                }
                None => {}
            }
        }
        ev.push((EV_SYN, 0, 0));
        self.send(ev);
    }

    /// Two fingers `from` units apart land around the middle and move to `to` apart in `frames` reports, then lift. `still`: the first
    /// finger stays where it landed (a thumb and a finger).
    fn pinch(&mut self, from: i32, to: i32, frames: i32, still: bool) {
        let (cx, cy) = (MAX / 2, MAX / 2);
        self.report(&[(0, cx - from / 2, cy)]);
        self.report(&[(0, cx - from / 2, cy), (1, cx + from / 2, cy)]);
        for f in 1..=frames {
            let d = from + (to - from) * f / frames;
            let a = if still { cx - from / 2 } else { cx - d / 2 };
            let b = if still { a + d } else { cx + d / 2 };
            self.report(&[(0, a, cy), (1, b, cy)]);
        }
        self.report(&[]);
    }
}

fn smooth(h: &Heard, want_last: u32) {
    assert!(h.pinches.len() >= 8, "smooth: many scale reports, not one step: {h:?}");
    assert!(h.pinches.windows(2).all(|w| (w[1] > w[0]) == (want_last > 1000) || w[1] == w[0]), "{h:?}");
    assert_eq!(h.ends.len(), 1, "one end: {h:?}");
    let diff = (h.ends[0] as i64 - want_last as i64).abs();
    assert!(diff <= want_last as i64 / 10, "the scale is the one the fingers made: {h:?} wanted about {want_last}");
    assert_eq!(h.clicks, 0, "no click: {h:?}");
    assert_eq!(h.scroll, 0, "no scroll: {h:?}");
}

#[test]
fn spreading_two_fingers_on_the_touch_screen_zooms_the_app_in_front_in_and_smoothly() {
    for still in [false, true] {
        let (mut s, heard) = Screen::new(&format!("pinch-scr-in-{still}"));
        s.pinch(4000, 12000, 30, still);
        let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        smooth(&h, 3000);
        assert!(h.plus >= 3 && h.minus == 0, "a zoom key every step for apps that zoom by keys: {h:?}");
        drop(h);
        let l = lines();
        assert!(l.iter().any(|x| x.contains("pinch") && x.contains("started on")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("zoom 3.0x on")), "{l:?}");
    }
}

#[test]
fn closing_two_fingers_on_the_touch_screen_zooms_out() {
    let (mut s, heard) = Screen::new("pinch-scr-out");
    s.pinch(12000, 4000, 30, false);
    let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    smooth(&h, 333);
    assert!(h.minus >= 3 && h.plus == 0, "{h:?}");
}

#[test]
fn two_fingers_that_only_rest_on_the_touch_screen_zoom_nothing() {
    let (mut s, heard) = Screen::new("pinch-scr-rest");
    s.pinch(6000, 6300, 20, false);
    let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(h.pinches.is_empty() && h.plus == 0 && h.minus == 0 && h.ends.is_empty(), "{h:?}");
}

// ---- touchpad

const PAD: PadRange = PadRange { x_min: 0, x_max: 1300, y_min: 0, y_max: 850, major_max: 0 };

struct Pad {
    sh: Shell,
    st: InputState,
    now: u64,
    ids: [i32; 3],
    next: i32,
}

impl Pad {
    fn new(tag: &str) -> (Pad, Arc<Mutex<Heard>>) {
        crate::input::home_swipe_for_this_thread(Some((true, 3)));
        crate::scrolleng::request_config(crate::scrolleng::ScrollConfig::default());
        let (sh, heard) = world(tag);
        (Pad { sh, st: InputState::new(800, 500), now: 1000, ids: [-1; 3], next: 40 }, heard)
    }

    fn report(&mut self, contacts: &[(usize, i32, i32)]) {
        self.now += 8;
        let mut ev = Vec::new();
        for s in 0..3 {
            match contacts.iter().find(|c| c.0 == s) {
                Some(&(_, x, y)) => {
                    ev.push((EV_ABS, SLOT, s as i32));
                    if self.ids[s] < 0 {
                        self.ids[s] = self.next;
                        self.next += 1;
                        ev.push((EV_ABS, MT_ID, self.ids[s]));
                    }
                    ev.push((EV_ABS, MT_X, x));
                    ev.push((EV_ABS, MT_Y, y));
                }
                None if self.ids[s] >= 0 => {
                    ev.push((EV_ABS, SLOT, s as i32));
                    ev.push((EV_ABS, MT_ID, -1));
                    self.ids[s] = -1;
                }
                None => {}
            }
        }
        if let Some(&(_, x, y)) = contacts.first() {
            ev.push((EV_ABS, ABS_X, x));
            ev.push((EV_ABS, ABS_Y, y));
        }
        ev.push((EV_KEY, 0x14a, !contacts.is_empty() as i32));
        ev.push((EV_SYN, 0, 0));
        for (typ, code, value) in ev {
            for e in self.st.feed_pad_at(Raw { typ, code, value }, &PAD, self.now) {
                self.sh.handle(&e);
            }
        }
        for e in self.st.scroll_tick_at(self.now) {
            self.sh.handle(&e);
        }
    }

    fn pause(&mut self, ms: u64) {
        for _ in 0..ms / 8 {
            self.report(&[]);
        }
    }

    fn pinch(&mut self, from: i32, to: i32, frames: i32, still: bool) {
        let (cx, cy) = (650, 425);
        self.report(&[(0, cx - from / 2, cy), (1, cx + from / 2, cy)]);
        for _ in 0..8 {
            self.report(&[(0, cx - from / 2, cy), (1, cx + from / 2, cy)]);
        }
        for f in 1..=frames {
            let d = from + (to - from) * f / frames;
            let a = if still { cx - from / 2 } else { cx - d / 2 };
            let b = if still { a + d } else { cx + d / 2 };
            self.report(&[(0, a, cy), (1, b, cy)]);
        }
        self.report(&[]);
        self.pause(400);
    }
}

#[test]
fn spreading_and_closing_two_fingers_on_the_touchpad_zoom_the_app_in_front() {
    for still in [false, true] {
        let (mut p, heard) = Pad::new(&format!("pinch-pad-in-{still}"));
        p.pinch(150, 450, 30, still);
        let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        smooth(&h, 3000);
        assert!(h.plus >= 3 && h.minus == 0, "{h:?}");
        assert_eq!(h.swipes, 0, "{h:?}");
        drop(h);
        let l = lines();
        assert!(l.iter().any(|x| x.contains("started on")) && l.iter().any(|x| x.contains("zoom 3.0x on")), "{l:?}");
    }
    let (mut p, heard) = Pad::new("pinch-pad-out");
    p.pinch(450, 150, 30, false);
    let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    smooth(&h, 333);
    assert!(h.minus >= 3 && h.plus == 0, "{h:?}");
}

#[test]
fn a_two_finger_scroll_on_the_touchpad_is_still_a_scroll_and_never_a_pinch() {
    let (mut p, heard) = Pad::new("pinch-pad-scroll");
    let (x, y0) = (500, 200);
    for i in 0..60 {
        let y = y0 + i * 6;
        p.report(&[(0, x, y), (1, x + 160 + (i % 3), y)]); // the distance wobbles by two units
    }
    p.report(&[]);
    p.pause(600);
    let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(h.pinches.is_empty() && h.plus == 0 && h.minus == 0, "{h:?}");
    assert!(h.scroll != 0, "it scrolled: {h:?}");
}

#[test]
fn a_three_finger_sweep_on_the_touchpad_is_still_a_sweep_and_never_a_pinch() {
    let (mut p, heard) = Pad::new("pinch-pad-sweep");
    for i in 0..30 {
        let x = 900 - i * 14;
        p.report(&[(0, x, 400), (1, x + 120 + i, 410), (2, x + 240 + 2 * i, 420)]);
    }
    p.report(&[]);
    p.pause(300);
    let h = heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(h.pinches.is_empty() && h.plus == 0 && h.minus == 0 && h.ends.is_empty(), "{h:?}");
}
