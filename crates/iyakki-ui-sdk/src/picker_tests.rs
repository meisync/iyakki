//! F-SDK-600: the `Picker` (select with a search): drawn at the five sizes and text 1x and 3x, keys, the search, the edge cases.

use crate::canvas::{Hit, Role};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::listview::Item;
use crate::picker::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 700;

fn models(n: usize) -> Vec<Item> {
    (0..n).map(|i| Item::new(&format!("m{i:02}"), &format!("Model {i:02}")).with_detail("local")).collect()
}

fn picker(n: usize) -> Picker {
    let mut p = Picker::new(BASE, "Model");
    p.set_options(models(n));
    p
}

fn draw(p: &mut Picker, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        let field = Rect::new(r.x + 8.0, r.y + 8.0, (r.w - 16.0).max(0.0), 40.0);
        p.draw(c, th, m, field, r);
    })
}

const ALL_KEYS: [UiKey; 16] = [
    UiKey::Char('x'),
    UiKey::Char(' '),
    UiKey::Enter,
    UiKey::Backspace,
    UiKey::Delete,
    UiKey::Esc,
    UiKey::Tab,
    UiKey::Up,
    UiKey::Down,
    UiKey::Left,
    UiKey::Right,
    UiKey::Home,
    UiKey::End,
    UiKey::PageDown,
    UiKey::PageUp,
    UiKey::F(5),
];

#[test]
fn the_closed_picker_is_one_named_field_at_every_size() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut p = picker(12);
            p.set_value("m03");
            let d = draw(&mut p, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            assert_eq!(check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "closed picker"), 1);
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "closed picker");
            let (_, hit) = hit_named(&d, "Model");
            assert_eq!((hit.role, hit.value.as_str(), hit.state & Hit::EXPANDED), (Role::Button, "Model 03", 0));
        }
    }
}

#[test]
fn the_open_panel_has_every_control_named_inside_the_pane_and_big_enough() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut p = picker(30);
            p.open();
            let d = draw(&mut p, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "open picker");
            assert!(n >= 5, "the field, the backdrop, the search, a row and Cancel at {w}x{h} text {s}: {n}");
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "open picker");
            hit_named(&d, "Cancel");
            hit_named(&d, "Search");
            assert_eq!(hit_named(&d, "Model").1.state & Hit::EXPANDED, Hit::EXPANDED);
        }
    }
}

#[test]
fn down_opens_the_cursor_starts_on_the_chosen_option_and_enter_chooses_once() {
    let mut p = picker(12);
    p.set_value("m05");
    assert_eq!(p.key(UiKey::Down), PickerEvent::Opened);
    assert!(p.is_open());
    draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(p.key(UiKey::Down), PickerEvent::None);
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("m06".into()));
    assert!(!p.is_open());
    assert_eq!((p.value(), p.value_label().as_str()), (Some("m06"), "Model 06"));
    assert!(p.take_changed());
    assert!(!p.take_changed(), "told once");
    // choosing the same option again is no change
    p.open();
    assert_eq!(p.key(UiKey::Enter), PickerEvent::Chosen("m06".into()));
    assert!(!p.take_changed());
}

#[test]
fn typing_filters_esc_clears_the_filter_then_closes_and_nothing_is_chosen() {
    let mut p = picker(30);
    p.open();
    for c in "model 2".chars() {
        p.key(UiKey::Char(c));
    }
    assert_eq!(p.filter(), "model 2");
    assert_eq!(p.shown().len(), 12);
    p.text("3");
    assert_eq!(p.shown(), vec!["Model 23".to_string()]);
    assert_eq!(p.key(UiKey::Esc), PickerEvent::None);
    assert_eq!(p.filter(), "");
    assert_eq!(p.shown().len(), 30);
    assert_eq!(p.key(UiKey::Esc), PickerEvent::Closed);
    assert_eq!(p.value(), None);
    // the filter is empty again the next time
    p.open();
    assert_eq!(p.filter(), "");
}

#[test]
fn the_search_field_shows_only_for_a_long_list() {
    let mut few = picker(SEARCH_FROM);
    few.open();
    let d = draw(&mut few, 800.0, 480.0, false, 1.0);
    assert!(!d.a11y().iter().any(|n| n.name == "Search"));
    let mut many = picker(SEARCH_FROM + 1);
    many.open();
    let d = draw(&mut many, 800.0, 480.0, false, 1.0);
    assert!(d.a11y().iter().any(|n| n.name == "Search"));
    let mut forced = Picker::new(BASE, "Model");
    forced.search_from = 0;
    forced.set_options(models(3));
    forced.open();
    let d = draw(&mut forced, 800.0, 480.0, false, 1.0);
    assert!(d.a11y().iter().any(|n| n.name == "Search"));
}

