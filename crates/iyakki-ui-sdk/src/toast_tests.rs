//! F-SDK-602: toasts, the status line and the tooltip: the queue of three and the heartbeat's timeout (no sleeps), drawn at the five sizes and text 1x
//! and 3x, a tap on a toast, hover through `Host` for the tooltip, a long press by finger, and the proof that none of them takes input.

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Phase, UiEvent};
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, Op};
use crate::look::Look;
use crate::toast::*;
use crate::widgetcheck_tests::*;

fn draw_toasts(t: &Toasts, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

#[test]
fn a_toast_stays_for_its_heartbeats_and_then_goes_by_itself() {
    let mut t = Toasts::new(500);
    t.push_for("Saved", Kind::Good, 3);
    assert_eq!(t.texts(), vec!["Saved".to_string()]);
    assert!(!t.tick() && !t.tick());
    assert!(t.tick(), "the third heartbeat takes it away and says the picture changed");
    assert!(t.is_empty());
    assert!(!t.tick(), "nothing to change when nothing shows");
    t.push("Default", Kind::Info);
    for _ in 0..TOAST_TICKS - 1 {
        t.tick();
    }
    assert_eq!(t.len(), 1);
    t.tick();
    assert_eq!(t.len(), 0);
    t.push("Broke", Kind::Error);
    for _ in 0..TOAST_TICKS {
        t.tick();
    }
    assert_eq!(t.len(), 1, "an error stays twice as long");
    for _ in 0..ERROR_TICKS - TOAST_TICKS {
        t.tick();
    }
    assert!(t.is_empty());
}

#[test]
fn at_most_three_show_the_oldest_goes_and_the_same_words_start_the_time_over() {
    let mut t = Toasts::new(500);
    for w in ["one", "two", "three", "four", "five"] {
        t.push(w, Kind::Info);
    }
    assert_eq!(t.texts(), vec!["three", "four", "five"]);
    assert_eq!(MAX_TOASTS, 3);
    t.push_for("three", Kind::Info, 1);
    assert_eq!(t.len(), 3, "the same words are not a fourth");
    t.tick();
    assert_eq!(t.texts(), vec!["four", "five"], "the refreshed one has the one heartbeat it was given");
    t.push("", Kind::Info);
    t.push("  \n ", Kind::Warn);
    assert_eq!(t.len(), 2, "empty words show nothing");
    t.push("a\u{7}b", Kind::Info);
    assert!(t.texts().contains(&"a b".to_string()), "control characters are spaces");
    t.clear();
    assert!(t.is_empty());
}

#[test]
fn every_toast_is_drawn_named_inside_the_area_and_big_enough_at_every_size() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut t = Toasts::new(500);
            t.push("Saved the settings", Kind::Good);
            t.push("The network is slow and the answer took longer than it should, so the words here are long enough to wrap onto more lines than one", Kind::Warn);
            t.push("Could not reach the model", Kind::Error);
            let d = draw_toasts(&t, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            let area = Rect::new(0.0, 0.0, w, h);
            let n = check_hits(&d, area, &m, "toasts");
            assert!(n >= 1 && n <= 3, "{n} at {w}x{h} text {s}");
            check_ink_inside(&d, area, "toasts");
            for (r, hit) in hits(&d) {
                assert_eq!(hit.role, Role::Text);
                assert!(r.h >= m.min_target() - 0.5, "a toast can be tapped away with a finger: {r:?}");
            }
            assert!(d.a11y().iter().any(|n| n.name == "Error: Could not reach the model"));
        }
    }
}

#[test]
fn a_tap_on_a_toast_puts_it_away_and_only_it_and_a_foreign_action_is_not_ours() {
    let mut t = Toasts::new(500);
    t.push("first", Kind::Info);
    t.push("second", Kind::Good);
    let d = draw_toasts(&t, 800.0, 480.0, false, 1.0);
    let a = action_named(&d, "first");
    assert!(t.owns(a) && !t.owns(499) && !t.owns(503));
    assert!(t.action(a));
    assert_eq!(t.texts(), vec!["second"]);
    assert!(!t.action(7), "not ours");
    assert!(t.action(502), "ours but empty: nothing to remove, no panic");
    assert_eq!(t.len(), 1);
}

#[test]
fn nothing_is_drawn_for_an_empty_queue_and_the_stack_sits_at_the_bottom_newest_lowest() {
    let t = Toasts::new(500);
    assert!(hits(&draw_toasts(&t, 800.0, 480.0, false, 1.0)).is_empty());
    let mut t = Toasts::new(500);
    t.push("older", Kind::Info);
    t.push("newer", Kind::Info);
    let d = draw_toasts(&t, 800.0, 480.0, false, 1.0);
    let (a, b) = (hit_named(&d, "older").0, hit_named(&d, "newer").0);
    assert!(b.y > a.y && b.bottom() <= 480.0 && a.bottom() <= b.y);
}

