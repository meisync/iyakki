//! KI-4811 (owner 2026-12-06, Mac mini 2018 with a USB-C touch monitor, wch.cn 27c0:0859, framebuffer shell: taps work, the Home sweep
//! does not): "like trackpad sweep on home, touch sweep needs to work too".
//!
//! One finger on a fake touch monitor, through the real path: the fake kernel's reports -> the real `Touches` state machine
//! (`InputState::feed_touch_full`, what the framebuffer shell calls for a panel that covers the picture) -> the channel -> `Shell::handle`
//! with the heartbeat and pictures in between. The monitor's two faces are both here: its multi-touch interface, and the mouse-like
//! interface that speaks alone when the controller is left in mouse mode after a cold boot (KI-077), read through the real
//! `poll_devices` from a file standing in for the event node.

use super::home_impl::set_slide_clock;
use super::tests::*;
use super::*;
use crate::input::{poll_devices, Device, InputState, Raw, EV_ABS, EV_KEY, EV_SYN};
use crate::touchmap::TouchDev;
use std::collections::VecDeque;
use std::sync::Arc;

const W: i32 = 800;
const H: i32 = 500;
const DEV_MAX: i32 = 32767;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_MT_X: u16 = 0x35;
const ABS_MT_Y: u16 = 0x36;
const ABS_MT_ID: u16 = 0x39;
const BTN_LEFT: u16 = 0x110;

fn monitor() -> TouchDev {
    TouchDev { key: "27c0:0859@usb-0000:00:14.0-3.3/input0".into(), id: "27c0:0859".into(), name: "wch.cn TouchScreen".into(), usb: true, mt: true, x: (0, DEV_MAX), y: (0, DEV_MAX) }
}

/// The device's units for a place of the picture (rounded up, so the place comes back as the same pixel).
fn units(px: i32, size: i32) -> i32 {
    (px * DEV_MAX + size - 1) / size
}

struct TouchWorld {
    sh: Shell,
    g: Gfx,
    st: InputState,
    dev: TouchDev,
    chan: VecDeque<Event>,
    now: u64,
    last_tick: u64,
    last_render: u64,
    /// The finger is down (multi-touch face), and the tracking id of the next one.
    down: bool,
    next_id: i32,
    at: (i32, i32),
    /// Mouse mode: the reports go through `poll_devices` from this stand-in for the mouse-like event node.
    mouse_like: Option<(std::path::PathBuf, Arc<TouchDev>)>,
    /// Scroll steps the shell was sent (a list under the finger scrolls by them).
    scroll_px: i32,
    /// Every event sent to the shell, for the failure texts.
    sent: Vec<String>,
    /// The touch code's long press and menu hold are measured on the model's clock, not the wall clock (a slow test host must not
    /// turn a quick stroke into a long press): the instant of the model's time zero.
    epoch: std::time::Instant,
}

impl TouchWorld {
    fn new(mouse_mode: bool) -> TouchWorld {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        crate::input::home_swipe_for_this_thread(Some((true, 3)));
        crate::padtrace::with(|r| r.clear());
        let (mut sh, _) = shell_with_users(&format!("touchsweep{n}"));
        let mut g = Gfx::new(W as u32, H as u32);
        login(&mut sh, "alice", "alicepass1");
        set_slide_clock(Some(1000));
        sh.render(&mut g);
        let mut st = InputState::new(W as u32, H as u32);
        st.set_touch_gestures(true);
        let mouse_like = mouse_mode.then(|| {
            let path = std::env::temp_dir().join(format!("iyakki-touchsweep-node-{}-{n}", std::process::id()));
            let t = TouchDev { key: format!("{}{}", crate::input::MOUSE_LIKE_KEY, path.display()), id: "27c0:0859".into(), name: "wch.cn TouchScreen".into(), usb: true, mt: false, x: (0, DEV_MAX), y: (0, DEV_MAX) };
            (path, Arc::new(t))
        });
        TouchWorld { sh, g, st, dev: monitor(), chan: VecDeque::new(), now: 1000, last_tick: 1000, last_render: 1000, down: false, next_id: 7, at: (0, 0), mouse_like, scroll_px: 0, sent: Vec::new(), epoch: std::time::Instant::now() }
    }

