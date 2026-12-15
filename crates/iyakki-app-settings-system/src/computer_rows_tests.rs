//! Settings, This computer as groups of rows: each kind of setting is a switch row (per computer or shared), the three actions and the startup-disk actions
//! are rows, the computers seen are rows, no paragraph of help; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::computer::ComputerPanel;
use crate::ports::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn hit(l: &DisplayList, name: &str) -> Option<Role> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then_some(x.role) } else { None })
}

#[test]
fn the_kinds_are_switch_rows_and_the_actions_are_rows_with_no_paragraph_of_help() {
    let m = MemComputer::new(true);
    let mut h = host(ComputerPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert_eq!(hit(&l, "Sound"), Some(Role::Switch), "{:?}", names(&l));
    assert_eq!(hit(&l, "Restart into IYAKKI"), Some(Role::Switch), "{:?}", names(&l));
    for row in ["Copy settings from\u{2026}", "Reset this computer", "Forget a computer\u{2026}", "Start IYAKKI first"] {
        assert!(names(&l).iter().any(|n| n == row), "{row}: {:?}", names(&l));
    }
    assert!(!has_text(&l, "On: this kind of setting is remembered separately for each computer. Off: one value for all of them."), "{:?}", l.texts());
    tap(&mut h, "Sound");
    assert_eq!(m.calls(), vec!["sharing sound=true".to_string()]);
}

#[test]
fn the_computer_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(ComputerPanel::new(Box::new(MemComputer::new(true))), size, scale);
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
