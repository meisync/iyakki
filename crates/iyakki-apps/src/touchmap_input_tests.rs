//! F-SDK-1380: the tests of `touchmap` that need the input layer (`InputState` is still in `iyakki-apps`): a tap on the external monitor, a touch that stays with its display,
//! several fingers, a single-touch device and an unplugged one. The pure rules of the map are tested in `iyakki-core-local`. To remove: move these with `input.rs`.

use iyakki_core_local::touchmap::*;
use crate::input::{InputState, Raw, EV_ABS, EV_KEY, EV_SYN};
use crate::ui::Event;

fn edp() -> OutRect {
    OutRect { name: "eDP-1".into(), x: 0, y: 0, w: 2560, h: 1600, internal: true, rot: Rot::R0 }
}
fn dp4() -> OutRect {
    OutRect { name: "DP-4".into(), x: 2560, y: 0, w: 1920, h: 1080, internal: false, rot: Rot::R0 }
}
fn usb_dev() -> TouchDev {
    TouchDev { key: "27c0:0859@usb-0000:00:14.0-3.3/input0".into(), id: "27c0:0859".into(), name: "TouchScreen".into(), usb: true, mt: true, x: (0, 32767), y: (0, 32767) }
}
fn ev(typ: u16, code: u16, value: i32) -> Raw {
    Raw { typ, code, value }
}
const SLOT: u16 = 0x2f;
const X: u16 = 0x35;
const Y: u16 = 0x36;
const TID: u16 = 0x39;

/// One finger frame on a multi-touch device: a finger down at (x, y) in `slot`.
fn down(st: &mut InputState, d: &TouchDev, t: Option<&OutRect>, slot: i32, id: i32, x: i32, y: i32) -> Vec<Event> {
    let mut v = Vec::new();
    for r in [ev(EV_ABS, SLOT, slot), ev(EV_ABS, TID, id), ev(EV_ABS, X, x), ev(EV_ABS, Y, y), ev(EV_SYN, 0, 0)] {
        v.extend(st.feed_touch(r, d, t).events);
    }
    v
}
fn up(st: &mut InputState, d: &TouchDev, t: Option<&OutRect>, slot: i32) -> Vec<Event> {
    let mut v = Vec::new();
    for r in [ev(EV_ABS, SLOT, slot), ev(EV_ABS, TID, -1), ev(EV_SYN, 0, 0)] {
        v.extend(st.feed_touch(r, d, t).events);
    }
    v
}

#[test]
fn a_tap_on_the_external_monitor_reaches_the_external_monitor_not_the_main_screen() {
    // the bug: the raw range was spread over the whole 4480x1600 desktop, so the middle of the external monitor landed on eDP-1
    let d = usb_dev();
    let mut st = InputState::new(4480, 1600);
    let evs = down(&mut st, &d, Some(&dp4()), 0, 7, 16384, 16384);
    let pos = |e: &Event| match e {
        Event::MouseMove(x, y) | Event::MouseDown(x, y) | Event::MouseUp(x, y) => Some((*x, *y)),
        _ => None,
    };
    assert!(matches!(evs.first(), Some(Event::MouseMove(..))) && matches!(evs.last(), Some(Event::MouseDown(..))), "{evs:?}");
    for e in &evs {
        let (x, y) = pos(e).unwrap();
        assert!(x >= 2560 && y < 1080, "({x}, {y}) is not on DP-4");
    }
    // drag to the far left of the panel: still DP-4
    let moved = {
        let mut v = Vec::new();
        for r in [ev(EV_ABS, X, 0), ev(EV_SYN, 0, 0)] {
            v.extend(st.feed_touch(r, &d, Some(&dp4())).events);
        }
        v
    };
    assert_eq!(moved, vec![Event::MouseMove(2560, 540)]);
    let l = up(&mut st, &d, Some(&dp4()), 0);
    assert_eq!(l, vec![Event::MouseUp(2560, 540)]);
}

#[test]
fn a_touch_stays_with_the_display_it_started_on() {
    let d = usb_dev();
    let mut st = InputState::new(4480, 1600);
    down(&mut st, &d, Some(&dp4()), 0, 1, 0, 0);
    // the mapping changes while the finger is down (a choice made elsewhere): the move still goes to DP-4
    let mut v = Vec::new();
    for r in [ev(EV_ABS, X, 32767), ev(EV_SYN, 0, 0)] {
        v.extend(st.feed_touch(r, &d, Some(&edp())).events);
    }
    assert_eq!(v, vec![Event::MouseMove(2560 + 1919, 0)]);
    up(&mut st, &d, Some(&edp()), 0);
    // the next touch uses the new mapping
    let v = down(&mut st, &d, Some(&edp()), 0, 2, 0, 0);
    assert_eq!(v.last(), Some(&Event::MouseDown(0, 0)));
}

#[test]
fn several_fingers_the_first_drives_the_pointer() {
    let d = usb_dev();
    let mut st = InputState::new(4480, 1600);
    let t = Some(&dp4());
    let a = down(&mut st, &d, t, 0, 1, 0, 0);
    assert_eq!(a.last(), Some(&Event::MouseDown(2560, 0)));
    // a second finger in slot 1 moves nothing and clicks nothing
    assert!(down(&mut st, &d, t, 1, 2, 32767, 32767).is_empty());
    // the first finger moves
    let mut v = Vec::new();
    for r in [ev(EV_ABS, SLOT, 0), ev(EV_ABS, X, 32767), ev(EV_SYN, 0, 0)] {
        v.extend(st.feed_touch(r, &d, t).events);
    }
    assert_eq!(v, vec![Event::MouseMove(2560 + 1919, 0)]);
    // lifting the second finger is silent, lifting the first ends the touch
    assert!(up(&mut st, &d, t, 1).is_empty());
    assert_eq!(up(&mut st, &d, t, 0), vec![Event::MouseUp(2560 + 1919, 0)]);
}

#[test]
fn a_single_touch_device_uses_abs_x_y_and_btn_touch() {
    let d = TouchDev { mt: false, x: (0, 4095), y: (0, 4095), ..usb_dev() };
    let mut st = InputState::new(4480, 1600);
    let mut v = Vec::new();
    for r in [ev(EV_KEY, 0x14a, 1), ev(EV_ABS, 0, 4095), ev(EV_ABS, 1, 4095), ev(EV_SYN, 0, 0), ev(EV_KEY, 0x14a, 0), ev(EV_SYN, 0, 0)] {
        v.extend(st.feed_touch(r, &d, Some(&dp4())).events);
    }
    assert_eq!(v, vec![Event::MouseMove(4479, 1079), Event::MouseDown(4479, 1079), Event::MouseUp(4479, 1079)]);
}

#[test]
fn no_display_for_the_device_sends_nothing_and_unplugging_lifts_the_finger() {
    let d = usb_dev();
    let mut st = InputState::new(4480, 1600);
    assert!(down(&mut st, &d, None, 0, 1, 100, 100).is_empty(), "no owner display: no event, no panic");
    assert!(up(&mut st, &d, None, 0).is_empty());
    // a finger down, then the device is unplugged: the touch ends
    down(&mut st, &d, Some(&dp4()), 0, 3, 0, 0);
    assert_eq!(st.touch_gone(&d.key), vec![Event::MouseUp(2560, 0)]);
    assert!(st.touch_gone(&d.key).is_empty(), "gone twice is harmless");
}

