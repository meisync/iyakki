use crate::event::{Phase, Pointer, UiKey};
use crate::formrows::*;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::widgetcheck_tests::*;

fn rows() -> FormRows {
    let mut f = FormRows::new(500);
    f.set_rows(vec![
        FormRow::switch("wifi", "Wi-Fi", false).with_help("Join networks nearby"),
        FormRow::check("auto", "Update on its own", true),
        FormRow::radio("mode", "Power mode", &["Saver", "Balanced", "Fast"], 1),
        FormRow::slider("vol", "Volume", 0.0, 100.0, 5.0, 40.0).with_unit("%"),
        FormRow::stepper("sleep", "Sleep after", 1, 30, 5, 10).with_unit("min"),
    ]);
    f
}

fn draw(f: &mut FormRows, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        f.draw(c, th, m, r);
    })
}

fn tap(f: &mut FormRows, d: &DisplayList, name: &str) {
    assert!(f.action(action_named(d, name)), "{name}");
}

fn num(f: &FormRows, id: &str) -> f64 {
    match f.value(id) {
        Some(Value::Number(n)) => n,
        other => panic!("{id}: {other:?}"),
    }
}

#[test]
fn a_tap_flips_a_switch_and_a_check_box_and_the_change_is_told_once_in_order() {
    let mut f = rows();
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    tap(&mut f, &d, "Wi-Fi");
    tap(&mut f, &d, "Update on its own");
    assert_eq!(f.value("wifi"), Some(Value::Bool(true)));
    assert_eq!(f.value("auto"), Some(Value::Bool(false)));
    assert_eq!(f.take_changes(), vec![("wifi".to_string(), Value::Bool(true)), ("auto".to_string(), Value::Bool(false))]);
    assert!(f.take_changes().is_empty(), "told once");
    // the screen reader hears the state
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    let (_, h) = hit_named(&d, "Wi-Fi");
    assert!(h.state & crate::canvas::Hit::CHECKED != 0);
    assert_eq!(h.value, "Join networks nearby", "the help line is the description");
    let (_, h) = hit_named(&d, "Update on its own");
    assert_eq!(h.state & crate::canvas::Hit::CHECKED, 0);
}

#[test]
fn a_radio_group_takes_a_tap_on_an_option_and_the_arrows_without_wrapping() {
    let mut f = rows();
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    tap(&mut f, &d, "Power mode: Fast");
    assert_eq!(f.value("mode"), Some(Value::Index(2)));
    assert_eq!(f.focused(), Some("mode"), "a tap moves the keyboard to the row");
    assert!(f.key(UiKey::Right), "used: the row can change (even if it stays)");
    assert_eq!(f.value("mode"), Some(Value::Index(2)), "no wrap at the end");
    f.key(UiKey::Left);
    f.key(UiKey::Left);
    f.key(UiKey::Left);
    assert_eq!(f.value("mode"), Some(Value::Index(0)));
    let ch = f.take_changes();
    assert_eq!(ch.len(), 3, "Fast, Balanced, Saver: a key that changes nothing says nothing: {ch:?}");
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    let (_, h) = hit_named(&d, "Power mode: Saver");
    assert!(h.state & crate::canvas::Hit::SELECTED != 0);
}

#[test]
fn a_slider_snaps_to_its_step_stops_at_its_ends_and_follows_a_drag_on_the_track() {
    let mut f = rows();
    f.set_value("vol", Value::Number(43.0));
    assert_eq!(num(&f, "vol"), 45.0, "snapped to the step");
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    tap(&mut f, &d, "Increase Volume");
    tap(&mut f, &d, "Increase Volume");
    assert_eq!(num(&f, "vol"), 55.0);
    for _ in 0..40 {
        f.key(UiKey::Right);
    }
    assert_eq!(num(&f, "vol"), 100.0, "the end");
    f.take_changes();
    f.key(UiKey::Right);
    assert!(f.take_changes().is_empty(), "no change, no message");
    // drag: down in the middle of the track, move to the far left, let go
    let (track, _) = hit_named(&d, "Volume slider");
    let at = |x: f32, phase| Pointer { id: 0, x, y: track.y + track.h / 2.0, phase, t_ms: 0 };
    assert!(f.pointer(&at(track.x + track.w / 2.0, Phase::Down)));
    assert!((num(&f, "vol") - 50.0).abs() <= 5.0, "{}", num(&f, "vol"));
    assert!(f.pointer(&at(track.x - 50.0, Phase::Move)));
    assert_eq!(num(&f, "vol"), 0.0, "left of the track is the minimum");
    assert!(f.pointer(&at(track.right() + 50.0, Phase::Move)));
    assert_eq!(num(&f, "vol"), 100.0);
    assert!(f.pointer(&at(0.0, Phase::Up)));
    assert!(!f.pointer(&at(track.x, Phase::Move)), "not dragging any more");
    assert!(!f.pointer(&Pointer { id: 0, x: 1.0, y: 1.0, phase: Phase::Down, t_ms: 0 }), "outside a track is not ours");
    // the number is written with the unit
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    assert!(d.texts().contains(&"100 %"), "{:?}", d.texts());
}

