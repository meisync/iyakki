use crate::canvas::{Hit, Role};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::tabs::*;
use crate::widgetcheck_tests::*;

const LABELS: [&str; 4] = ["Overview", "Network", "Sound", "Privacy and security"];

fn draw(t: &TabStrip, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

#[test]
fn the_first_label_is_chosen_a_tap_or_a_key_changes_it_and_the_change_is_told_once() {
    let mut t = TabStrip::tabs(300, &LABELS);
    assert_eq!((t.selected(), t.selected_label()), (0, Some("Overview")));
    let d = draw(&t, 900.0, 400.0, false, 1.0);
    assert!(t.action(action_named(&d, "Sound")));
    assert_eq!(t.selected(), 2);
    assert_eq!(t.take_changed(), Some(2));
    assert_eq!(t.take_changed(), None, "told once");
    assert!(t.action(action_named(&d, "Sound")));
    assert_eq!(t.take_changed(), None, "the same tab again is no change");
    assert!(t.key(UiKey::Left));
    assert_eq!(t.take_changed(), Some(1));
    assert!(t.key(UiKey::Right) && t.key(UiKey::Right));
    assert_eq!(t.selected(), 3);
    assert!(!t.key(UiKey::Right), "at the end the key is the app's");
    t.set_selected(0);
    assert!(!t.key(UiKey::Left), "at the start too");
    assert_eq!(t.take_changed(), Some(3), "the last change stays until asked");
    t.set_selected(99);
    assert_eq!(t.selected(), 0, "out of range does nothing");
    assert!(!t.key(UiKey::Enter) && !t.key(UiKey::Char('x')) && !t.key(UiKey::Tab));
    assert!(!t.action(5), "not ours");
    assert!(t.owns(300) && t.owns(300 + ACTIONS - 1) && !t.owns(299) && !t.owns(300 + ACTIONS));
}

#[test]
fn the_screen_reader_hears_tabs_with_the_chosen_one_selected() {
    let mut t = TabStrip::tabs(0, &LABELS);
    t.set_selected(1);
    let d = draw(&t, 900.0, 400.0, false, 1.0);
    for (i, name) in LABELS.iter().enumerate() {
        let (_, h) = hit_named(&d, name);
        assert_eq!(h.role, Role::Tab);
        assert_eq!(h.state & Hit::SELECTED != 0, i == 1, "{name}");
        assert_eq!(h.action, i as u32);
    }
}

#[test]
fn tabs_that_do_not_fit_on_one_line_go_on_the_next_and_a_segmented_control_fills_its_line_in_equal_parts() {
    let t = TabStrip::tabs(0, &LABELS);
    let wide = draw(&t, 1280.0, 400.0, false, 1.0);
    let ys: Vec<f32> = LABELS.iter().map(|n| hit_named(&wide, n).0.y).collect();
    assert!(ys.iter().all(|y| (y - ys[0]).abs() < 0.5), "one line: {ys:?}");
    let narrow = draw(&t, 320.0, 400.0, true, 1.0);
    let ys: Vec<f32> = LABELS.iter().map(|n| hit_named(&narrow, n).0.y).collect();
    assert!(ys.last().unwrap() > &ys[0], "wrapped onto more lines: {ys:?}");
    // the used height covers every line
    record(320.0, 400.0, true, 1.0, &mut |c, th, m, r| assert!(t.draw(c, th, m, r) >= 2.0 * m.min_target(), "the used height covers every line"));
    let s = TabStrip::segmented(0, &["Day", "Week", "Month"]);
    let d = draw(&s, 600.0, 200.0, false, 1.0);
    let rects: Vec<Rect> = ["Day", "Week", "Month"].iter().map(|n| hit_named(&d, n).0).collect();
    assert!((rects[0].w - rects[1].w).abs() < 0.5 && (rects[1].w - rects[2].w).abs() < 0.5, "{rects:?}");
    assert!((rects[2].right() - 600.0).abs() < 0.5 && rects[0].x.abs() < 0.5, "fills the line: {rects:?}");
}

#[test]
fn a_segmented_control_fills_the_chosen_part_in_the_accent_and_tabs_draw_a_rule_under_the_chosen_tab() {
    let mut s = TabStrip::segmented(0, &["Day", "Week"]);
    s.set_selected(1);
    let d = draw(&s, 400.0, 100.0, false, 1.0);
    let accent = crate::look::Look::default().theme.accent;
    let (week, _) = hit_named(&d, "Week");
    assert!(
        d.ops.iter().any(|o| matches!(o, crate::list::Op::RoundRect(r, _, c) if *c == accent && (r.x - week.x).abs() < 0.5 && (r.w - week.w).abs() < 0.5)),
        "the chosen part is filled"
    );
    let mut t = TabStrip::tabs(0, &["A", "B"]);
    t.set_selected(1);
    let d = draw(&t, 400.0, 100.0, false, 1.0);
    let (b, _) = hit_named(&d, "B");
    assert!(d.ops.iter().any(|o| matches!(o, crate::list::Op::Rect(r, c) if *c == accent && (r.x - b.x).abs() < 0.5 && r.bottom() <= b.bottom() + 0.5 && r.bottom() > b.bottom() - 4.0)), "a rule in the accent under the chosen tab");
}

#[test]
fn a_label_wider_than_the_strip_is_shortened_and_an_empty_strip_draws_nothing() {
    let t = TabStrip::tabs(0, &["A name much too long to ever fit in a phone-sized strip of tabs, really"]);
    let d = draw(&t, 320.0, 200.0, true, 1.0);
    assert!(d.texts().iter().any(|s| s.ends_with('\u{2026}')), "{:?}", d.texts());
    check_hits(&d, Rect::new(0.0, 0.0, 320.0, 200.0), &metrics(320.0, 200.0, true, 1.0), "TabStrip");
    let e = TabStrip::tabs(0, &[]);
    assert!(e.is_empty() && e.selected_label().is_none());
    let d = draw(&e, 320.0, 200.0, true, 1.0);
    assert!(d.ops.is_empty());
    let mut e = e;
    assert!(!e.key(UiKey::Right), "nothing to move to");
    assert!(e.action(0), "the number is ours, and nothing happens");
    assert_eq!(e.take_changed(), None);
}

#[test]
fn replacing_the_labels_keeps_the_choice_on_the_same_number_and_there_are_at_most_so_many() {
    let mut t = TabStrip::tabs(0, &LABELS);
    t.set_selected(3);
    t.set_labels(&["One", "Two"]);
    assert_eq!((t.selected(), t.len()), (1, 2));
    let many: Vec<String> = (0..40).map(|i| format!("T{i}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let t = TabStrip::segmented(0, &refs);
    assert_eq!(t.len(), MAX_TABS);
    assert_eq!(t.labels()[0], "T0");
}

#[test]
fn every_control_has_a_name_is_big_enough_and_stays_inside_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            for t in [TabStrip::tabs(40, &LABELS), TabStrip::segmented(40, &LABELS)] {
                let area = Rect::new(0.0, 0.0, w, h);
                let d = draw(&t, w, h, touch, scale);
                let m = metrics(w, h, touch, scale);
                let n = check_hits(&d, area, &m, "TabStrip");
                check_ink_inside(&d, area, "TabStrip");
                assert_eq!(n, LABELS.len(), "{w}x{h} text {scale}: every label has a control");
                for (_, hit) in hits(&d) {
                    assert!(t.owns(hit.action));
                }
            }
        }
    }
}