#[test]
fn a_tiny_area_draws_what_fits_and_never_outside() {
    let mut t = Toasts::new(500);
    for w in ["a", "b", "c"] {
        t.push(w, Kind::Info);
    }
    for (w, h) in [(40.0, 30.0), (320.0, 90.0), (0.0, 0.0)] {
        let d = draw_toasts(&t, w, h, true, 3.0);
        for (r, _) in hits(&d) {
            assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{r:?} in {w}x{h}");
        }
    }
}

#[test]
fn the_status_line_keeps_its_room_and_goes_by_itself() {
    let mut s = StatusLine::new(600);
    let m = metrics(800.0, 480.0, false, 1.0);
    let room = Rect::new(10.0, 10.0, 400.0, StatusLine::room(&m));
    let blank = record(800.0, 480.0, false, 1.0, &mut |c, th, m, _| s.draw(c, th, m, room));
    assert!(blank.ops.is_empty(), "an empty line draws nothing and moves nothing");
    s.set_for("Saved", Kind::Good, 2);
    assert_eq!(s.text(), "Saved");
    let shown = record(800.0, 480.0, false, 1.0, &mut |c, th, m, _| s.draw(c, th, m, room));
    let (r, hit) = hit_named(&shown, "Done: Saved");
    assert_eq!((hit.role, hit.action), (Role::Text, 600));
    assert!(r.x >= room.x && r.right() <= room.right() + 0.5);
    assert!(!s.tick());
    assert!(s.tick(), "told when it went");
    assert_eq!(s.text(), "");
    assert!(!s.tick());
    s.set("", Kind::Info);
    assert_eq!(s.text(), "");
    s.set("Again", Kind::Info);
    s.clear();
    assert_eq!(s.text(), "");
    s.set_for("x", Kind::Error, 0);
    assert_eq!(s.text(), "x", "at least one heartbeat");
}

#[test]
fn a_long_status_line_is_cut_to_its_room_at_every_size() {
    for (w, h, touch) in SIZES {
        for sc in SCALES {
            let mut s = StatusLine::new(600);
            s.set("An answer that is far too long for the room it was given, and goes on and on and on and on and on", Kind::Warn);
            let d = record(w, h, touch, sc, &mut |c, th, m, r| s.draw(c, th, m, Rect::new(r.x + 4.0, r.y + 4.0, (r.w - 8.0).max(0.0), StatusLine::room(m))));
            let m = metrics(w, h, touch, sc);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "status line");
        }
    }
}

fn tips() -> Tooltip {
    let mut t = Tooltip::new();
    t.tip(2, "Opens the model list");
    t.tip(3, "");
    t
}

#[test]
fn the_tooltip_shows_after_the_pointer_rests_and_goes_when_it_moves_on() {
    let mut t = tips();
    t.update(Some(2), Some((50.0, 50.0)));
    for _ in 0..TIP_DELAY - 1 {
        assert!(!t.tick());
    }
    assert_eq!(t.shown(), None);
    assert!(t.tick(), "it appears on the heartbeat that completes the rest");
    assert_eq!(t.shown().map(|s| s.0), Some("Opens the model list"));
    // moving a little over the same control keeps it, moving to another control hides it
    t.update(Some(2), Some((60.0, 55.0)));
    assert!(t.shown().is_some());
    t.update(Some(9), Some((90.0, 55.0)));
    assert_eq!(t.shown(), None);
    t.update(Some(2), Some((90.0, 55.0)));
    assert_eq!(t.shown(), None, "the rest starts again");
    t.update(Some(2), None);
    t.update(Some(3), Some((1.0, 1.0)));
    for _ in 0..TIP_DELAY * 2 {
        t.tick();
    }
    assert_eq!(t.shown(), None, "a control with no words has no tooltip");
    t.update(None, Some((1.0, 1.0)));
    for _ in 0..TIP_DELAY * 2 {
        t.tick();
    }
    assert_eq!(t.shown(), None);
}

#[test]
fn a_long_press_shows_the_tip_for_a_while_and_a_hide_or_the_time_takes_it_away() {
    let mut t = tips();
    t.peek(9, (5.0, 5.0));
    assert_eq!(t.shown(), None, "no words, nothing to show");
    t.peek(2, (20.0, 20.0));
    assert!(t.shown().is_some());
    for _ in 0..TIP_PEEK - 1 {
        t.tick();
    }
    assert!(t.shown().is_some());
    assert!(t.tick());
    assert_eq!(t.shown(), None);
    t.peek(2, (20.0, 20.0));
    t.hide();
    assert_eq!(t.shown(), None);
    t.tip(2, "");
    t.peek(2, (1.0, 1.0));
    assert_eq!(t.shown(), None, "a removed tip is gone");
}

