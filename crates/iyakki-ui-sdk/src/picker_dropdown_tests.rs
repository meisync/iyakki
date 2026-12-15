//! F-SDK-7800 (lane J, 2026-12-02): a `Picker` as a drop-down under its field (not the modal panel) and as a many-choice picker with a check mark per option
//! and a Done button. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in picker.rs drop `dropdown`, `multi`,
//! `values`, `draw_dropdown` and the Done button.

use crate::canvas::Hit;
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::listview::Item;
use crate::picker::*;
use crate::event::UiKey;
use crate::widgetcheck_tests::*;

const BASE: u32 = 700;

fn options(n: usize) -> Vec<Item> {
    (0..n).map(|i| Item::new(&format!("m{i:02}"), &format!("Model {i:02}"))).collect()
}

fn draw_at(p: &mut Picker, w: f32, h: f32, field_y: f32) -> DisplayList {
    record(w, h, false, 1.0, &mut |c, th, m, r| {
        let field = Rect::new(r.x + 8.0, field_y, (r.w - 16.0).max(0.0), 40.0);
        p.draw(c, th, m, field, r);
    })
}

fn hits(d: &DisplayList) -> Vec<(Rect, Hit)> {
    d.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

#[test]
fn a_dropdown_opens_under_the_field_has_no_cancel_and_an_outside_tap_closes_it() {
    let mut p = Picker::new(BASE, "Model");
    p.dropdown = true;
    p.set_options(options(4));
    p.open();
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    let rows: Vec<_> = hits(&d).into_iter().filter(|(_, h)| h.name.starts_with("Model 0")).collect();
    assert_eq!(rows.len(), 4, "every option is a control");
    for (r, h) in &rows {
        assert!(r.y >= 60.0 - 0.5, "{} must start below the field (bottom 60): {r:?}", h.name);
        assert!(r.right() <= 800.0 && r.bottom() <= 600.0);
    }
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Cancel"), "a drop-down has no Cancel: an outside tap or Esc closes it");
    let (_, back) = hit_named(&d, "Behind the dialog");
    assert_eq!(p.action(back.action), PickerEvent::Closed);
    assert!(!p.is_open());
}

#[test]
fn a_dropdown_near_the_bottom_of_the_pane_opens_above_the_field() {
    let mut p = Picker::new(BASE, "Model");
    p.dropdown = true;
    p.set_options(options(5));
    p.open();
    let d = draw_at(&mut p, 800.0, 400.0, 340.0);
    let rows: Vec<_> = hits(&d).into_iter().filter(|(_, h)| h.name.starts_with("Model 0")).collect();
    assert!(!rows.is_empty());
    for (r, h) in rows {
        assert!(r.bottom() <= 340.0 + 0.5, "{} must end above the field (top 340): {r:?}", h.name);
        assert!(r.y >= 0.0);
    }
}

#[test]
fn a_dropdown_choice_closes_it_and_sets_the_value() {
    let mut p = Picker::new(BASE, "Model");
    p.dropdown = true;
    p.set_options(options(4));
    p.open();
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    let (_, row) = hit_named(&d, "Model 02");
    assert_eq!(p.action(row.action), PickerEvent::Chosen("m02".into()));
    assert_eq!(p.value(), Some("m02"));
}

#[test]
fn a_many_choice_picker_flips_options_keeps_the_panel_open_and_done_closes_it() {
    let mut p = Picker::new(BASE, "Models");
    p.set_multi(true);
    p.set_options(options(4));
    p.open();
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    let (_, one) = hit_named(&d, "Model 01");
    let (_, three) = hit_named(&d, "Model 03");
    p.action(one.action);
    p.action(three.action);
    assert!(p.is_open(), "a tap flips the option and the panel stays");
    assert_eq!(p.values(), vec!["m01".to_string(), "m03".to_string()]);
    assert_eq!(p.value_label(), "Model 01, Model 03", "the closed field names what is chosen");
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    let (_, done) = hit_named(&d, "Done");
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Cancel"), "Done replaces Cancel");
    assert_eq!(p.action(done.action), PickerEvent::Closed);
    assert!(!p.is_open());
    assert!(p.take_changed());
    // tapping a chosen option again takes it off
    p.open();
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    let (_, one) = hit_named(&d, "Model 01");
    p.action(one.action);
    assert_eq!(p.values(), vec!["m03".to_string()]);
}

#[test]
fn a_many_choice_picker_names_a_long_choice_by_its_count() {
    let mut p = Picker::new(BASE, "Models");
    p.set_multi(true);
    p.set_options(options(6));
    p.set_values(&["m00".into(), "m01".into(), "m02".into(), "m03".into()]);
    assert_eq!(p.value_label(), "4 chosen");
    assert_eq!(p.values().len(), 4);
}

// Test-phase 2026-12-04 (lane test-sdk3): the first tests drew at one size. These draw at the five sizes and text 1x and 3x, drive the keys
// of the open drop-down and the many-choice picker, and say what a refusal looks like (no options, a heading is not chosen).

#[test]
fn an_open_dropdown_and_a_many_choice_panel_keep_every_control_named_inside_and_pressable_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            for multi in [false, true] {
                let mut p = Picker::new(BASE, "Model");
                p.dropdown = !multi;
                p.set_multi(multi);
                p.set_options(options(12));
                p.open();
                let d = record(w, h, touch, scale, &mut |c, th, m, r| {
                    let field = Rect::new(r.x + 8.0, r.y + 8.0, (r.w - 16.0).max(0.0), 40.0);
                    p.draw(c, th, m, field, r);
                });
                let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "picker");
                assert!(n >= 2, "{w}x{h} text {scale} multi {multi}: at least an option and a way to close, got {n}");
            }
        }
    }
}

