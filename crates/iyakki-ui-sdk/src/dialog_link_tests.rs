//! F-SDK-3904: a link in the rich body of a dialog is reported to the app (never opened by the dialog), at three sizes, by a tap, and not while busy.

use crate::canvas::Role;
use crate::dialogparts::Footer;
use crate::modal::{Dialog, DialogEvent, DialogLink};
use crate::widgetcheck_tests::*;

const B: u32 = 900;
const TEXT: &str = "Read [the guide](https://example.org/guide) first.\n\nThen [this](javascript:alert) one.";

fn dialog() -> Dialog {
    Dialog::with_footer(B, "Help", Footer::Ok).rich(TEXT)
}

fn links_of(d: &Dialog, w: f32, h: f32) -> Vec<u32> {
    let dl = record(w, h, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r));
    hits(&dl).into_iter().filter(|(_, h)| h.role == Role::Link).map(|(_, h)| h.action).collect()
}

#[test]
fn a_tap_on_a_link_of_a_rich_body_is_kept_for_the_app_once_and_nothing_is_opened() {
    for (w, h) in [(360.0, 740.0), (800.0, 480.0), (1280.0, 720.0)] {
        let mut d = dialog();
        let links = links_of(&d, w, h);
        assert_eq!(links.len(), 2, "{w}x{h}: both links are drawn as named regions");
        assert!(d.owns(links[0]), "{w}x{h}: the link's action belongs to the dialog");
        assert_eq!(d.action(links[0]), DialogEvent::None, "the dialog itself answers nothing");
        assert_eq!(d.take_link(), Some(DialogLink { url: "https://example.org/guide".into(), text: "the guide".into(), web: true, deceptive: false }));
        assert_eq!(d.take_link(), None, "taken once");
        d.action(links[1]);
        let l = d.take_link().expect("the second link");
        assert!(!l.web, "{w}x{h}: an odd scheme is reported as not web, the app refuses it");
    }
}

#[test]
fn a_busy_dialog_keeps_no_link_a_foreign_action_keeps_none_and_the_buttons_still_answer() {
    let mut d = dialog();
    let links = links_of(&d, 800.0, 480.0);
    d.set_busy(Some("Working"));
    d.action(links[0]);
    assert_eq!(d.take_link(), None);
    let mut d = dialog();
    let _ = links_of(&d, 800.0, 480.0);
    d.action(B + 200);
    assert_eq!(d.take_link(), None);
    assert_eq!(d.key(crate::event::UiKey::Enter), DialogEvent::Answer("ok".into()));
}
