//! Settings, Host name and Session log in the row style: the name and the kept name are choice rows that open their form, the log's four buttons are rows,
//! no paragraph of help; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::crashlog::CrashPanel;
use crate::hostname::HostNamePanel;
use crate::ports::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn hit(l: &DisplayList, name: &str) -> Option<(Role, String)> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then(|| (x.role, x.value.clone())) } else { None })
}

#[test]
fn the_host_name_is_a_choice_row_that_shows_the_name_and_the_long_help_is_gone() {
    let m = MemHostName::new(true);
    let mut h = host(HostNamePanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert_eq!(hit(&l, "Host name now").map(|x| x.1), Some("kitchen-mac".to_string()), "{:?}", names(&l));
    assert!(hit(&l, "Kept for next boots").is_some());
    assert!(!names(&l).iter().any(|n| n == "Change name"), "{:?}", names(&l));
    assert!(!has_text(&l, "programs already running may keep the old name until restarted"), "{:?}", l.texts());
    tap(&mut h, "Host name now");
    assert!(h.app.p.modal_open(), "touching the row opens the form");
}

#[test]
fn the_session_log_actions_are_rows_and_the_old_keys_stay() {
    let m = MemCrash::new(true);
    let mut h = host(CrashPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    for row in ["I have seen it", "Other boot", "Read again", "Copy to my home"] {
        assert!(hit(&l, row).is_some(), "{row}: {:?}", names(&l));
    }
    assert!(has_text(&l, "Session log"), "{:?}", l.texts());
}

#[test]
fn the_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut a = scaled(HostNamePanel::new(Box::new(MemHostName::new(true))), size, scale);
            let la = a.record();
            let mut b = scaled(CrashPanel::new(Box::new(MemCrash::new(true))), size, scale);
            let lb = b.record();
            for l in [la, lb] {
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
}