#[test]
fn a_stepper_counts_by_its_step_and_stops_at_its_bounds() {
    let mut f = rows();
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    tap(&mut f, &d, "Increase Sleep after");
    assert_eq!(num(&f, "sleep"), 15.0);
    for _ in 0..10 {
        tap(&mut f, &d, "Increase Sleep after");
    }
    assert_eq!(num(&f, "sleep"), 30.0);
    for _ in 0..10 {
        tap(&mut f, &d, "Decrease Sleep after");
    }
    assert_eq!(num(&f, "sleep"), 1.0);
    assert_eq!(f.take_changes().len(), 10, "four steps up and six down: a tap at the bound says nothing");
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    assert!(d.texts().contains(&"1 min"), "{:?}", d.texts());
}

#[test]
fn tab_and_shift_tab_walk_the_rows_skip_disabled_ones_and_leave_the_ends_to_the_app() {
    let mut f = rows();
    f.set_enabled("auto", false);
    assert_eq!(f.focused(), Some("wifi"));
    assert!(!f.key_mod(UiKey::Tab, true), "Shift+Tab on the first row: the app's");
    assert!(f.key(UiKey::Tab));
    assert_eq!(f.focused(), Some("mode"), "the disabled row is skipped");
    assert!(f.key(UiKey::Down));
    assert_eq!(f.focused(), Some("vol"));
    assert!(f.key(UiKey::Tab));
    assert_eq!(f.focused(), Some("sleep"));
    assert!(!f.key(UiKey::Tab), "past the last row: the app's");
    assert!(f.key_mod(UiKey::Tab, true));
    assert_eq!(f.focused(), Some("vol"));
    assert!(f.key(UiKey::Up));
    assert_eq!(f.focused(), Some("mode"));
}

#[test]
fn enter_and_space_flip_switches_but_are_left_to_the_app_on_other_rows_and_other_keys_are_not_used() {
    let mut f = rows();
    assert!(f.key(UiKey::Enter));
    assert_eq!(f.value("wifi"), Some(Value::Bool(true)));
    assert!(f.key(UiKey::Char(' ')));
    assert_eq!(f.value("wifi"), Some(Value::Bool(false)));
    assert!(f.key(UiKey::Right));
    assert_eq!(f.value("wifi"), Some(Value::Bool(true)), "Right is on");
    assert!(f.key(UiKey::Left));
    assert_eq!(f.value("wifi"), Some(Value::Bool(false)), "Left is off");
    assert!(!f.key(UiKey::Esc) && !f.key(UiKey::Char('x')) && !f.key(UiKey::Backspace));
    f.key(UiKey::Tab);
    f.key(UiKey::Tab);
    assert_eq!(f.focused(), Some("mode"));
    assert!(!f.key(UiKey::Enter), "Enter on a radio group is the app's (it may save the page)");
    let mut e = FormRows::new(0);
    assert!(!e.key(UiKey::Down) && !e.key(UiKey::Enter), "no rows: nothing is used");
}

