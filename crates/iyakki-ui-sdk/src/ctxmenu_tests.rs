use crate::canvas::{Hit, Role};
use crate::ctxmenu::*;
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::widgetcheck_tests::*;

const BASE: u32 = 600;

fn items() -> Vec<MenuItem> {
    vec![MenuItem::new("open", "Open"), MenuItem::new("copy", "Copy link"), MenuItem::new("paste", "Paste").disabled(), MenuItem::new("rename", "Rename"), MenuItem::new("del", "Delete everything now").danger()]
}

fn many(n: usize) -> Vec<MenuItem> {
    (0..n).map(|i| MenuItem::new(&format!("i{i}"), &format!("Item number {i}"))).collect()
}

fn draw(menu: &mut ContextMenu, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| menu.draw(c, th, m, r))
}

#[test]
fn at_five_sizes_and_both_text_sizes_every_item_is_named_inside_the_area_and_big_enough() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            for anchor in [(0.0, 0.0), (w / 2.0, h / 2.0), (w - 1.0, h - 1.0), (w, 0.0), (0.0, h)] {
                let mut m = ContextMenu::new(BASE);
                assert!(m.open_at(anchor.0, anchor.1, items()));
                let d = draw(&mut m, w, h, touch, scale);
                let metrics = metrics(w, h, touch, scale);
                let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics, "ctxmenu");
                assert!(n >= 2, "the backdrop and at least one item at {w}x{h}");
                check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "ctxmenu");
                let (_, back) = hit_named(&d, "Close menu");
                assert_eq!(back.action, BASE);
                assert!(hit_named(&d, "Open").0.w > 0.0);
            }
        }
    }
}

#[test]
fn the_menu_opens_below_the_point_else_above_it_and_is_pushed_in_from_the_edges() {
    let (w, h) = (800.0, 600.0);
    let mut m = ContextMenu::new(BASE);
    m.open_at(100.0, 100.0, items());
    let r = hit_named(&draw(&mut m, w, h, false, 1.0), "Open").0;
    assert!(r.y >= 100.0 && r.x >= 100.0, "below and to the right of the point: {r:?}");
    m.open_at(100.0, h - 5.0, items());
    let r = hit_named(&draw(&mut m, w, h, false, 1.0), "Delete everything now").0;
    assert!(r.bottom() <= h - 5.0 + 0.5, "above the point near the bottom edge: {r:?}");
    m.open_at(w - 2.0, 100.0, items());
    let r = hit_named(&draw(&mut m, w, h, false, 1.0), "Open").0;
    assert!(r.right() <= w, "pushed in from the right edge: {r:?}");
    assert!(r.x < w - 50.0, "{r:?}");
}

#[test]
fn a_tap_on_an_item_picks_it_a_disabled_one_does_nothing_and_the_backdrop_closes() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(50.0, 50.0, items());
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    assert_eq!(m.action(action_named(&d, "Paste")), MenuEvent::None);
    assert!(m.is_open(), "a disabled item leaves the menu open");
    assert_eq!(m.action(action_named(&d, "Delete everything now")), MenuEvent::Picked("del".into()));
    assert!(!m.is_open());
    assert_eq!(m.action(action_named(&d, "Open")), MenuEvent::None, "closed: nothing");
    m.open_at(50.0, 50.0, items());
    assert_eq!(m.action(BASE), MenuEvent::Closed);
    assert!(!m.is_open());
    assert_eq!(m.action(BASE + 1), MenuEvent::None);
    assert!(!m.owns(BASE - 1) && m.owns(BASE) && m.owns(BASE + ACTIONS - 1) && !m.owns(BASE + ACTIONS));
}

#[test]
fn the_keyboard_walks_the_enabled_items_wraps_jumps_by_letter_picks_and_closes() {
    let mut m = ContextMenu::new(BASE);
    assert_eq!(m.key(UiKey::Down), MenuEvent::None, "a closed menu takes no key");
    m.open_at(0.0, 0.0, items());
    assert_eq!(m.cursor(), 0);
    m.key(UiKey::Down);
    m.key(UiKey::Down);
    assert_eq!(m.cursor(), 3, "Paste is disabled and skipped");
    m.key(UiKey::Down);
    m.key(UiKey::Down);
    assert_eq!(m.cursor(), 0, "wraps");
    m.key(UiKey::Up);
    assert_eq!(m.cursor(), 4);
    m.key(UiKey::Home);
    assert_eq!(m.cursor(), 0);
    m.key(UiKey::End);
    assert_eq!(m.cursor(), 4);
    m.key(UiKey::Char('r'));
    assert_eq!(m.cursor(), 3, "a letter goes to the next item that starts with it");
    m.key(UiKey::Char('p'));
    assert_eq!(m.cursor(), 3, "a disabled item is not a target of a letter");
    m.key(UiKey::Left);
    m.key(UiKey::F(5));
    assert!(m.is_open());
    assert_eq!(m.key(UiKey::Enter), MenuEvent::Picked("rename".into()));
    assert!(!m.is_open());
    m.open_at(0.0, 0.0, items());
    assert_eq!(m.key(UiKey::Char(' ')), MenuEvent::Picked("open".into()));
    m.open_at(0.0, 0.0, items());
    assert_eq!(m.key(UiKey::Esc), MenuEvent::Closed);
    assert!(!m.is_open());
}

