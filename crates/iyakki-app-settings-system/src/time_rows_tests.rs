//! Settings, Time as groups of rows (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): the facts as rows, the zone, the clock and the network time as
//! groups with a switch where it fits, no row of ten buttons; the old keys stay; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::ports::*;
use crate::time::TimePanel;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn tm(admin: bool) -> (MemTime, H<TimePanel>) {
    let m = MemTime::new(admin);
    let h = host(TimePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn hit(l: &DisplayList, name: &str) -> Option<Role> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then_some(x.role) } else { None })
}

#[test]
fn the_zone_the_clock_and_the_network_time_are_groups_of_rows_with_switches_where_it_fits() {
    let (m, mut h) = tm(true);
    let l = h.record();
    for sw in ["Detect automatically", "Seconds", "Network time"] {
        assert_eq!(hit(&l, sw), Some(Role::Switch), "{sw}: {:?}", names(&l));
    }
    for gone in ["Detect automatically on/off", "Network time on/off"] {
        assert!(!names(&l).iter().any(|n| n == gone), "{gone} is not a loose button any more");
    }
    for row in ["Choose zone", "Time server", "Ask server now", "Detect now"] {
        assert!(names(&l).iter().any(|n| n == row || n.starts_with(&format!("{row}:"))), "{row}: {:?}", names(&l));
    }
    tap(&mut h, "Network time");
    assert!(m.audited().iter().any(|(a, _)| a == "settings.time"), "{:?}", m.audited());
}

#[test]
fn the_time_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(TimePanel::new(Box::new(MemTime::new(true))), size, scale);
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
