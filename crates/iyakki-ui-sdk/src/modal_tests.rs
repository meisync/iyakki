use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::modal::*;
use crate::widgetcheck_tests::*;

fn draw(d: &Dialog, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| d.draw(c, th, m, r))
}

#[test]
fn enter_presses_the_main_button_and_a_dangerous_confirmation_starts_on_cancel() {
    let mut d = Dialog::confirm(700, "Delete backup?", "This cannot be undone.", "Delete", false);
    assert_eq!(d.buttons(), ["Cancel", "Delete"]);
    assert_eq!(d.focused(), 1);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Button(1));
    let mut d = Dialog::confirm(700, "Delete backup?", "This cannot be undone.", "Delete", true);
    assert_eq!(d.focused(), 0, "a stray Enter does not destroy anything");
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Button(0));
    assert_eq!(d.key(UiKey::Esc), DialogEvent::Cancel);
}

#[test]
fn tab_and_the_arrows_move_between_buttons_and_wrap_both_ways() {
    let mut d = Dialog::new(0, "Pick", "One of three", &["A", "B", "C"]);
    assert_eq!(d.focused(), 2);
    assert_eq!(d.key(UiKey::Tab), DialogEvent::None);
    assert_eq!(d.focused(), 0, "wraps forward");
    d.key(UiKey::Right);
    d.key(UiKey::Down);
    assert_eq!(d.focused(), 2);
    d.key_mod(UiKey::Tab, true);
    assert_eq!(d.focused(), 1, "Shift+Tab goes back");
    d.key(UiKey::Left);
    d.key(UiKey::Left);
    assert_eq!(d.focused(), 2, "wraps back");
    d.key(UiKey::Up);
    assert_eq!(d.focused(), 1);
    assert_eq!(d.key(UiKey::Char('x')), DialogEvent::None, "other keys are swallowed and do nothing");
    assert_eq!(d.key_mod(UiKey::Enter, true), DialogEvent::Button(1));
}

#[test]
fn a_tap_on_a_button_presses_it_and_a_tap_behind_the_dialog_does_nothing_and_reaches_nothing_else() {
    let mut d = Dialog::confirm(700, "Remove", "Remove this key?", "Remove", true);
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert_eq!(d.action(action_named(&dl, "Remove")), DialogEvent::Button(1));
    assert_eq!(d.focused(), 1, "a tap moves the keyboard too");
    assert_eq!(d.action(action_named(&dl, "Cancel")), DialogEvent::Button(0));
    let back = action_named(&dl, "Behind the dialog");
    assert_eq!(d.action(back), DialogEvent::None);
    assert_eq!(d.action(5), DialogEvent::None, "not ours");
    assert_eq!(d.action(700 + ACTIONS - 1), DialogEvent::None, "an unused number of ours");
    // every point of the area is covered by something of the dialog: the page behind cannot be used
    for (x, y) in [(1.0, 1.0), (799.0, 479.0), (400.0, 5.0), (5.0, 240.0)] {
        let h = dl.hit_test(x, y).expect("covered");
        assert!(d.owns(h.action), "{x},{y}: {}", h.name);
    }
    assert!(d.owns(700) && d.owns(700 + ACTIONS - 1) && !d.owns(699) && !d.owns(700 + ACTIONS));
}

#[test]
fn a_notice_has_one_button_an_empty_list_gives_ok_and_there_are_at_most_four() {
    let n = Dialog::notice(0, "Saved", "Done.");
    assert_eq!(n.buttons(), ["OK"]);
    assert_eq!(Dialog::new(0, "t", "m", &[]).buttons(), ["OK"]);
    assert_eq!(Dialog::new(0, "t", "m", &["a", "b", "c", "d", "e", "f"]).buttons().len(), MAX_BUTTONS);
    let mut n = n;
    assert_eq!(n.key(UiKey::Enter), DialogEvent::Button(0));
    assert_eq!(n.key(UiKey::Esc), DialogEvent::Cancel);
}

#[test]
fn the_title_the_message_and_every_button_are_drawn_and_the_focused_button_has_a_ring() {
    let d = Dialog::confirm(0, "Delete backup?", "This cannot be undone.", "Delete", true);
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    let t = dl.texts();
    for want in ["Delete backup?", "This cannot be undone.", "Cancel", "Delete"] {
        assert!(t.contains(&want), "{want} in {t:?}");
    }
    let rings = dl.ops.iter().filter(|o| matches!(o, crate::list::Op::Outline(_, _, w, _) if *w >= 2.0)).count();
    assert!(rings >= 1, "the focused button is ringed");
}

#[test]
fn buttons_stack_with_the_main_one_on_top_when_they_do_not_fit_side_by_side() {
    let d = Dialog::new(0, "Choose what to do with the file", "Three ways.", &["Cancel", "Keep both", "Replace"]);
    let wide = draw(&d, 1280.0, 720.0, false, 1.0);
    let (a, b) = (hit_named(&wide, "Cancel").0, hit_named(&wide, "Replace").0);
    assert!((a.y - b.y).abs() < 0.5 && b.x > a.x, "side by side, the main one at the right");
    let narrow = draw(&d, 320.0, 740.0, true, 1.0);
    let (a, b) = (hit_named(&narrow, "Cancel").0, hit_named(&narrow, "Replace").0);
    assert!(b.y < a.y && (a.x - b.x).abs() < 0.5, "stacked, the main one on top: {a:?} {b:?}");
}

#[test]
fn a_message_too_long_for_the_area_is_cut_with_an_ellipsis_and_the_buttons_stay() {
    let long = "This is a long explanation of what will happen. ".repeat(40);
    let d = Dialog::confirm(0, "A long question that goes on", &long, "Yes", false);
    let area = Rect::new(0.0, 0.0, 320.0, 480.0);
    let dl = draw(&d, 320.0, 480.0, true, 3.0);
    check_hits(&dl, area, &metrics(320.0, 480.0, true, 3.0), "Dialog");
    assert!(dl.texts().iter().any(|t| t.ends_with('\u{2026}')), "cut, and says so: {:?}", dl.texts());
    hit_named(&dl, "Yes");
    hit_named(&dl, "Cancel");
}

#[test]
fn every_control_has_a_name_is_big_enough_and_stays_inside_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            for d in [Dialog::confirm(900, "Delete the backup of last night?", "This removes the copy from this computer. It cannot be undone, and the assistant cannot get it back.", "Delete", true), Dialog::notice(900, "Saved", "Done.")] {
                let area = Rect::new(0.0, 0.0, w, h);
                let dl = draw(&d, w, h, touch, scale);
                let n = check_hits(&dl, area, &metrics(w, h, touch, scale), "Dialog");
                check_ink_inside(&dl, area, "Dialog");
                assert!(n >= 2, "{w}x{h} text {scale}: backdrop and a button at least, got {n}");
                for (_, hit) in hits(&dl) {
                    assert!(d.owns(hit.action), "{}", hit.name);
                    assert!(hit.state & Hit::DISABLED == 0);
                }
            }
        }
    }
}