    /// The main loop's turn: the channel, the heartbeat every 33 ms, a picture when the shell is stale (at most every 16 ms).
    fn main_step(&mut self) {
        set_slide_clock(Some(self.now));
        let mut dirty = false;
        while let Some(ev) = self.chan.pop_front() {
            if let Event::ScrollPx(p) = ev {
                self.scroll_px += p;
            }
            if !matches!(ev, Event::Touch(..)) {
                self.sent.push(format!("{ev:?}"));
            }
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
        if (dirty && self.now - self.last_render >= 16) || self.now - self.last_render >= self.sh.redraw_interval_ms() {
            self.sh.render(&mut self.g);
            self.last_render = self.now;
        }
    }

    fn pause(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += 1;
            if self.now % 10 == 0 {
                for ev in self.st.scroll_tick_at(self.now) {
                    self.chan.push_back(ev);
                }
            }
            self.main_step();
        }
    }

    /// One report of the panel: the finger at `to` (`None`: lifted).
    fn report(&mut self, to: Option<(i32, i32)>) {
        self.st.set_touch_clock(Some(self.epoch + std::time::Duration::from_millis(self.now)));
        let mut raws: Vec<(u16, u16, i32)> = Vec::new();
        let mouse = self.mouse_like.is_some();
        match to {
            Some((x, y)) => {
                if !self.down {
                    self.down = true;
                    self.next_id += 1;
                    raws.push(if mouse { (EV_KEY, BTN_LEFT, 1) } else { (EV_ABS, ABS_MT_ID, self.next_id) });
                }
                raws.push((EV_ABS, if mouse { ABS_X } else { ABS_MT_X }, units(x, W)));
                raws.push((EV_ABS, if mouse { ABS_Y } else { ABS_MT_Y }, units(y, H)));
                self.at = (x, y);
            }
            None if self.down => {
                self.down = false;
                raws.push(if mouse { (EV_KEY, BTN_LEFT, 0) } else { (EV_ABS, ABS_MT_ID, -1) });
            }
            None => return,
        }
        raws.push((EV_SYN, 0, 0));
        let evs: Vec<Event> = match &self.mouse_like {
            // the multi-touch face: every event through the touch screen's state machine, the panel covering the picture
            None => raws.iter().flat_map(|&(typ, code, value)| self.st.feed_touch_full(Raw { typ, code, value }, &self.dev)).collect(),
            // the mouse-like face: the node is read by the real `poll_devices` and every event handled as the framebuffer shell's input
            // thread does (`backend.rs`: a pad, a touch screen through its mapped display, anything else the pointer)
            Some((path, as_touch)) => {
                let buf = crate::input::encode_events(&raws.iter().map(|&(typ, code, value)| Raw { typ, code, value }).collect::<Vec<_>>());
                std::fs::write(path, &buf).expect("the stand-in node");
                let mut devs = vec![Device::stand_in(&path.display().to_string(), Some((DEV_MAX, DEV_MAX)), true, None, Some(as_touch.clone())).expect("the stand-in node")];
                let mut out = Vec::new();
                for (raw, abs, pad, touch) in poll_devices(&mut devs, 0) {
                    out.extend(match (pad, touch) {
                        (Some(range), _) => self.st.feed_pad_at(raw, &range, self.now),
                        (None, Some(t)) => crate::backend::fb_touch_events(&mut self.st, &[], raw, &t),
                        _ => self.st.feed(raw, abs),
                    });
                }
                out
            }
        };
        self.chan.extend(evs);
        for ev in self.st.scroll_tick_at(self.now) {
            self.chan.push_back(ev);
        }
        self.main_step();
    }

    fn land(&mut self, at: (i32, i32)) {
        self.pause(8);
        self.report(Some(at));
    }

    /// The finger glides to `to` in `steps` reports 8 ms apart.
    fn glide(&mut self, to: (i32, i32), steps: i32) {
        let from = self.at;
        for i in 1..=steps {
            self.pause(8);
            self.report(Some((from.0 + (to.0 - from.0) * i / steps, from.1 + (to.1 - from.1) * i / steps)));
        }
    }

    fn lift(&mut self) {
        self.pause(8);
        self.report(None);
        self.pause(40);
    }

    /// Land at `from`, glide by (dx, dy), lift.
    fn sweep(&mut self, from: (i32, i32), dx: i32, dy: i32) {
        self.land(from);
        self.glide((from.0 + dx, from.1 + dy), 12);
        self.lift();
    }