#[test]
fn a_disabled_row_takes_nothing_and_says_so_and_an_error_is_shown_and_heard() {
    let mut f = rows();
    f.set_enabled("wifi", false);
    f.set_error("vol", Some("The speaker is busy"));
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    let (_, h) = hit_named(&d, "Wi-Fi");
    assert!(h.state & crate::canvas::Hit::DISABLED != 0);
    tap(&mut f, &d, "Wi-Fi");
    assert_eq!(f.value("wifi"), Some(Value::Bool(false)));
    assert!(f.take_changes().is_empty());
    assert!(d.texts().iter().any(|t| t.contains("The speaker is busy")));
    assert_eq!(hit_named(&d, "Volume slider").1.value, "40 %", "the number, not the error, is the slider's value");
    let (_, h) = hit_named(&d, "Update on its own");
    assert!(h.value.is_empty());
    f.set_error("vol", None);
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    assert!(!d.texts().iter().any(|t| t.contains("busy")));
    // a switch with an error: the error is its description
    f.set_error("wifi", Some("No adapter"));
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    assert_eq!(hit_named(&d, "Wi-Fi").1.value, "No adapter");
}

#[test]
fn new_rows_keep_the_keyboard_on_the_same_row_and_a_value_set_by_the_app_is_not_a_change() {
    let mut f = rows();
    f.key(UiKey::Tab);
    f.key(UiKey::Tab);
    assert_eq!(f.focused(), Some("mode"));
    f.set_value("wifi", Value::Bool(true));
    f.set_value("mode", Value::Index(99));
    f.set_value("sleep", Value::Number(500.0));
    assert!(f.take_changes().is_empty(), "the machine said so; the person did not");
    assert_eq!(f.value("mode"), Some(Value::Index(2)), "clamped");
    assert_eq!(num(&f, "sleep"), 30.0);
    let mut r: Vec<FormRow> = f.rows().to_vec();
    r.insert(0, FormRow::check("new", "New first row", false));
    f.set_rows(r);
    assert_eq!(f.focused(), Some("mode"));
    f.set_rows(vec![]);
    assert_eq!(f.focused(), None);
    assert!(!f.action(500) || f.focused().is_none(), "an action with no rows is taken and does nothing");
    // a wrong kind of value does nothing
    f.set_rows(vec![FormRow::switch("a", "A", false)]);
    f.set_value("a", Value::Number(1.0));
    assert_eq!(f.value("a"), Some(Value::Bool(false)));
    assert_eq!(f.value("missing"), None);
    // a radio group with no options and too many rows are safe
    let mut g = FormRows::new(0);
    g.set_rows((0..40).map(|i| FormRow::radio(&format!("r{i}"), "R", &[], 5)).collect());
    assert_eq!(g.rows().len(), 40, "no row is dropped");
    draw(&mut g, 400.0, 400.0, false, 1.0);
    assert_eq!(FormRow::radio("x", "X", &vec!["a"; MAX_OPTIONS + 20], 9999).control, Control::Radio { options: vec!["a".to_string(); MAX_OPTIONS], selected: MAX_OPTIONS - 1 });
}

#[test]
fn a_radio_group_of_fifteen_shows_every_option_and_every_one_is_reached_by_tap_and_by_key() {
    let names: Vec<String> = (0..15).map(|i| format!("Look {i}")).collect();
    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let mut f = FormRows::new(500);
    f.set_rows(vec![FormRow::switch("a", "A", false), FormRow::radio("look", "Look", &refs, 0), FormRow::radio("other", "Other", &["x", "y"], 0), FormRow::switch("z", "Z", false)]);
    let Some(Control::Radio { options, .. }) = f.row("look").map(|r| r.control.clone()) else { panic!("a radio") };
    assert_eq!(options.len(), 15, "no option is dropped");
    // by tap: every option has its own action number, and none of them is another row's
    for (k, n) in names.iter().enumerate() {
        let d = draw(&mut f, 900.0, 3000.0, false, 1.0);
        tap(&mut f, &d, &format!("Look: {n}"));
        assert_eq!(f.value("look"), Some(Value::Index(k)), "{n}");
    }
    assert_eq!(f.value("other"), Some(Value::Index(0)));
    assert_eq!(f.value("a"), Some(Value::Bool(false)));
    assert_eq!(f.value("z"), Some(Value::Bool(false)));
    assert!(f.owns(500 + 3 * 18 + 17), "the widened rows are all ours");
    // by key: Left and Right walk from the first to the last option
    let mut f = FormRows::new(500);
    f.set_rows(vec![FormRow::radio("look", "Look", &refs, 0), FormRow::switch("z", "Z", false)]);
    for k in 1..15 {
        assert!(f.key(UiKey::Right));
        assert_eq!(f.value("look"), Some(Value::Index(k)));
    }
    assert!(f.key(UiKey::Right));
    assert_eq!(f.value("look"), Some(Value::Index(14)), "stops at the last");
}

