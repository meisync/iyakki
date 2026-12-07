//! Settings, Startup as cards (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): one card per service with its state in words, Retry on a failed one and
//! Open its page on one that has a page, each acting on ITS card; no bar of three buttons that act on a chosen row; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::ports::*;
use crate::startup::StartupPanel;
use iyakki_settings_panel::cards::control_name;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::list::Op;

fn su(m: &MemStartup) -> H<StartupPanel> {
    host(StartupPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn a_service_is_a_card_with_its_state_in_words_and_retry_only_on_a_failed_one() {
    let m = MemStartup::new(true);
    let mut h = su(&m);
    let l = h.record();
    let n = names(&l);
    assert!(n.contains(&control_name("Retry", "Models")), "{n:?}");
    assert!(!n.iter().any(|x| x == "Retry" || x == "Open its page"), "no loose buttons that act on a chosen row: {n:?}");
    assert!(!n.contains(&control_name("Retry", "Network")), "a ready service has no Retry");
    assert!(has_text(&l, "failed") && has_text(&l, "ready") && has_text(&l, "the model folder is missing"), "{:?}", l.texts());
}

#[test]
fn a_button_of_a_card_acts_on_its_own_service_whichever_has_the_focus() {
    let m = MemStartup::new(true);
    let mut h = su(&m);
    tap(&mut h, &control_name("Retry", "Models"));
    assert_eq!(m.log(), vec!["retry models".to_string()]);
    tap(&mut h, &control_name("Open its page", "Models"));
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("models".into())));
}

#[test]
fn the_startup_cards_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(StartupPanel::new(Box::new(MemStartup::new(true))), size, scale);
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
