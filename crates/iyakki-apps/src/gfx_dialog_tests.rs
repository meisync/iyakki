//! F-SDK-811b: the Material dialog on a pixel-toolkit page (`GfxCards`): drawn with its scrim and buttons, answered by an `Event::Row`, kept until its
//! exit is over after the answer, and never swallowing a tap while it fades.

use crate::gfx_dialog::{set_test_clock, GfxCards};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, R};

const BASE: u32 = 70_000;

fn page() -> Gfx {
    let mut g = Gfx::new(800, 480);
    g.clear([30, 40, 60, 255]);
    g
}

fn cards() -> GfxCards {
    let mut c = GfxCards::default();
    c.show(Dialog::new(BASE, "Open it?", "Nothing is opened before you say yes.", &["Close", "Copy address"]));
    c
}

fn drawn(c: &mut GfxCards) -> Gfx {
    let mut g = page();
    c.draw(&mut g, R::new(0.0, 0.0, 800.0, 480.0), 1.0);
    g
}

fn same_as_blank(g: &Gfx) -> bool {
    g.rgba() == page().rgba()
}

fn row_hits(g: &Gfx) -> usize {
    g.hits.iter().filter(|h| matches!(h.ev, Event::Row(n) if n >= BASE as usize)).count()
}

#[test]
fn a_shown_card_dims_the_page_draws_its_title_and_registers_its_buttons() {
    set_test_clock(Some(1_000));
    let mut c = cards();
    let _first = drawn(&mut c); // the entry transition starts here
    set_test_clock(Some(5_000));
    let g = drawn(&mut c);
    assert!(!same_as_blank(&g), "the card is drawn");
    // the scrim dims the corner of the page that is not under the panel
    let i = ((470 * 800 + 790) * 4) as usize;
    assert!(u32::from(g.rgba()[i]) + u32::from(g.rgba()[i + 1]) + u32::from(g.rgba()[i + 2]) < 30 + 40 + 60, "the page behind is dimmed");
    assert!(row_hits(&g) >= 2, "the buttons (and the scrim) are hit areas: {}", row_hits(&g));
    set_test_clock(None);
}

#[test]
fn a_button_press_answers_and_the_card_is_kept_until_its_exit_is_over() {
    set_test_clock(Some(1_000));
    let mut c = cards();
    let _ = drawn(&mut c);
    set_test_clock(Some(2_000));
    let _ = drawn(&mut c);
    // the buttons are the actions after the backdrop: the second button is base + 2
    assert_eq!(c.event(&Event::Row(BASE as usize + 2)), Some(DialogEvent::Button(1)), "the second button answers 1");
    assert!(!c.is_live() && c.is_fading(), "answered: no longer live, still fading");
    set_test_clock(Some(2_050));
    let g = drawn(&mut c);
    assert!(!same_as_blank(&g), "the card is still drawn a moment after the answer");
    assert_eq!(row_hits(&g), 0, "a fading card takes no tap");
    assert!(c.is_fading());
    set_test_clock(Some(7_000));
    let g = drawn(&mut c);
    assert!(same_as_blank(&g), "after its exit the card is gone and the page is as it was");
    assert!(!c.is_fading());
    set_test_clock(None);
}

#[test]
fn an_event_that_is_not_the_cards_is_not_consumed_and_a_card_that_is_closed_asks_nothing() {
    set_test_clock(Some(1_000));
    let mut c = cards();
    let _ = drawn(&mut c);
    assert_eq!(c.event(&Event::Tick), None, "a heartbeat is not for the card");
    assert!(c.is_live());
    c.close();
    assert!(!c.is_live() && c.is_fading(), "closed from outside (a key of the app): it fades too");
    assert_eq!(c.event(&Event::Row(BASE as usize)), None, "nothing is answered after it");
    set_test_clock(None);
}

#[test]
fn a_card_that_was_never_drawn_is_dropped_at_once() {
    set_test_clock(Some(1_000));
    let mut c = cards();
    c.close();
    assert!(!c.is_live() && !c.is_fading());
    set_test_clock(None);
}