    fn tap(&mut self, at: (i32, i32)) {
        self.land(at);
        self.lift();
    }

    fn page(&self) -> usize {
        self.sh.home_page()
    }

    fn island(&self) -> R {
        let s = scale_for(W as u32, H as u32);
        if self.sh.machine { launcher::machine_rect(W as u32, H as u32, s) } else { launcher::island_rect(W as u32, H as u32, s, self.sh.group_items().len()) }
    }

    /// A place where the last picture has no control and that is not on the group area, with `room` free pixels to its `left` or right:
    /// the empty background of Home.
    fn background(&self, xs: std::ops::Range<i32>) -> (i32, i32) {
        let isl = self.island();
        xs.clone()
            .flat_map(|x| (0..H / 6).map(move |j| (x, 20 + j * 6)))
            .find(|&(x, y)| !isl.contains(x, y) && !self.sh.hits.iter().any(|h| h.rect.contains(x, y)))
            .unwrap_or_else(|| panic!("no empty background at x {xs:?}; island {isl:?}; hits {:?}", self.sh.hits.iter().map(|h| (&h.label, h.rect)).collect::<Vec<_>>()))
    }

    /// The middle of a tile on the group area: the leftmost one (room for a sweep to the right) or the rightmost.
    fn tile_at(&self, leftmost: bool) -> (i32, i32) {
        let isl = self.island();
        let mid = |h: &crate::ui::Hit| ((h.rect.x + h.rect.w / 2.0) as i32, (h.rect.y + h.rect.h / 2.0) as i32);
        // a tile is a square of some size whose press is its own middle (the page arrows and dots are small)
        let tiles = self.sh.hits.iter().filter(|h| isl.contains(mid(h).0, mid(h).1) && h.ev == Event::MouseDown(mid(h).0, mid(h).1) && !h.label.is_empty() && h.rect.w >= 50.0 && h.rect.h >= 50.0).map(|h| mid(h));
        if leftmost { tiles.min_by_key(|m| m.0) } else { tiles.max_by_key(|m| m.0) }.expect("a tile on the island")
    }

    fn tile(&self) -> (i32, i32) {
        self.tile_at(true)
    }

    /// A control that is not on the group area (the top bar, the dock, a page dot).
    fn control_outside(&self) -> (i32, i32) {
        let isl = self.island();
        let h = self.sh.hits.iter().find(|h| !isl.contains((h.rect.x + h.rect.w / 2.0) as i32, (h.rect.y + h.rect.h / 2.0) as i32) && h.rect.w < 300.0 && h.rect.x + h.rect.w / 2.0 > 240.0).expect("a control outside the island");
        ((h.rect.x + h.rect.w / 2.0) as i32, (h.rect.y + h.rect.h / 2.0) as i32)
    }

    fn trace(&self) -> Vec<String> {
        crate::padtrace::with(|r| r.decisions()).iter().map(crate::padtrace::line).collect()
    }
}

impl Drop for TouchWorld {
    fn drop(&mut self) {
        if let Some((p, _)) = &self.mouse_like {
            let _ = std::fs::remove_file(p);
        }
        set_slide_clock(None);
        crate::input::home_swipe_for_this_thread(None);
    }
}

/// A page with room on both sides.
fn middle_page(w: &mut TouchWorld) -> usize {
    assert!(w.sh.home_pages() >= 3, "the test Home has {} pages", w.sh.home_pages());
    w.sh.show_page(1);
    w.pause(400);
    w.page()
}

#[test]
fn a_finger_sweeping_from_the_group_area_turns_the_page_again_and_again_with_a_lift_between() {
    let mut w = TouchWorld::new(false);
    w.sh.show_page(0);
    w.pause(400);
    let isl = w.island();
    let mid = ((isl.x + isl.w / 2.0) as i32, (isl.y + isl.h / 2.0) as i32);
    w.sweep(mid, -220, 6);
    assert_eq!(w.page(), 1, "first sweep left: the next group; {:?}", w.sent);
    w.pause(300);
    w.sweep(mid, -220, -4);
    assert_eq!(w.page(), 2, "second sweep left with no other event between; {:?}", w.sent);
    w.pause(1200);
    w.sweep(mid, 220, 5);
    assert_eq!(w.page(), 1, "and back");
    let t = w.trace();
    assert_eq!(t.iter().filter(|l| l.contains("touch screen") && l.contains("turned the page") && l.contains("on the group area")).count(), 3, "{t:?}");
}

