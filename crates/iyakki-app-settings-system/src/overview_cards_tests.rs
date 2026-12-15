//! Settings, Overview: each thing that needs attention is a card with its reason and a Fix it button on its own card, the usual places are one group of rows,
//! three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::overview::OverviewPanel;
use crate::ports::*;
use iyakki_settings_panel::cards::control_name;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::list::Op;

fn two() -> (MemOverview, H<OverviewPanel>) {
    let m = MemOverview::new(true);
    m.set_attention(&[("firewall", "The firewall is open", "Nothing coming in is blocked."), ("time", "The clock looks wrong", "Ask the time server now.")]);
    let h = host(OverviewPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn what_needs_attention_is_a_card_each_with_fix_it_on_its_own_card_and_the_usual_places_are_rows() {
    let (_m, mut h) = two();
    let l = h.record();
    let n = names(&l);
    assert!(n.contains(&control_name("Fix it", "The firewall is open")) && n.contains(&control_name("Fix it", "The clock looks wrong")), "{n:?}");
    assert!(!n.iter().any(|x| x.starts_with("Fix it: ")), "the old long button names are gone: {n:?}");
    assert!(has_text(&l, "Nothing coming in is blocked.") && has_text(&l, "Common things"));
    // the focus is on the first card; the second card's button fixes the second thing
    tap(&mut h, &control_name("Fix it", "The clock looks wrong"));
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("time".into())));
    tap(&mut h, "Bigger text");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("display".into())));
}

#[test]
fn the_overview_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let m = MemOverview::new(true);
            m.set_attention(&[("firewall", "The firewall is open", "Nothing coming in is blocked."), ("time", "The clock looks wrong", "Ask the time server now.")]);
            let mut h = scaled(OverviewPanel::new(Box::new(m)), size, scale);
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}