#[test]
fn the_tooltip_bubble_stays_inside_the_pane_at_every_size_and_has_no_hit_region() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            for at in [(1.0, 1.0), (w - 2.0, 1.0), (1.0, h - 2.0), (w - 2.0, h - 2.0), (w / 2.0, h / 2.0)] {
                let mut t = tips();
                t.tip(2, "A tip that is long enough to wrap into a few lines when the room is narrow, and then some more words after that");
                t.peek(2, at);
                let d = record(w, h, touch, s, &mut |c, th, m, r| {
                    let used = t.draw(c, th, m, r).expect("drawn");
                    assert!(used.x >= -0.5 && used.y >= -0.5 && used.right() <= w + 0.5 && used.bottom() <= h + 0.5, "{used:?} in {w}x{h} text {s}");
                });
                check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "tooltip");
                assert!(hits(&d).is_empty(), "a tooltip takes no press");
            }
        }
    }
    let mut none = Tooltip::new();
    record(300.0, 200.0, false, 1.0, &mut |c, th, m, r| assert!(none.draw(c, th, m, r).is_none()));
    let _ = &mut none;
}

/// An app with two buttons and a tooltip that follows the host's hover.
struct Tipped {
    tip: Tooltip,
    actions: Vec<u32>,
    keys: usize,
}

impl UiApp for Tipped {
    fn id(&self) -> &'static str {
        "tipped"
    }
    fn title(&self) -> String {
        "Tipped".into()
    }
    fn wants_hover(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => {
                self.tip.follow(cx);
                self.tip.tick();
            }
            UiEvent::Action(a) => {
                self.actions.push(*a);
                self.tip.hide();
            }
            UiEvent::Key(_) | UiEvent::Text(_) => self.keys += 1,
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "Models", Role::Button));
        c.hit(Rect::new(150.0, 10.0, 100.0, 40.0), Hit::new(3, "Other", Role::Button));
        self.tip.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
    }
}

fn host() -> Host<Tipped> {
    let mut tip = Tooltip::new();
    tip.tip(2, "Opens the model list");
    let mut h = Host::new(Tipped { tip, actions: Vec::new(), keys: 0 }, Look::default(), Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.record();
    h
}

#[test]
fn the_host_hover_drives_the_tooltip_and_a_press_through_it_still_reaches_the_control() {
    let mut h = host();
    h.mouse(30.0, 30.0, Phase::Move, 10);
    let mut seen_at = None;
    for i in 0..=TIP_DELAY {
        h.tick(100 + i as u64);
        if h.app.tip.shown().is_some() && seen_at.is_none() {
            seen_at = Some(i);
        }
    }
    assert_eq!(seen_at, Some(TIP_DELAY - 1), "after the delay, not before");
    let frame = h.record();
    assert!(frame.ops.iter().any(|o| matches!(o, Op::Text { .. })), "the bubble was drawn");
    assert_eq!(frame.ops.iter().filter(|o| matches!(o, Op::Hit(..))).count(), 2, "only the two buttons have regions: the bubble has none");
    // pressing where the bubble is still presses the control under it: the tip never takes a press
    let bubble = h.app.tip.shown().map(|(_, at)| at).unwrap();
    h.mouse(30.0, 30.0, Phase::Down, 500);
    h.mouse(30.0, 30.0, Phase::Up, 560);
    assert_eq!(h.app.actions, vec![2], "{bubble:?}");
    assert_eq!(h.app.tip.shown(), None, "the press hid it");
    // moving to the other button: no tip for it, ever
    h.mouse(200.0, 30.0, Phase::Move, 600);
    for i in 0..TIP_DELAY * 2 {
        h.tick(700 + i as u64);
    }
    assert_eq!(h.app.tip.shown(), None);
}

#[test]
fn keys_and_text_pass_a_tooltip_and_a_toast_untouched() {
    let mut h = host();
    h.mouse(30.0, 30.0, Phase::Move, 10);
    for i in 0..TIP_DELAY + 1 {
        h.tick(100 + i as u64);
    }
    assert!(h.app.tip.shown().is_some());
    h.key(crate::event::UiKey::Char('a'), crate::event::Mods::NONE);
    h.event(&UiEvent::Text("hello".into()));
    assert_eq!(h.app.keys, 2, "the app got both while the tip was showing");
    // the toast widgets have no key entry at all: nothing to take a key
    let mut t = Toasts::new(500);
    t.push("x", Kind::Info);
    assert!(!t.action(1));
}