#[test]
fn wide_panes_put_two_rows_side_by_side_and_narrow_panes_and_large_text_one_under_the_other() {
    let mut f = rows();
    let d = draw(&mut f, 1280.0, 720.0, false, 1.0);
    let (a, b) = (hit_named(&d, "Wi-Fi").0, hit_named(&d, "Update on its own").0);
    assert!(b.x > a.right() - 0.5 && (a.y - b.y).abs() < 0.5, "two columns: {a:?} {b:?}");
    let d = draw(&mut f, 320.0, 900.0, true, 1.0);
    let (a, b) = (hit_named(&d, "Wi-Fi").0, hit_named(&d, "Update on its own").0);
    assert!(b.y > a.bottom() - 0.5 && (a.x - b.x).abs() < 0.5, "one column: {a:?} {b:?}");
    let d = draw(&mut f, 1280.0, 2400.0, false, 3.0);
    let (a, b) = (hit_named(&d, "Wi-Fi").0, hit_named(&d, "Update on its own").0);
    assert!(b.y > a.bottom() - 0.5, "text 3x: one column even on a wide pane");
    // the used height says where the next thing goes
    let used = f.draw(&mut crate::list::ListCanvas::new(400.0, 2000.0), &crate::look::Look::default().theme, &metrics(400.0, 2000.0, false, 1.0), Rect::new(0.0, 0.0, 400.0, 2000.0));
    assert!(used > 100.0 && used < 2000.0, "{used}");
}

#[test]
fn long_labels_and_help_wrap_instead_of_being_cut_and_stay_inside_at_text_three_times() {
    let mut f = FormRows::new(0);
    f.set_rows(vec![FormRow::switch("a", "Share this computer's internet connection with devices that join it", true).with_help("Anyone you give the password to can use your data allowance until you turn this off again")]);
    let d = draw(&mut f, 360.0, 1800.0, true, 3.0);
    let said: String = d.texts().join(" ");
    assert!(!said.contains('\u{2026}'), "nothing is cut with an ellipsis: {said}");
    for w in ["Share", "connection", "devices", "allowance", "again"] {
        assert!(said.contains(w), "{w} in {said}");
    }
}

#[test]
fn rows_that_do_not_fit_show_from_the_first_row_that_lets_the_focused_one_show() {
    let mut f = FormRows::new(0);
    f.set_rows((0..20).map(|i| FormRow::switch(&format!("s{i}"), &format!("Setting {i}"), false)).collect());
    let d = draw(&mut f, 360.0, 400.0, true, 1.0);
    assert!(hit_named(&d, "Setting 0").0.h > 0.0);
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Setting 19"), "does not fit");
    for _ in 0..15 {
        f.key(UiKey::Down);
    }
    assert_eq!(f.focused(), Some("s15"));
    let d = draw(&mut f, 360.0, 400.0, true, 1.0);
    assert!(hits(&d).iter().any(|(_, h)| h.name == "Setting 15"), "the focused row is on the screen");
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Setting 0"));
    check_hits(&d, Rect::new(0.0, 0.0, 360.0, 400.0), &metrics(360.0, 400.0, true, 1.0), "scrolled");
}

#[test]
fn every_control_has_a_name_is_big_enough_and_stays_inside_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut f = rows();
            f.set_error("sleep", Some("Too long for this battery"));
            for _ in 0..3 {
                f.key(UiKey::Down);
            }
            let m = metrics(w, h, touch, scale);
            let d = draw(&mut f, w, h, touch, scale);
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "FormRows");
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "FormRows");
            assert!(n >= 1, "{w}x{h} text {scale}: {n}");
            for (_, hit) in hits(&d) {
                assert!(f.owns(hit.action), "{}", hit.name);
            }
            if scale == 1.0 && h >= 480.0 {
                assert!(n >= 5, "{w}x{h}: five or more controls at text 1x, got {n}");
            }
        }
    }
}

