//! Settings, Battery as one group of rows (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): the charge bar, the three switches as switch rows with a
//! one-line subtitle, the facts as rows; the old keys stay; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::battery::BatteryPanel;
use crate::ports::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn hit(l: &DisplayList, name: &str) -> Option<Role> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then_some(x.role) } else { None })
}

#[test]
fn the_three_switches_are_switch_rows_with_short_titles_and_the_old_sentences_are_gone() {
    let m = MemBattery::new(true);
    let mut h = host(BatteryPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    for sw in ["Show the percentage", "Low battery warnings", "Shut down at the critical level"] {
        assert_eq!(hit(&l, sw), Some(Role::Switch), "{sw}: {:?}", names(&l));
    }
    assert!(!has_text(&l, "The battery icon is always shown; this adds the number beside it. Low"), "{:?}", l.texts());
    assert!(!names(&l).iter().any(|n| n.starts_with("Shut down at the critical level. At 3% on battery")), "the title is not a sentence");
    tap(&mut h, "Shut down at the critical level");
    assert!(!m.now().shutdown && m.audited().iter().any(|(a, d)| a == "settings.battery" && d == "no_shutdown=true"));
}

#[test]
fn the_battery_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(BatteryPanel::new(Box::new(MemBattery::new(true))), size, scale);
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
