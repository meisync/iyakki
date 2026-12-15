//! F-SDK-801 (2026-12-02, lane M1): the body of a form dialog follows the keyboard in the SAME frame. The scroll used to move after the body was drawn, so the field
//! the keyboard had just moved to was a control only one frame later (and the frame before showed it out of the window). Written before the code (TDD-RULE).
//! To remove: this file, its `mod` line in lib.rs and the early `ensure_visible` in `modal_draw.rs` (`draw_body`).

use crate::dialogparts::Footer;
use crate::list::{DisplayList, Op};
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::widgetcheck_tests::*;

const B: u32 = 700;

fn long() -> Dialog {
    let mut f = ModalForm::new(0, "x");
    for i in 0..8 {
        f = f.text(&format!("Field {i}"), "", "");
    }
    Dialog::with_footer(B, "Add a thing", Footer::SaveCancel).form(f)
}

fn draw(d: &Dialog, w: f32, h: f32, scale: f32) -> DisplayList {
    record(w, h, true, scale, &mut |c, th, m, r| d.draw(c, th, m, r))
}

fn names(dl: &DisplayList) -> Vec<String> {
    dl.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

#[test]
fn the_field_the_keyboard_moved_to_is_shown_in_the_very_next_frame() {
    for (w, h, s) in [(360.0f32, 520.0f32, 1.0f32), (800.0, 480.0, 1.0), (360.0, 560.0, 1.5)] {
        let mut d = long();
        let first = names(&draw(&d, w, h, s));
        assert!(first.iter().any(|n| n.contains("Field 0")), "{w}x{h}: the first field shows at the start: {first:?}");
        assert!(!first.iter().any(|n| n.contains("Field 7")), "{w}x{h}: the last field is below the window at the start (else the test proves nothing): {first:?}");
        d.form_mut().unwrap().set_focus(7);
        assert_eq!((d.form_ref().unwrap().len(), d.form_ref().unwrap().focus()), (8, 7));
        let next = names(&draw(&d, w, h, s));
        assert!(next.iter().any(|n| n.contains("Field 7")), "{w}x{h} text {s}: the field the keyboard is on is a control in the first frame after the move: {next:?}");
    }
}

/// The very first frame follows too: the scroll area has no window yet before its first draw, so the early follow tells it where the window will be (a first
/// version did not, marked the field as seen and lost the follow for good: the golden frames of the Cameras and Remote files forms caught it).
#[test]
fn the_first_frame_follows_the_field_under_a_note_taller_than_the_window() {
    for focus in [0usize, 2, 3] {
        let mut f = ModalForm::new(910, "Add a provider for the assistant")
            .with_note("Get a key from the provider's site, paste it here, and it is kept in your vault. The assistant never sees it. Nothing leaves this computer until you press Add.");
        for i in 0..4 {
            f = f.text(&format!("Field {i}"), "", "");
        }
        f.set_focus(focus);
        let d = Dialog::with_footer(B, "Add a provider for the assistant", Footer::SaveCancel).form(f);
        let first = names(&draw(&d, 320.0, 480.0, 3.0));
        assert!(first.iter().any(|n| n.contains(&format!("Field {focus}"))), "focus {focus}: the field is a control in the very first frame: {first:?}");
        let second = names(&draw(&d, 320.0, 480.0, 3.0));
        assert_eq!(first, second, "focus {focus}: and the next frame has not moved again");
    }
}

#[test]
fn a_form_that_fits_does_not_move_and_the_footer_stays() {
    let mut d = Dialog::with_footer(B, "Add", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", "").text("Port", "", ""));
    let before = names(&draw(&d, 800.0, 600.0, 1.0));
    d.form_mut().unwrap().set_focus(1);
    let after = names(&draw(&d, 800.0, 600.0, 1.0));
    assert_eq!(before, after, "nothing scrolls when nothing is hidden");
    assert!(after.iter().any(|n| n == "Save") && after.iter().any(|n| n == "Cancel"));
}
