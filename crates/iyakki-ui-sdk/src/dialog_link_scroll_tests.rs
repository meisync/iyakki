//! F-SDK-3904 (lane sdk-text, 2026-12-05): when the keyboard walks to a link of a long rich body that is out of the window, the body scrolls it into
//! view in the same frame (the walk used to put the ring on a link nobody could see). Written before the code (TDD-RULE). To remove: this file,
//! its `mod` line in lib.rs, `RichText::link_span` and the follow of `link_focus` in `modal_draw.rs` (`draw_body`).

use crate::canvas::Role;
use crate::dialogparts::Footer;
use crate::event::UiKey;
use crate::list::DisplayList;
use crate::modal::Dialog;
use crate::widgetcheck_tests::*;

fn long_text() -> String {
    let mut s = String::from("Start [first link](https://example.org/a) here.\n\n");
    for i in 0..30 {
        s.push_str(&format!("Paragraph {i} has some words that take a line or two of the body.\n\n"));
    }
    s.push_str("End [last link](https://example.org/z) there.");
    s
}

fn dialog() -> Dialog {
    Dialog::with_footer(930, "Help", Footer::Ok).rich(&long_text())
}

fn draw(d: &Dialog, w: f32, h: f32, scale: f32) -> DisplayList {
    unscrolled(&record(w, h, false, scale, &mut |c, th, m, r| d.draw(c, th, m, r)))
}

fn link_named(dl: &DisplayList, name: &str) -> bool {
    hits(dl).iter().any(|(_, h)| h.role == Role::Link && h.name == name)
}

#[test]
fn shift_tab_to_the_last_link_of_a_long_body_scrolls_it_into_view_in_the_same_frame() {
    for (w, h, s) in [(800.0f32, 480.0f32, 1.0f32), (360.0, 640.0, 1.0), (800.0, 480.0, 3.0)] {
        let mut d = dialog();
        let first = draw(&d, w, h, s);
        assert!(link_named(&first, "first link"), "{w}x{h} text {s}: the first link is in view at the start");
        assert!(!link_named(&first, "last link"), "{w}x{h} text {s}: the last link is below the window at the start (else this proves nothing)");
        d.key_mod(UiKey::Tab, true); // footer -> last link
        let next = draw(&d, w, h, s);
        assert!(link_named(&next, "last link"), "{w}x{h} text {s}: the link the keyboard is on is in view in the first frame after the move");
        assert!(d.body_scrolls());
    }
}

#[test]
fn walking_on_to_the_footer_and_back_to_the_first_link_scrolls_back() {
    let mut d = dialog();
    let _ = draw(&d, 800.0, 480.0, 1.0);
    d.key_mod(UiKey::Tab, true);
    assert!(link_named(&draw(&d, 800.0, 480.0, 1.0), "last link"));
    d.key_mod(UiKey::Tab, true); // previous link: the first one
    let back = draw(&d, 800.0, 480.0, 1.0);
    assert!(link_named(&back, "first link"), "the body followed the keyboard back up");
    // and once seen, a second look at the same link does not move the body again
    assert_eq!(hits(&back).len(), hits(&draw(&d, 800.0, 480.0, 1.0)).len());
}
