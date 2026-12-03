//! F-SDK-2493 (KI-1300): a form taller than its window registers a control only where the window shows it. Fields scrolled out of the window have no hit
//! region outside the pane. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in modal_draw.rs the `HitClip` around
//! `Body::Form`.

use crate::geom::Rect;
use crate::list::Op;
use crate::modalform::ModalForm;
use crate::widgetcheck_tests::*;

fn long_form() -> ModalForm {
    let mut f = ModalForm::new(900, "New task");
    for i in 0..8 {
        f = f.text(&format!("Field {i}"), "", "");
    }
    f
}

#[test]
fn a_tall_form_has_no_control_outside_the_pane_at_text_3x_on_a_phone() {
    for (w, h, touch) in [(360.0f32, 740.0f32, true), (320.0, 480.0, true), (800.0, 480.0, false)] {
        for s in SCALES {
            let f = long_form();
            let d = record(w, h, touch, s, &mut |c, th, m, r| f.draw(c, th, m, r));
            let pane = Rect::new(0.0, 0.0, w, h);
            assert!(f.scrolls() || s < 3.0, "the long form scrolls at {w}x{h} text {s}");
            for o in &d.ops {
                if let Op::Hit(r, hit) = o {
                    assert!(r.x >= pane.x - 0.5 && r.y >= pane.y - 0.5 && r.right() <= pane.right() + 0.5 && r.bottom() <= pane.bottom() + 0.5, "{} is a control at {r:?}, outside the {w}x{h} pane (text {s})", hit.name);
                }
            }
        }
    }
}

#[test]
fn the_first_field_is_still_a_control_and_the_buttons_stay() {
    let f = long_form();
    let d = record(360.0, 740.0, true, 3.0, &mut |c, th, m, r| f.draw(c, th, m, r));
    let names: Vec<String> = d.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect();
    assert!(names.iter().any(|n| n.contains("Field 0")), "{names:?}");
    assert!(names.iter().any(|n| n == "Cancel"), "{names:?}");
}

// ---- F-SDK-8907 (2026-12-03, lane V): the field the keyboard is on is brought into view even when the note above is taller than the window ----

fn noted_form() -> ModalForm {
    let mut f = ModalForm::new(910, "Add a provider for the assistant")
        .with_note("Get a key from the provider's site, paste it here, and it is kept in your vault. The assistant never sees it. Nothing leaves this computer until you press Add.");
    for i in 0..4 {
        f = f.text(&format!("Field {i}"), "", "");
    }
    f
}

fn shown_names(f: &ModalForm, w: f32, h: f32, s: f32) -> Vec<String> {
    let d = record(w, h, true, s, &mut |c, th, m, r| f.draw(c, th, m, r));
    d.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

#[test]
fn the_field_the_keyboard_is_on_is_a_control_a_frame_later_under_a_note_taller_than_the_window() {
    for focus in [0usize, 2, 3] {
        let mut f = noted_form();
        f.set_focus(focus);
        let _first = shown_names(&f, 320.0, 480.0, 3.0);
        let names = shown_names(&f, 320.0, 480.0, 3.0);
        assert!(f.scrolls());
        assert!(names.iter().any(|n| n.contains(&format!("Field {focus}"))), "focus {focus}: the field is not shown after a second frame: {names:?}");
    }
}