#[test]
fn the_keys_of_an_open_dropdown_move_choose_and_close_and_the_closed_field_opens_on_a_key() {
    let mut p = Picker::new(BASE, "Model");
    p.dropdown = true;
    p.set_options(options(4));
    assert!(!p.is_open());
    for k in [UiKey::Enter, UiKey::Down] {
        let mut q = Picker::new(BASE, "Model");
        q.dropdown = true;
        q.set_options(options(4));
        q.key(k);
        assert!(q.is_open(), "{k:?} opens a closed picker");
    }
    assert_eq!(p.key(UiKey::Char('x')), PickerEvent::None, "a letter does nothing on a closed picker");
    assert!(!p.is_open());
    p.open();
    draw_at(&mut p, 800.0, 600.0, 20.0);
    p.key(UiKey::Down);
    let chosen = p.key(UiKey::Enter);
    assert!(matches!(chosen, PickerEvent::Chosen(ref id) if id.starts_with('m')), "Enter on the row under the cursor chooses it: {chosen:?}");
    assert!(!p.is_open(), "a drop-down closes on a choice");
    p.open();
    assert_eq!(p.key(UiKey::Esc), PickerEvent::Closed, "Esc closes it with no change");
    assert!(!p.is_open());
}

#[test]
fn a_many_choice_picker_flips_with_enter_names_one_or_two_and_escape_keeps_what_was_flipped() {
    let mut p = Picker::new(BASE, "Models");
    p.set_multi(true);
    p.set_options(options(5));
    assert_eq!(p.values(), Vec::<String>::new(), "nothing chosen at the start");
    p.open();
    draw_at(&mut p, 800.0, 600.0, 20.0);
    p.key(UiKey::Enter);
    assert_eq!(p.values().len(), 1, "Enter flips the option under the cursor on");
    assert!(p.is_open(), "and the panel stays");
    p.key(UiKey::Down);
    p.key(UiKey::Enter);
    assert_eq!(p.values().len(), 2);
    assert!(p.value_label().contains(", "), "two chosen options are named: {}", p.value_label());
    p.key(UiKey::Up);
    p.key(UiKey::Enter);
    assert_eq!(p.values().len(), 1, "Enter on a chosen option takes it off");
    assert_eq!(p.key(UiKey::Esc), PickerEvent::Closed);
    assert_eq!(p.values().len(), 1, "closing keeps the choice");
}

#[test]
fn a_picker_with_no_options_opens_without_a_control_to_choose_and_still_closes() {
    let mut p = Picker::new(BASE, "Model");
    p.dropdown = true;
    p.set_options(Vec::new());
    p.open();
    let d = draw_at(&mut p, 800.0, 600.0, 20.0);
    assert!(!hits(&d).iter().any(|(_, h)| h.name.starts_with("Model ")), "no option to press");
    assert_eq!(p.value(), None);
    p.key(UiKey::Enter);
    assert_eq!(p.value(), None, "Enter with nothing listed chooses nothing");
    p.key(UiKey::Esc);
    assert!(!p.is_open());
}
