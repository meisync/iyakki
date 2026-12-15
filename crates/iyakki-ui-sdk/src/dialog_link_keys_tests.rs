//! F-SDK-3904, second slice (2026-12-02, lane C): Tab walks the links of a rich body of a dialog and Enter keeps the one the keyboard is on for the
//! app (the dialog still opens nothing). The focus ring is links first, then the footer buttons, then the links again. Written before the code
//! (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in modal.rs `Anatomy::link_focus` and the rich-body branch of
//! `anatomy_key`; in richtext.rs `set_focus_link`.

use crate::dialogparts::Footer;
use crate::event::UiKey;
use crate::list::{DisplayList, Op};
use crate::modal::{Dialog, DialogEvent, DialogLink};
use crate::widgetcheck_tests::*;

const B: u32 = 900;
const TEXT: &str = "Read [the guide](https://example.org/guide) first.\n\nThen [this](javascript:alert) one.";

fn dialog() -> Dialog {
    Dialog::with_footer(B, "Help", Footer::Ok).rich(TEXT)
}

fn picture(d: &Dialog) -> DisplayList {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r))
}

fn tab(d: &mut Dialog) -> DialogEvent {
    d.key_mod(UiKey::Tab, false)
}

fn back_tab(d: &mut Dialog) -> DialogEvent {
    d.key_mod(UiKey::Tab, true)
}

#[test]
fn tab_walks_the_links_then_the_footer_and_enter_keeps_the_link_for_the_app() {
    let mut d = dialog();
    let _ = picture(&d);
    tab(&mut d); // footer has one button: Tab goes on to the first link
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "Enter on a link answers nothing");
    assert_eq!(d.take_link(), Some(DialogLink { url: "https://example.org/guide".into(), text: "the guide".into(), web: true, deceptive: false }));
    tab(&mut d); // second link
    d.key(UiKey::Enter);
    assert!(!d.take_link().expect("the second link").web, "an odd scheme is reported as not web");
    tab(&mut d); // past the last link: the footer
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Answer("ok".into()), "the footer's button answers");
}

#[test]
fn shift_tab_walks_back_from_the_footer_to_the_last_link() {
    let mut d = dialog();
    let _ = picture(&d);
    back_tab(&mut d);
    d.key(UiKey::Enter);
    assert_eq!(d.take_link().map(|l| l.text), Some("this".to_string()));
    back_tab(&mut d);
    d.key(UiKey::Enter);
    assert_eq!(d.take_link().map(|l| l.text), Some("the guide".to_string()));
    back_tab(&mut d);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Answer("ok".into()), "back at the footer");
}

#[test]
fn a_rich_body_with_no_link_and_a_busy_dialog_keep_the_old_keys() {
    let mut d = Dialog::with_footer(B, "Help", Footer::YesNo).rich("Just words.");
    let _ = picture(&d);
    tab(&mut d);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Answer("no".into()), "Tab moved to the other button as it always did");
    let mut b = dialog();
    let _ = picture(&b);
    b.set_busy(Some("Working"));
    tab(&mut b);
    b.key(UiKey::Enter);
    assert_eq!(b.take_link(), None);
}

#[test]
fn the_focused_link_has_a_ring_and_the_footer_has_none_while_it_does() {
    let mut d = dialog();
    let rings = |d: &Dialog| picture(d).ops.iter().filter(|o| matches!(o, Op::Outline(..))).count();
    let at_footer = rings(&d);
    tab(&mut d);
    let (links, _) = (hits(&picture(&d)).into_iter().filter(|(_, h)| h.role == crate::canvas::Role::Link).collect::<Vec<_>>(), ());
    let first = links[0].0;
    let ring = picture(&d).ops.iter().find_map(|o| if let Op::Outline(r, ..) = o { (r.x <= first.x + 1.0 && r.right() >= first.right() - 1.0 && r.y <= first.y + 1.0 && r.bottom() >= first.bottom() - 1.0).then_some(*r) } else { None });
    assert!(ring.is_some(), "a ring round the first link");
    assert!(at_footer >= 1);
    assert_eq!(rings(&d), at_footer, "the ring moved from the footer button to the link");
    tab(&mut d);
    tab(&mut d);
    let back = picture(&d).ops.iter().filter(|o| matches!(o, Op::Outline(..))).count();
    assert_eq!(back, at_footer, "and back to the footer after the last link");
}