#[test]
fn actions_open_close_and_choose_and_a_foreign_action_is_not_ours() {
    let mut p = picker(12);
    assert!(p.owns(BASE) && p.owns(BASE + ACTIONS - 1) && !p.owns(BASE - 1) && !p.owns(BASE + ACTIONS));
    assert_eq!(p.action(5), PickerEvent::None);
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    let field = action_named(&d, "Model");
    assert_eq!(p.action(field), PickerEvent::Opened);
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(p.action(action_named(&d, "Cancel")), PickerEvent::Closed);
    p.open();
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(p.action(action_named(&d, "Behind the dialog")), PickerEvent::Closed);
    p.open();
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(p.action(action_named(&d, "Model 04")), PickerEvent::Chosen("m04".into()));
    assert!(!p.is_open());
    // a row action while closed does nothing
    assert_eq!(p.action(BASE + 8 + 8), PickerEvent::None);
}

#[test]
fn a_disabled_picker_never_opens_and_says_so_to_the_screen_reader() {
    let mut p = picker(5);
    p.disabled = true;
    assert_eq!(p.key(UiKey::Enter), PickerEvent::None);
    assert_eq!(p.open(), PickerEvent::None);
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(hit_named(&d, "Model").1.state & Hit::DISABLED, Hit::DISABLED);
    assert_eq!(p.action(BASE), PickerEvent::None);
    assert!(!p.is_open());
}

#[test]
fn a_value_that_is_not_an_option_is_refused_and_a_replaced_list_drops_a_gone_value() {
    let mut p = picker(5);
    assert!(!p.set_value("nope"));
    assert_eq!(p.value(), None);
    assert!(p.set_value("m04"));
    p.take_changed();
    p.set_options(models(3));
    assert_eq!(p.value(), None);
    assert!(p.take_changed());
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert_eq!(hit_named(&d, "Model").1.value, "", "the placeholder shows, not a value");
}

#[test]
fn no_options_one_option_and_an_empty_label_draw_and_keep_their_names() {
    for n in [0usize, 1] {
        for (w, h, touch) in SIZES {
            for s in SCALES {
                let mut p = picker(n);
                p.label = String::new();
                p.open();
                let d = draw(&mut p, w, h, touch, s);
                let m = metrics(w, h, touch, s);
                check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "small picker");
                hit_named(&d, "Choose");
                let _ = p.key(UiKey::Enter);
            }
        }
    }
}

#[test]
fn an_input_method_text_and_a_huge_paste_go_to_the_search_and_are_cut() {
    let mut p = picker(30);
    p.text("ignored while closed");
    assert_eq!(p.filter(), "");
    p.open();
    p.text("Mod\u{e9}l \u{6f22}\u{5b57}");
    assert!(p.shown().is_empty());
    let d = draw(&mut p, 800.0, 480.0, false, 1.0);
    assert!(d.a11y().iter().any(|n| n.name == "Search"));
    p.text(&"x".repeat(100_000));
    assert!(p.filter().chars().count() <= crate::listview::MAX_FILTER);
    p.text("\u{7}\n");
    draw(&mut p, 320.0, 480.0, true, 3.0);
}

#[test]
fn no_key_panics_open_or_closed_at_any_count_of_options() {
    for n in [0usize, 1, 2, 9, 70] {
        for open in [false, true] {
            for k in ALL_KEYS {
                let mut p = picker(n);
                if open {
                    p.open();
                }
                let _ = p.key(k);
                p.wheel(3);
                p.wheel(-30);
                draw(&mut p, 360.0, 740.0, true, 1.0);
            }
        }
    }
}

#[test]
fn the_wheel_scrolls_the_open_panel_and_is_ignored_when_closed() {
    let mut p = picker(60);
    p.wheel(-5);
    p.open();
    let names = |d: DisplayList| d.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>();
    let before = names(draw(&mut p, 800.0, 480.0, false, 1.0));
    p.wheel(-5);
    let after = names(draw(&mut p, 800.0, 480.0, false, 1.0));
    assert_ne!(before, after);
}