#[test]
fn a_finger_sweeping_from_the_empty_background_or_the_very_edge_turns_the_page_too() {
    let mut w = TouchWorld::new(false);
    let p = middle_page(&mut w);
    // the empty background beside the group area, in the middle of the page's height or wherever there is room
    let bg = w.background(250..550);
    w.sweep(bg, -220, 5);
    assert_eq!(w.page(), p + 1, "a sweep that began on the empty background at {bg:?}; trace {:?}", w.trace());
    w.pause(300);
    // from the very edge of the screen inwards
    let left_edge = w.background(1..4);
    w.sweep(left_edge, 240, 4);
    assert_eq!(w.page(), p, "a sweep from the left edge at {left_edge:?}; trace {:?}", w.trace());
    w.pause(300);
    let right_edge = w.background(W - 4..W - 1);
    w.sweep(right_edge, -240, -4);
    assert_eq!(w.page(), p + 1, "a sweep from the right edge at {right_edge:?}; trace {:?}", w.trace());
    assert!(w.trace().iter().any(|l| l.contains("turned the page") && l.contains("on the empty background of Home")), "{:?}", w.trace());
}

#[test]
fn a_finger_kept_down_sweeps_right_left_right_and_each_travel_back_turns_the_page() {
    let mut w = TouchWorld::new(false);
    let p = middle_page(&mut w);
    let isl = w.island();
    let mid = ((isl.x + isl.w / 2.0) as i32, (isl.y + isl.h / 2.0) as i32);
    w.land(mid);
    w.glide((mid.0 + 200, mid.1 + 3), 12);
    assert_eq!(w.page(), p - 1, "right: the previous group");
    w.glide((mid.0 + 260, mid.1 + 3), 4);
    assert_eq!(w.page(), p - 1, "carrying on the same way is not another page");
    w.glide((mid.0 + 40, mid.1), 12);
    assert_eq!(w.page(), p, "back left without lifting; {:?}", w.sent);
    w.glide((mid.0 + 250, mid.1 - 3), 12);
    assert_eq!(w.page(), p - 1, "right again without lifting; {:?}", w.sent);
    w.lift();
    assert!(matches!(w.sh.screen, Screen::Launcher), "no click when the finger lifts after a sweep");
    assert_eq!(w.page(), p - 1);
}

#[test]
fn a_sweep_that_begins_on_a_tile_turns_the_page_and_does_not_open_the_tile_and_a_tap_still_opens_it() {
    let mut w = TouchWorld::new(false);
    // the third page: the one before it is a group with tiles too (the first page is the machine's, without tiles)
    assert!(w.sh.home_pages() >= 4, "the test Home has {} pages", w.sh.home_pages());
    w.sh.show_page(2);
    w.pause(400);
    let p = w.page();
    // from the leftmost tile to the right (the previous group), so the stroke stays on the screen
    let tile = w.tile_at(true);
    w.sweep(tile, 220, 4);
    assert!(matches!(w.sh.screen, Screen::Launcher), "the press that travelled sideways is a sweep, not a tap");
    assert_eq!(w.page(), p - 1, "it turned the page (from the tile at {tile:?}); {:?}", w.sent);
    // taps between sweeps: one on the empty background changes nothing, then the next sweep still works
    w.pause(200);
    let bg = w.background(250..550);
    w.tap(bg);
    assert!(matches!(w.sh.screen, Screen::Launcher) && w.page() == p - 1, "a tap on the background leaves Home as it is");
    let tile = w.tile_at(false);
    assert!(tile.0 >= 240, "the rightmost tile at {tile:?} leaves room for a stroke to the left");
    w.sweep(tile, -220, 4);
    assert_eq!(w.page(), p, "a sweep after a tap, from the tile at {tile:?}; {:?}", w.sent);
    // a tap with a tiny slide (under the slop) on a tile is still a tap: it opens the tile
    w.pause(200);
    let tile = w.tile();
    w.land(tile);
    w.glide((tile.0 + 6, tile.1 + 3), 2);
    w.lift();
    assert!(matches!(w.sh.screen, Screen::App(..)), "a tap with a small slide opens the tile; {:?}", w.sent);
}