#[test]
fn a_menu_with_nothing_to_choose_does_not_open_and_odd_input_is_harmless() {
    let mut m = ContextMenu::new(BASE);
    assert!(!m.open_at(1.0, 1.0, vec![]));
    assert!(!m.open_at(1.0, 1.0, vec![MenuItem::new("a", "A").disabled()]));
    assert!(!m.is_open());
    assert!(m.open_at(f32::NAN, f32::INFINITY, items()));
    for (w, h) in [(0.0, 0.0), (1.0, 1.0), (50.0, 20.0)] {
        draw(&mut m, w, h, true, 3.0);
    }
    assert!(m.open_at(5.0, 5.0, vec![MenuItem::new("x\ny", &"long label ".repeat(300)), MenuItem::new("", "")]));
    let d = draw(&mut m, 320.0, 480.0, true, 3.0);
    assert!(hits(&d).iter().all(|(_, h)| !h.name.contains('\n')));
    assert!(m.open_at(0.0, 0.0, many(100)));
    assert_eq!(m.items().len(), MAX_ITEMS);
    let d = draw(&mut m, 320.0, 480.0, true, 1.0);
    check_hits(&d, Rect::new(0.0, 0.0, 320.0, 480.0), &metrics(320.0, 480.0, true, 1.0), "ctxmenu");
}

#[test]
fn a_menu_taller_than_the_area_shows_a_window_that_follows_the_keyboard_the_wheel_and_a_drag() {
    let (w, h) = (320.0, 480.0);
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, many(30));
    let d = draw(&mut m, w, h, true, 3.0);
    let shown = hits(&d).iter().filter(|(_, x)| x.name.starts_with("Item")).count();
    assert!((1..30).contains(&shown), "{shown}");
    assert!(!hits(&d).iter().any(|(_, x)| x.name == "Item number 29"));
    m.key(UiKey::End);
    let d = draw(&mut m, w, h, true, 3.0);
    assert!(hits(&d).iter().any(|(_, x)| x.name == "Item number 29"), "the cursor is in view");
    assert!(!hits(&d).iter().any(|(_, x)| x.name == "Item number 0"));
    assert!(m.wheel(100));
    let d = draw(&mut m, w, h, true, 3.0);
    assert!(hits(&d).iter().any(|(_, x)| x.name == "Item number 0"));
    // a finger drag moves the window and a drag outside it is not the menu's
    let r = hit_named(&d, "Item number 0").0;
    assert!(!m.gesture(&Gesture::DragStart { x: w + 50.0, y: 1.0 }));
    assert!(m.gesture(&Gesture::DragStart { x: r.x + 2.0, y: r.y + 2.0 }));
    assert!(m.gesture(&Gesture::DragEnd { dx: 0.0, dy: -3.0 * r.h }));
    let d = draw(&mut m, w, h, true, 3.0);
    assert!(!hits(&d).iter().any(|(_, x)| x.name == "Item number 0"));
    m.close();
    assert!(!m.wheel(1) && !m.gesture(&Gesture::DragEnd { dx: 0.0, dy: 0.0 }));
}

#[test]
fn a_long_press_inside_the_area_opens_the_menu_at_the_finger_and_a_tap_does_not() {
    let area = Rect::new(0.0, 0.0, 400.0, 300.0);
    let mut m = ContextMenu::new(BASE);
    assert!(!m.open_on_long_press(&Gesture::Tap { x: 10.0, y: 10.0 }, area, items()));
    assert!(!m.open_on_long_press(&Gesture::LongPress { x: 900.0, y: 10.0 }, area, items()));
    assert!(m.open_on_long_press(&Gesture::LongPress { x: 20.0, y: 30.0 }, area, items()));
    let r = hit_named(&draw(&mut m, 400.0, 300.0, true, 1.0), "Open").0;
    assert!(r.x >= 20.0 && r.y >= 30.0 - 0.5);
}

#[test]
fn the_screen_reader_hears_each_item_as_a_button_and_a_disabled_one_as_disabled() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, items());
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    for name in ["Open", "Copy link", "Rename", "Delete everything now"] {
        let (_, h) = hit_named(&d, name);
        assert_eq!((h.role, h.state), (Role::Button, 0), "{name}");
    }
    let (_, p) = hit_named(&d, "Paste");
    assert_eq!(p.state & Hit::DISABLED, Hit::DISABLED);
}

#[test]
fn a_danger_item_is_drawn_in_the_error_colour_and_a_disabled_one_dimmed() {
    let th = crate::look::Look::default().theme;
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, items());
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    let colour = |t: &str| d.ops.iter().find_map(|o| if let Op::Text { color, text, .. } = o { (text == t).then_some(*color) } else { None }).unwrap();
    assert_eq!(colour("Delete everything now"), th.err);
    assert_eq!(colour("Paste"), th.dim);
    assert_eq!(colour("Open"), th.text);
}

#[test]
fn the_pointer_over_an_item_lights_it() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, items());
    let plain = draw(&mut m, 800.0, 600.0, false, 1.0);
    m.set_hover(Some(BASE + 4));
    let lit = draw(&mut m, 800.0, 600.0, false, 1.0);
    assert_ne!(plain.ops.len(), lit.ops.len(), "one more tinted row");
}

#[test]
fn the_source_has_no_styling_numbers_of_its_own() {
    assert!(crate::lint::style_literals(include_str!("ctxmenu.rs")).is_empty());
}