#[test]
fn the_component_owns_its_own_action_numbers_only() {
    let mut f = FormRows::new(1000);
    assert!(!f.owns(1000), "no rows, no numbers");
    f.set_rows((0..MAX_ROWS).map(|i| FormRow::switch(&format!("s{i}"), "S", false)).collect());
    assert!(f.owns(1000) && f.owns(1000 + ACTIONS - 1) && !f.owns(999) && !f.owns(1000 + ACTIONS));
    assert!(!f.action(5), "somebody else's");
    assert!(ACTIONS >= MAX_ROWS as u32 * 4, "room for every part of every row");
}

#[test]
fn a_word_of_a_label_is_never_broken_a_slider_puts_its_number_under_a_squeezed_label_and_a_stepper_shows_all_its_number() {
    let mut f = rows();
    f.set_enabled("wifi", false);
    f.key(UiKey::Down);
    f.key(UiKey::Down);
    f.key(UiKey::Down);
    assert_eq!(f.focused(), Some("vol"));
    let d = draw(&mut f, 360.0, 1400.0, true, 3.0);
    let said = d.texts();
    assert!(said.contains(&"Volume"), "the label is whole: {said:?}");
    assert!(said.contains(&"40 %"), "the number is there too: {said:?}");
    let d = draw(&mut f, 900.0, 900.0, false, 1.0);
    assert!(d.texts().contains(&"10 min"), "the stepper's number is not cut: {:?}", d.texts());
    assert!(!d.texts().iter().any(|t| t.contains('\u{2026}')));
}

#[test]
fn a_hundred_rows_show_a_hundred_controls_and_each_toggles_only_itself() {
    let mut f = FormRows::new(500);
    f.set_rows((0..100).map(|i| FormRow::switch(&format!("s{i}"), &format!("Switch {i}"), false)).collect());
    assert_eq!(f.rows().len(), 100);
    assert_eq!(f.span(), 100 * 16, "the block grows with the rows");
    assert_eq!(FormRows::span_of(f.rows()), f.span());
    assert!(f.owns(500 + 99 * 16) && !f.owns(500 + 100 * 16));
    let d = draw(&mut f, 400.0, 100000.0, false, 1.0);
    for i in 0..100 {
        assert!(d.ops.iter().any(|o| matches!(o, crate::list::Op::Hit(_, h) if h.name == format!("Switch {i}"))), "Switch {i} is not drawn");
    }
    // the first row after the old 24-row block, the last row, and the one before it each flip alone
    for n in [23usize, 24, 98, 99] {
        let mut g = FormRows::new(500);
        g.set_rows((0..100).map(|i| FormRow::switch(&format!("s{i}"), &format!("Switch {i}"), false)).collect());
        let d = draw(&mut g, 400.0, 100000.0, false, 1.0);
        tap(&mut g, &d, &format!("Switch {n}"));
        let on: Vec<usize> = (0..100).filter(|i| g.value(&format!("s{i}")) == Some(Value::Bool(true))).collect();
        assert_eq!(on, vec![n]);
        assert_eq!(g.take_changes(), vec![(format!("s{n}"), Value::Bool(true))]);
    }
}

#[test]
fn the_keyboard_walks_past_the_old_limit_to_the_last_of_a_hundred_rows() {
    let mut f = FormRows::new(0);
    f.set_rows((0..100).map(|i| FormRow::switch(&format!("s{i}"), "S", false)).collect());
    for _ in 0..99 {
        assert!(f.key(UiKey::Down));
    }
    assert_eq!(f.focused(), Some("s99"));
}

/// F-SDK-227: an on/off switch is read as a switch (the tile ABI toggle, "switch" to a screen reader); a check box stays a button.
/// Written test first: `Role::Switch` did not exist (the red run was the compile error on it).
#[test]
fn a_switch_row_is_read_as_a_switch_and_a_check_box_as_a_button() {
    let mut f = rows();
    let d = draw(&mut f, 800.0, 600.0, false, 1.0);
    assert_eq!(hit_named(&d, "Wi-Fi").1.role, crate::canvas::Role::Switch);
    assert_eq!(hit_named(&d, "Update on its own").1.role, crate::canvas::Role::Button);
}
