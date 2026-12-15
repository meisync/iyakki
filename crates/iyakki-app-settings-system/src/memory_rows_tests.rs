//! Settings, Memory: the twelve loose buttons are two groups of rows (the settings, then Preview, Apply and Save), each with its short line; the facts and the
//! old keys stay; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::memory::MemoryPanel;
use crate::ports::*;
use iyakki_ui_sdk::list::Op;

#[test]
fn the_buttons_are_two_groups_of_rows_with_a_heading_each_and_every_old_action_is_still_there() {
    let m = MemMemory::new(true);
    let mut h = host(MemoryPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Change the settings") && has_text(&l, "Apply and save"), "{:?}", l.texts());
    for row in ["Zram", "Algorithm", "Swappiness", "Swap file", "zswap", "Experimental", "Record boot order", "Read ahead", "Preview", "Apply now", "Save for next boots", "Read again"] {
        assert!(names(&l).iter().any(|n| n == row), "{row}: {:?}", names(&l));
    }
    assert!(action_of(&l, "Preview").is_some() && action_of(&l, "Apply now").is_some());
    key(&mut h, 'z');
    assert!(h.app.p.modal_open(), "the old key still opens the zram form");
}

#[test]
fn the_memory_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(MemoryPanel::new(Box::new(MemMemory::new(true))), size, scale);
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
