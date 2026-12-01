//! F-SDK-601 by finger: raw touch sequences through `Host` into a `MultiLine` (tap to focus and place the caret, drag to scroll the lines, long press to
//! pick a word), the keyboard flag, and `touchcheck::assert_touchable` over an app that holds one; five sizes, touch metrics, text 1x and 3x.

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::{Gesture, UiEvent};
use crate::geom::Rect;
use crate::multiline::*;
use crate::touch_support_tests::*;
use crate::touchcheck::assert_touchable;

const BASE: u32 = 900;

fn make(text: &str) -> MultiLine {
    let mut t = MultiLine::new(BASE, "Message");
    t.set(text);
    t.set_max(300);
    t
}

fn on(t: &mut MultiLine, ev: &UiEvent) {
    t.event(ev);
}

fn paint(t: &mut MultiLine, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let m = cx.metrics();
    let hh = t.height(c, &m, w - 16.0).min(h - 16.0);
    t.draw(c, cx.colors(), &m, Rect::new(8.0, 8.0, w - 16.0, hh));
}

fn rig(text: &str, cfg: (f32, f32, f32)) -> Rig<MultiLine> {
    Rig::new(make(text), on, paint, |t| t.wants_keyboard(), cfg)
}

#[test]
fn a_tap_gives_the_box_the_focus_and_the_keyboard_and_text_from_the_keyboard_goes_in() {
    for cfg in configs() {
        let mut r = rig("hello", cfg);
        assert!(!r.h.wants_keyboard());
        r.tap_named("Message");
        assert!(r.h.wants_keyboard(), "{cfg:?}");
        assert!(r.h.hover().at.is_none());
        r.h.app.s.event(&UiEvent::Text(" world".into()));
        r.redraw();
        assert!(r.s().text().ends_with("world"), "{cfg:?}");
        assert!(r.has("Message"));
    }
}

#[test]
fn a_tap_inside_the_text_puts_the_caret_there_and_a_tap_far_right_puts_it_at_the_line_end() {
    for cfg in configs() {
        let mut r = rig("hello", cfg);
        let (x, y) = r.at("Message");
        r.tap(x, y);
        assert_eq!(r.s().caret(), 5, "the middle of a wide box is past the short text {cfg:?}");
        let rect = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.name == "Message").then_some(*rc) } else { None }).unwrap();
        r.tap(rect.x + 2.0, y);
        assert_eq!(r.s().caret(), 0, "{cfg:?}");
    }
}

#[test]
fn a_drag_scrolls_the_lines_chooses_nothing_and_moves_no_caret() {
    for cfg in configs() {
        let mut r = rig(&vec!["row"; 30].join("\n"), cfg);
        let caret = r.s().caret();
        let top = r.s().top_line();
        assert!(top > 0, "the caret is at the end of a long text {cfg:?}");
        let (x, y) = r.at("Message");
        r.drag((x, y), (x, y + 400.0));
        assert!(r.s().top_line() < top, "pulling down shows earlier lines {cfg:?}");
        assert_eq!(r.s().caret(), caret, "{cfg:?}");
        assert!(r.s().selection().is_none());
        assert!(!r.gestures().iter().any(|g| matches!(g, Gesture::Tap { .. })), "a drag is no tap {cfg:?}");
    }
}

#[test]
fn a_long_press_on_a_word_selects_it() {
    for cfg in configs() {
        let mut r = rig("alpha", cfg);
        let rect = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.name == "Message").then_some(*rc) } else { None }).unwrap();
        r.long_press(rect.x + 3.0, rect.y + 10.0);
        assert_eq!(r.s().selected_text().as_deref(), Some("alpha"), "{cfg:?}");
    }
}

struct Composer(MultiLine);

impl UiApp for Composer {
    fn id(&self) -> &'static str {
        "composer"
    }
    fn title(&self) -> String {
        "Composer".into()
    }
    fn wants_keyboard(&self) -> bool {
        self.0.wants_keyboard()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        self.0.event(ev);
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        paint(&mut self.0, c, cx)
    }
}

#[test]
fn touchcheck_taps_every_control_of_the_box_empty_full_and_with_a_notice() {
    assert!(assert_touchable(&|| Composer(make(""))) >= 10);
    assert!(assert_touchable(&|| Composer(make("a\nb\nc\nd\ne"))) >= 10);
    assert!(assert_touchable(&|| Composer(make(&"z".repeat(400)))) >= 20, "the notice region is tapped too");
}
