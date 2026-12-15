//! F-SDK-3034 (added 2026-12-02): the tooltip on the cards of the board, not only on the enlarged panel. The pointer is mapped through the scroll offset to the
//! chart rectangle of the card under it. To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-3034.
//! Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::event::{Phase, UiEvent};
use iyakki_ui_sdk::list::{DisplayList, Op};

use super::edit_tests::{has_control, host, host_at};

/// The centre of the control with this name.
fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

/// The words of the tooltip, if one is drawn.
fn tip(l: &DisplayList) -> Option<String> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name == "Value under the pointer").then(|| hit.value.clone()) } else { None })
}

fn cards(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().filter(|n| n.name.starts_with("Panel ")).map(|n| n.name.clone()).collect()
}

#[test]
fn a_card_of_the_board_gives_the_number_under_the_pointer_and_nothing_between_cards() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    assert!(h.wants_hover(), "the board asks for pointer moves now");
    let l = h.record();
    let first = cards(&l).first().cloned().expect("a card");
    let (x, y) = centre(&l, &first);
    h.mouse(x, y, Phase::Move, 10);
    let t = tip(&h.record()).unwrap_or_else(|| panic!("no tooltip over {first}: {:?}", cards(&h.record())));
    assert!(t.contains("user ") && t.contains("system ") && t.contains('%'), "{t}");
    // a corner of the pane is over no card
    h.mouse(2.0, 2.0, Phase::Move, 20);
    assert!(tip(&h.record()).is_none());
    // the pointer leaving the card takes the tooltip away (no stale one)
    h.mouse(x, y, Phase::Move, 30);
    assert!(tip(&h.record()).is_some());
    h.mouse(2.0, 2.0, Phase::Move, 40);
    assert!(!has_control(&h.record(), "Value under the pointer"));
}

#[test]
fn after_the_board_is_scrolled_the_tooltip_belongs_to_the_card_now_under_the_pointer() {
    let mem = MemDash::demo();
    // a short window: the cards stack and the board scrolls, so a card far down has to be reached through the offset
    let mut h = host_at(&mem, 360, 330);
    h.app.open("this-computer");
    // walk the board down a notch at a time; at each stop hover the centre of every card in view and remember what each said
    let mut said: Vec<(String, Option<String>)> = Vec::new();
    for step in 0..40u64 {
        let l = h.record();
        for card in cards(&l) {
            let (x, y) = centre(&l, &card);
            h.mouse(x, y, Phase::Move, 1000 + step * 10);
            said.push((card, tip(&h.record())));
        }
        h.event(&UiEvent::Wheel(-1));
    }
    let named = |n: &str| said.iter().filter(|s| s.0 == format!("Panel {n}")).filter_map(|s| s.1.clone()).collect::<Vec<_>>();
    // the first card speaks of user and system load wherever it is scrolled to
    assert!(named("CPU").iter().all(|t| t.contains("user ")) && !named("CPU").is_empty(), "{said:?}");
    // a card further down spoke too, in its own words, once the offset was in play
    let others: Vec<&String> = said.iter().filter(|s| s.0 != "Panel CPU").filter_map(|s| s.1.as_ref()).collect();
    assert!(!others.is_empty(), "a card below the first gave a tooltip after scrolling: {said:?}");
    assert!(others.iter().all(|t| !t.contains("user ")), "a later card never speaks with the first card's words: {others:?}");
}
