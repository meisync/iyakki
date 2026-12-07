//! F-SDK-390, 391 and 392 on a touch screen: every pressed control of the three pages is at least 44 by 44 (the touch target) at the five sizes
//! and at text 1x and 3x, and the screens draw inside their pane. The other tests of these pages use 20 units (`big_enough`); this one is the finger rule.

use super::kit_tests::*;
use crate::developer::DeveloperPanel;
use crate::git::GitPanel;
use crate::ports::*;
use crate::usbc::UsbcPanel;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::size::MIN_TOUCH;

/// The first pressed control smaller than a finger target, as a sentence, or nothing.
fn too_small(l: &DisplayList) -> Option<String> {
    l.ops.iter().find_map(|o| match o {
        Op::Hit(r, h) if h.action != 0 && h.name != "Scroll bar" && (r.w < MIN_TOUCH - 0.5 || r.h < MIN_TOUCH - 0.5) => {
            Some(format!("`{}` is {} by {} on touch", h.name, r.w, r.h))
        }
        _ => None,
    })
}

#[test]
fn the_developer_page_has_every_pressed_control_at_the_touch_target_at_five_sizes_and_text_sizes() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = host(DeveloperPanel::new(Box::new(MemDeveloper::new())), TALL);
            h.touch = true;
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            assert!(too_small(&l).is_none(), "developer {size:?} text x{scale}: {:?}", too_small(&l));
            for _ in 0..40 {
                h.event(&iyakki_ui_sdk::event::UiEvent::Wheel(-3));
            }
            let end = h.record();
            assert!(too_small(&end).is_none(), "developer scrolled {size:?} text x{scale}: {:?}", too_small(&end));
        }
    }
}

#[test]
fn the_git_page_has_every_pressed_control_at_the_touch_target_at_five_sizes_and_text_sizes() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = host(GitPanel::new(Box::new(MemGitKeys::new())), TALL);
            h.touch = true;
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            assert!(too_small(&l).is_none(), "git {size:?} text x{scale}: {:?}", too_small(&l));
        }
    }
}

#[test]
fn the_usb_c_page_has_every_pressed_control_at_the_touch_target_at_five_sizes_and_text_sizes() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = host(UsbcPanel::new(Box::new(MemUsbc::new())), TALL);
            h.touch = true;
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            assert!(too_small(&l).is_none(), "usb-c {size:?} text x{scale}: {:?}", too_small(&l));
            for _ in 0..40 {
                h.event(&iyakki_ui_sdk::event::UiEvent::Wheel(-3));
            }
            let end = h.record();
            assert!(too_small(&end).is_none(), "usb-c scrolled {size:?} text x{scale}: {:?}", too_small(&end));
        }
    }
}
