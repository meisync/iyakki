//! Settings, Power as groups of rows (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): the profiles as one group (the chosen one says so), the sleep,
//! lid, button and fan settings as rows with one control each (a value that changes by a touch, a switch), no paragraph on a row; the old keys stay;
//! three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::power::PowerPanel;
use crate::ports::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn pw(m: &MemPower) -> H<PowerPanel> {
    host(PowerPanel::new(Box::new(m.clone())), TALL)
}

fn hit(l: &DisplayList, name: &str) -> Option<(Role, String)> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then(|| (x.role, x.value.clone())) } else { None })
}

#[test]
fn the_settings_are_rows_one_control_each_and_a_switch_is_a_switch() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    let l = h.record();
    for row in ["Sleep when idle", "Closing the lid", "Power button"] {
        assert!(names(&l).iter().any(|n| n == row || n.starts_with(&format!("{row}:"))), "{row}: {:?}", names(&l));
    }
    assert_eq!(hit(&l, "Sleep even while something is running").map(|x| x.0), Some(Role::Switch));
    assert_eq!(hit(&l, "Fan control").map(|x| x.0), Some(Role::Switch));
    assert!(!names(&l).iter().any(|n| n.starts_with("Power profile:")), "a profile is a row of its own, not a sentence: {:?}", names(&l));
    assert!(!has_text(&l, "Never while an install, download, write, job or model is working. Tap to change the time.") || !has_text(&l, "Sleep when idle: after"), "{:?}", l.texts());
    tap(&mut h, "Sleep even while something is running");
    assert!(m.audited().iter().any(|(a, d)| a == "settings.power" && d == "sleep_when_busy=true"));
}

#[test]
fn the_profiles_are_one_group_and_the_chosen_one_says_so() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    let l = h.record();
    assert!(has_text(&l, "Power profile") && has_text(&l, "Chosen"), "{:?}", l.texts());
    let first_other = names(&l).into_iter().find(|n| n != "Power profile" && n.starts_with("Performance")).expect("a profile row");
    tap(&mut h, &first_other);
    assert!(m.audited().iter().any(|(a, _)| a == "settings.power"));
}

#[test]
fn the_power_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(PowerPanel::new(Box::new(MemPower::t2(true))), size, scale);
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
