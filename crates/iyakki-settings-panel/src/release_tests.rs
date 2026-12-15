//! KI-12406: every row that changes a setting at one touch (a switch, and a row that steps through its choices like 12/24 hour) answers at the release of a
//! short press, so a swipe that starts on it scrolls the page and changes nothing. A row that only opens something keeps answering at the press.

use crate::cards::Ink;
use crate::rows::{draw, Control, Group, Row};
use iyakki_ui_sdk::list::{ListCanvas, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::size::Metrics;

#[test]
fn a_row_that_steps_through_choices_answers_at_the_release_like_a_switch_and_a_row_that_opens_a_page_does_not() {
    let (th, m) = (Look::default().theme, Metrics::new(800.0, 480.0, 1.0, 1.0, false));
    let mut c = ListCanvas::new(800.0, 480.0);
    let g = Group::new("Clock", vec![Row::new("12/24 hour", "", Control::Choice("12-hour".into()), 1), Row::new("Smooth scrolling", "", Control::Switch(true), 2), Row::new("More", "", Control::Chevron, 3)]);
    draw(Ink { th: &th, m: &m }, &mut c, 0.0, 0.0, 700.0, &g);
    let l = c.finish();
    let rel = |n: &str| l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == n).then_some(h.role == iyakki_ui_sdk::canvas::Role::Switch || h.state & iyakki_ui_sdk::canvas::Hit::RELEASE != 0) } else { None }).unwrap_or_else(|| panic!("no {n}"));
    assert!(rel("Smooth scrolling"), "a switch row waits for the release");
    assert!(rel("12/24 hour"), "a choice row that steps on a touch waits for the release");
    assert!(!rel("More"), "a row that opens a page answers as before");
}
