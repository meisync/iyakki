//! F-SDK-870 (lane sdk-text, 2026-12-05): the body of a dialog with a long message scrolls by the wheel, by a trackpad's single steps with empty ones
//! between, by a finger's drag and by the keys (Page Up, Page Down, Home, End), at the three window sizes and at text 3x; a message that fits does not
//! move. Every dialog of the 15 Settings pages is this one widget, so this is the shared half of the per-page check (no page was opened here). To
//! remove: this file and its `mod` line in lib.rs.

use crate::dialogparts::Footer;
use crate::event::{Gesture, UiKey};
use crate::list::{DisplayList, Op};
use crate::modal::Dialog;
use crate::widgetcheck_tests::*;

fn message() -> String {
    (0..60).map(|i| format!("Line {i:02} of a long message that the person has to scroll to read.")).collect::<Vec<_>>().join("\n")
}

fn dialog() -> Dialog {
    Dialog::with_footer(940, "Details", Footer::Ok).text(&message())
}

/// The lines of the message that are wholly inside the clip they are drawn in (what the person can read), sorted.
fn shown(d: &Dialog, w: f32, h: f32, s: f32) -> Vec<String> {
    let dl: DisplayList = record(w, h, false, s, &mut |c, th, m, r| d.draw(c, th, m, r));
    let mut clips: Vec<crate::geom::Rect> = Vec::new();
    let mut v = Vec::new();
    for o in &dl.ops {
        match o {
            Op::PushClip(r) => clips.push(*r),
            Op::PopClip => {
                clips.pop();
            }
            Op::Text { y, size, text, .. } | Op::TextEx { y, size, text, .. } if text.starts_with("Line ") => {
                if clips.last().is_none_or(|c| *y >= c.y - 0.5 && *y + *size <= c.bottom() + 0.5) {
                    v.push(text.clone());
                }
            }
            _ => {}
        }
    }
    v.sort();
    v
}

const SIZES_SCALES: [(f32, f32, f32); 4] = [(360.0, 640.0, 1.0), (800.0, 480.0, 1.0), (1280.0, 720.0, 1.0), (800.0, 480.0, 3.0)];

#[test]
fn a_long_message_scrolls_by_wheel_and_by_a_trackpads_single_steps() {
    for (w, h, s) in SIZES_SCALES {
        let mut d = dialog();
        let first = shown(&d, w, h, s);
        assert!(!first.is_empty() && d.body_scrolls(), "{w}x{h} text {s}: the message is taller than its window");
        assert!(!first.iter().any(|l| l.contains("Line 59")), "{w}x{h} text {s}: the end is out of sight at the start");
        // the trackpad: a single step, then an empty one, many times; the end is reached
        let mut steps = 0;
        while d.wheel(-1) && steps < 20_000 {
            d.wheel(0);
            steps += 1;
        }
        assert!(steps > 3 && steps < 20_000, "{w}x{h} text {s}: the end came after {steps} single steps");
        let end = shown(&d, w, h, s);
        assert!(end.iter().any(|l| l.contains("Line 59")), "{w}x{h} text {s}: single steps reach the end: {end:?}");
        assert_ne!(first, end);
        // an empty step moves nothing
        let before = shown(&d, w, h, s);
        d.wheel(0);
        assert_eq!(shown(&d, w, h, s), before, "an empty step does not scroll");
        // back to the top by the wheel
        while d.wheel(1) {}
        assert_eq!(shown(&d, w, h, s), first, "{w}x{h} text {s}: the wheel goes back up to the start");
    }
}

#[test]
fn a_long_message_scrolls_by_a_fingers_drag_and_by_the_page_keys() {
    for (w, h, s) in SIZES_SCALES {
        let mut d = dialog();
        let first = shown(&d, w, h, s);
        d.gesture(&Gesture::DragStart { x: w / 2.0, y: h / 2.0 });
        d.gesture(&Gesture::Drag { dx: 0.0, dy: -120.0 });
        d.gesture(&Gesture::DragEnd { dx: 0.0, dy: -120.0 });
        let dragged = shown(&d, w, h, s);
        assert_ne!(dragged, first, "{w}x{h} text {s}: a finger drawn up moves the message up");
        d.key(UiKey::Home);
        assert_eq!(shown(&d, w, h, s), first, "{w}x{h} text {s}: Home is the start");
        d.key(UiKey::PageDown);
        let page = shown(&d, w, h, s);
        assert_ne!(page, first, "{w}x{h} text {s}: Page Down moves a page");
        d.key(UiKey::PageUp);
        assert_eq!(shown(&d, w, h, s), first, "{w}x{h} text {s}: and Page Up comes back");
        d.key(UiKey::End);
        assert!(shown(&d, w, h, s).iter().any(|l| l.contains("Line 59")), "{w}x{h} text {s}: End is the end");
    }
}

#[test]
fn a_short_message_does_not_move() {
    let mut d = Dialog::with_footer(941, "Short", Footer::Ok).text("Line 00 only.");
    let first = shown(&d, 800.0, 480.0, 1.0);
    assert!(!d.body_scrolls());
    d.wheel(-5);
    d.key(UiKey::PageDown);
    d.gesture(&Gesture::Drag { dx: 0.0, dy: -80.0 });
    assert_eq!(shown(&d, 800.0, 480.0, 1.0), first);
}