#[test]
fn a_vertical_drag_the_setting_off_and_a_start_on_a_control_do_not_turn_the_page_and_the_trace_says_why() {
    let mut w = TouchWorld::new(false);
    let p = middle_page(&mut w);
    let isl = w.island();
    let mid = ((isl.x + isl.w / 2.0) as i32, (isl.y + isl.h / 2.0) as i32);
    // mostly up and down: a scroll, never a sweep
    w.sweep(mid, 60, 160);
    assert_eq!(w.sh.home_page(), p, "a mostly vertical drag is not a sweep");
    // a sideways drag too short to be a sweep
    w.pause(100);
    w.sweep(mid, -70, 4);
    assert_eq!(w.page(), p, "70 pixels are not a sweep");
    assert!(w.trace().iter().any(|l| l.contains("touch screen") && l.contains("ignored: too short")), "{:?}", w.trace());
    // a finger that begins on a control outside the group area is that control's
    w.pause(100);
    let c = w.control_outside();
    w.sweep(c, if c.0 > W / 2 { -220 } else { 220 }, 3);
    assert_eq!(w.page(), p, "a sweep that began on a control at {c:?}");
    assert!(w.trace().iter().any(|l| l.contains("ignored: the finger began on a control outside the group area")), "{:?}", w.trace());
    // the setting off
    crate::input::home_swipe_for_this_thread(Some((false, 3)));
    w.pause(100);
    w.sweep(mid, -220, 4);
    assert_eq!(w.page(), p, "the Home swipe is off");
    assert!(w.trace().iter().any(|l| l.contains("ignored: the Home swipe is switched off")), "{:?}", w.trace());
    crate::input::home_swipe_for_this_thread(Some((true, 3)));
    w.pause(100);
    w.sweep(mid, -220, 4);
    assert_eq!(w.page(), p + 1, "and on again");
}

#[test]
fn inside_an_open_app_a_drag_still_scrolls_and_no_sweep_reaches_home() {
    let mut w = TouchWorld::new(false);
    let p = middle_page(&mut w);
    let tile = w.tile();
    w.tap(tile);
    assert!(matches!(w.sh.screen, Screen::App(..)), "the tap opened the tile");
    w.pause(200);
    w.scroll_px = 0;
    w.sweep((400, 300), 5, -150);
    assert!(w.scroll_px <= -100, "the list under the finger is sent the finger's travel as scroll steps: {}", w.scroll_px);
    w.sweep((500, 300), -260, 4);
    assert!(matches!(w.sh.screen, Screen::App(..)), "a sideways drag inside an app leaves the app open");
    assert_eq!(w.sh.home_page(), p, "and never turns Home's page behind it");
    assert!(w.trace().iter().any(|l| l.contains("ignored: Home is not the screen shown")), "{:?}", w.trace());
}

/// KI-077: after a cold boot the monitor's controller is in mouse mode: only its mouse-like interface speaks (an absolute pointer with
/// a left button). Its finger is a finger: a tap clicks, and a sweep over Home turns the page like on the multi-touch interface.
#[test]
fn the_mouse_like_interface_of_a_panel_in_mouse_mode_sweeps_home_and_still_taps() {
    let mut w = TouchWorld::new(true);
    let p = middle_page(&mut w);
    let isl = w.island();
    let mid = ((isl.x + isl.w / 2.0) as i32, (isl.y + isl.h / 2.0) as i32);
    w.sweep(mid, -220, 5);
    assert_eq!(w.page(), p + 1, "first sweep in mouse mode; sent {:?}", w.sent);
    w.pause(300);
    w.sweep(mid, -220, 5);
    assert_eq!(w.page(), p + 2, "second sweep in mouse mode; sent {:?}", w.sent);
    w.pause(300);
    let bg = w.background(250..550);
    w.sweep(bg, 220, -4);
    assert_eq!(w.page(), p + 1, "and back, from the empty background");
    assert!(matches!(w.sh.screen, Screen::Launcher), "no sweep opened a tile");
    let tile = w.tile();
    w.tap(tile);
    assert!(matches!(w.sh.screen, Screen::App(..)), "a tap still opens the tile; sent {:?}", w.sent);
}
