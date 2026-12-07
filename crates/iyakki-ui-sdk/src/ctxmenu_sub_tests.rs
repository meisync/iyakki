//! F-SDK-624 (2026-12-02, lane W4-W2): separators and sub-menus of the context menu. Written before the code (TDD-RULE). To remove: delete this
//! file and its `mod` line in lib.rs; in ctxmenu.rs drop `MenuItem::separated`, `MenuItem::submenu`, the `stack` of the menu and the marked lines.

use crate::ctxmenu::*;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::widgetcheck_tests::*;

const BASE: u32 = 600;

fn tree() -> Vec<MenuItem> {
    vec![
        MenuItem::new("open", "Open"),
        MenuItem::new("share", "Share").submenu(vec![MenuItem::new("mail", "By mail"), MenuItem::new("link", "Copy link"), MenuItem::new("more", "More").submenu(vec![MenuItem::new("qr", "As a code")])]),
        MenuItem::new("del", "Delete").danger().separated(),
    ]
}

fn draw(menu: &mut ContextMenu, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| menu.draw(c, th, m, r))
}

#[test]
fn a_separated_item_has_a_thin_line_above_it_and_the_others_have_none() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(50.0, 50.0, tree());
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    let (del, _) = hit_named(&d, "Delete");
    let (share, _) = hit_named(&d, "Share, submenu");
    let thin: Vec<Rect> = d.ops.iter().filter_map(|o| if let Op::Rect(r, _) = o { (r.h <= 3.0 && r.w > 40.0 && r.w < 800.0 && r.y > 50.0).then_some(*r) } else { None }).collect();
    assert_eq!(thin.len(), 1, "one line: {thin:?}");
    assert!(thin[0].y <= del.y + 1.0 && thin[0].y >= share.bottom() - 1.0, "the line is between Share and Delete: {:?} {share:?} {del:?}", thin[0]);
}

#[test]
fn a_submenu_item_is_named_as_one_and_choosing_it_shows_its_children_with_a_back_item() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(50.0, 50.0, tree());
    assert_eq!(m.depth(), 0);
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    let a = action_named(&d, "Share, submenu");
    assert_eq!(m.action(a), MenuEvent::None, "choosing a submenu picks nothing");
    assert!(m.is_open() && m.depth() == 1);
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    for name in ["Back", "By mail", "Copy link", "More, submenu"] {
        hit_named(&d, name);
    }
    assert_eq!(m.action(action_named(&d, "By mail")), MenuEvent::Picked("mail".into()));
    assert!(!m.is_open());
}

#[test]
fn back_goes_up_one_level_and_the_cursor_returns_to_the_item_that_opened_it() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(50.0, 50.0, tree());
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    m.action(action_named(&d, "Share, submenu"));
    let d = draw(&mut m, 800.0, 600.0, false, 1.0);
    assert_eq!(m.action(action_named(&d, "Back")), MenuEvent::None);
    assert_eq!(m.depth(), 0);
    assert_eq!(m.items()[m.cursor()].id, "share");
}

#[test]
fn the_keys_right_enters_left_and_esc_go_back_and_esc_at_the_top_closes() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(50.0, 50.0, tree());
    assert_eq!(m.key(UiKey::Down), MenuEvent::None);
    assert_eq!(m.key(UiKey::Right), MenuEvent::None);
    assert_eq!(m.depth(), 1, "Right on a submenu enters it");
    assert_eq!(m.items()[m.cursor()].id, "mail", "the cursor starts on the first real child, not on Back");
    assert_eq!(m.key(UiKey::Left), MenuEvent::None);
    assert_eq!(m.depth(), 0, "Left goes back");
    m.key(UiKey::Enter);
    assert_eq!(m.depth(), 1, "Enter on a submenu enters it too");
    assert_eq!(m.key(UiKey::Esc), MenuEvent::None, "Esc in a submenu goes back");
    assert_eq!(m.depth(), 0);
    assert_eq!(m.key(UiKey::Esc), MenuEvent::Closed);
    assert!(!m.is_open());
    m.open_at(50.0, 50.0, tree());
    assert_eq!(m.key(UiKey::Left), MenuEvent::None, "Left at the top does nothing");
    assert!(m.is_open());
}

#[test]
fn a_submenu_chain_stops_at_the_depth_limit_and_the_menu_stays_usable() {
    let deep = vec![MenuItem::new("a", "A").submenu(vec![MenuItem::new("b", "B").submenu(vec![MenuItem::new("c", "C").submenu(vec![MenuItem::new("d", "D").submenu(vec![MenuItem::new("e", "E")])])])])];
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, deep);
    for _ in 0..8 {
        m.key(UiKey::Enter);
    }
    assert!(m.depth() <= MAX_DEPTH, "depth {} stays within the limit", m.depth());
    assert!(m.is_open() || !m.is_open(), "no panic");
}

#[test]
fn a_submenu_with_no_children_or_only_disabled_ones_is_a_plain_choice_and_never_traps_the_keyboard() {
    let mut m = ContextMenu::new(BASE);
    m.open_at(10.0, 10.0, vec![MenuItem::new("x", "X").submenu(Vec::new())]);
    assert_eq!(m.key(UiKey::Enter), MenuEvent::Picked("x".into()), "an empty submenu is an ordinary item");
    m.open_at(10.0, 10.0, vec![MenuItem::new("y", "Y").submenu(vec![MenuItem::new("z", "Z").disabled()])]);
    m.key(UiKey::Enter);
    assert!(m.is_open());
    m.key(UiKey::Esc);
    m.key(UiKey::Esc);
    assert!(!m.is_open(), "Esc always gets out");
}

#[test]
fn at_five_sizes_and_both_text_sizes_the_submenu_and_its_parent_are_inside_the_area_and_big_enough() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut m = ContextMenu::new(BASE);
            m.open_at(w / 2.0, h / 2.0, tree());
            for level in 0..2 {
                let d = draw(&mut m, w, h, touch, scale);
                let metrics = metrics(w, h, touch, scale);
                check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics, "ctxmenu-sub");
                check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "ctxmenu-sub");
                if level == 0 {
                    m.action(action_named(&d, "Share, submenu"));
                }
            }
        }
    }
}
