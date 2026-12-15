use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::*;
use crate::look::Look;
use crate::size::Metrics;

fn items() -> Vec<Item> {
    vec![
        Item::new("a", "Alpha report").with_detail("12 KB"),
        Item::new("b", "beta notes").with_detail("3 KB"),
        Item::new("c", "Gamma report"),
        Item::new("d", "Delta"),
    ]
}

fn list(mode: Select) -> ListView {
    let mut l = ListView::new(900, mode);
    l.set_items(items());
    l
}

fn draw(l: &mut ListView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    l.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn type_text(l: &mut ListView, s: &str) {
    for ch in s.chars() {
        assert!(l.key(UiKey::Char(ch)), "{ch}");
    }
}

fn action_named(d: &DisplayList, name: &str) -> u32 {
    d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn the_filter_keeps_items_holding_every_word_in_the_label_or_the_detail_whatever_the_case() {
    let mut l = list(Select::None);
    assert_eq!(l.shown().len(), 4);
    l.set_filter("REPORT");
    assert_eq!(l.shown(), ["Alpha report", "Gamma report"]);
    l.set_filter("report alpha");
    assert_eq!(l.shown(), ["Alpha report"]);
    l.set_filter("3 kb");
    assert_eq!(l.shown(), ["beta notes"], "the detail counts too");
    l.set_filter("nothing like this");
    assert!(l.shown().is_empty());
    l.set_filter("   ");
    assert_eq!(l.shown().len(), 4, "blanks only keep everything");
    assert!(matches("", "x", ""));
}

#[test]
fn typing_edits_the_filter_backspace_and_escape_undo_it_and_escape_with_no_filter_is_left_to_the_app() {
    let mut l = list(Select::Single);
    type_text(&mut l, "rep");
    assert_eq!(l.pick.filter(), "rep");
    assert_eq!(l.shown().len(), 2);
    assert!(l.key(UiKey::Backspace));
    assert_eq!(l.pick.filter(), "re");
    assert!(l.key(UiKey::Esc));
    assert_eq!(l.pick.filter(), "");
    assert!(!l.key(UiKey::Esc), "nothing to clear: the app may use Esc");
    assert!(!l.key(UiKey::Backspace));
    // pasted text goes in too, control characters do not
    l.text("al\tpha");
    assert_eq!(l.pick.filter(), "alpha");
    // a leading space is not a filter
    l.set_filter("");
    assert!(!l.key(UiKey::Char(' ')) || l.pick.filter().is_empty());
    let long = "x".repeat(500);
    l.set_filter(&long);
    assert_eq!(l.pick.filter().chars().count(), MAX_FILTER);
}

#[test]
fn one_choice_replaces_the_earlier_one_and_enter_chooses_and_activates() {
    let mut l = list(Select::Single);
    l.key(UiKey::Down);
    l.key(UiKey::Enter);
    assert_eq!(l.selection(), ["b"]);
    assert_eq!(l.take_activated().as_deref(), Some("b"));
    assert_eq!(l.take_activated(), None, "taken once");
    assert!(l.take_changed());
    assert!(!l.take_changed());
    l.key(UiKey::Down);
    l.key(UiKey::Enter);
    assert_eq!(l.selection(), ["c"]);
    // choosing the same again changes nothing
    assert!(!l.select("c"));
    assert!(!l.select("nope"));
}

#[test]
fn many_choices_toggle_with_space_and_taps_and_all_and_none_act_on_what_is_shown() {
    let mut l = list(Select::Multi);
    l.key(UiKey::Char(' '));
    l.key(UiKey::Down);
    l.key(UiKey::Down);
    l.key(UiKey::Char(' '));
    assert_eq!(l.selection(), ["a", "c"]);
    l.key(UiKey::Char(' '));
    assert_eq!(l.selection(), ["a"]);
    // All chooses the rows the filter shows, and leaves the others alone
    l.pick.clear_choice();
    l.set_filter("report");
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    l.action(action_named(&d, "All"));
    assert_eq!(l.selection(), ["a", "c"]);
    // the choice survives a new filter, and None clears it
    l.set_filter("delta");
    assert_eq!(l.selection(), ["a", "c"], "chosen items stay chosen while hidden");
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    l.action(action_named(&d, "None"));
    assert!(l.selection().is_empty());
    // a tap on a row flips it; Enter activates without changing the choice
    l.set_filter("");
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    l.action(action_named(&d, "Delta"));
    assert_eq!(l.selection(), ["d"]);
    l.action(action_named(&d, "Delta"));
    assert!(l.selection().is_empty());
    l.key(UiKey::Enter);
    assert_eq!(l.take_activated().as_deref(), Some("d"), "the cursor was left on the tapped row");
    assert!(l.selection().is_empty());
}

#[test]
fn a_list_that_only_shows_cannot_choose_and_a_tap_activates() {
    let mut l = list(Select::None);
    assert!(!l.select("a"));
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    l.action(action_named(&d, "Delta"));
    assert!(l.selection().is_empty());
    assert_eq!(l.take_activated().as_deref(), Some("d"));
    assert!(!d.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "All")), "no All and None buttons without many choices");
}

#[test]
fn new_items_drop_choices_that_are_gone_keep_the_cursor_in_range_and_say_so() {
    let mut l = list(Select::Multi);
    l.select("a");
    l.select("d");
    l.key(UiKey::Down);
    l.key(UiKey::Down);
    l.key(UiKey::Down);
    assert_eq!(l.cursor_id(), Some("d"));
    l.set_items(vec![Item::new("a", "Alpha"), Item::new("z", "Zed")]);
    assert_eq!(l.selection(), ["a"]);
    assert_eq!(l.cursor_id(), Some("z"), "the cursor is clamped to the last row");
    assert!(l.take_changed());
    l.set_items(vec![]);
    assert_eq!(l.cursor_id(), None);
    assert!(!l.key(UiKey::Enter), "Enter on an empty list is left to the app");
}

#[test]
fn the_cursor_moves_and_scrolls_a_long_list_and_the_wheel_scrolls_without_moving_the_choice() {
    let mut l = ListView::new(900, Select::Single);
    l.set_items((0..100).map(|i| Item::new(&format!("i{i}"), &format!("Item {i}"))).collect());
    let d = draw(&mut l, 500.0, 300.0, false, 1.0);
    let rows = d.ops.iter().filter(|o| matches!(o, Op::Hit(_, h) if h.name.starts_with("Item "))).count();
    assert!((2..64).contains(&rows), "{rows}");
    for _ in 0..40 {
        l.key(UiKey::Down);
    }
    assert_eq!(l.cursor_id(), Some("i40"));
    let d = draw(&mut l, 500.0, 300.0, false, 1.0);
    assert!(d.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Item 40")), "the cursor row is in view");
    l.wheel(10);
    let d = draw(&mut l, 500.0, 300.0, false, 1.0);
    assert!(!d.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Item 40")), "scrolled away from the cursor row");
    assert_eq!(l.cursor_id(), Some("i40"));
    for _ in 0..200 {
        l.key(UiKey::Down);
    }
    assert_eq!(l.cursor_id(), Some("i99"));
    for _ in 0..200 {
        l.key(UiKey::Up);
    }
    assert_eq!(l.cursor_id(), Some("i0"));
}

#[test]
fn rows_say_chosen_and_checked_to_a_screen_reader_and_the_footer_counts() {
    let mut l = list(Select::Multi);
    l.select("a");
    l.set_filter("report");
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    let a = d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Alpha report").then(|| h.clone()) } else { None }).unwrap();
    assert!(a.state & crate::canvas::Hit::SELECTED != 0 && a.state & crate::canvas::Hit::CHECKED != 0);
    assert_eq!(a.value, "12 KB");
    let g = d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Gamma report").then(|| h.clone()) } else { None }).unwrap();
    assert_eq!(g.state, 0);
    assert!(d.texts().iter().any(|t| *t == "2 of 4 · 1 chosen"), "{:?}", d.texts());
    l.set_filter("zzz");
    let d = draw(&mut l, 700.0, 500.0, false, 1.0);
    assert!(d.texts().iter().any(|t| t.contains("Nothing matches \"zzz\"")), "{:?}", d.texts());
    let mut e = ListView::new(900, Select::None);
    let d = draw(&mut e, 700.0, 500.0, false, 1.0);
    assert!(d.texts().iter().any(|t| t.contains("Nothing here yet")));
}

#[test]
fn every_control_has_a_name_stays_inside_the_area_and_is_big_enough_at_every_size() {
    for (w, h, touch, scale) in [(320.0f32, 480.0f32, true, 1.0f32), (400.0, 300.0, false, 1.0), (900.0, 600.0, false, 1.5), (1600.0, 900.0, false, 1.0), (320.0, 480.0, true, 2.0)] {
        for mode in [Select::None, Select::Single, Select::Multi] {
            let mut l = list(mode);
            l.set_filter("a");
            l.select("a");
            let m = Metrics::new(w, h, 1.0, scale, touch);
            let d = draw(&mut l, w, h, touch, scale);
            let mut seen = 0;
            for o in &d.ops {
                if let Op::Hit(r, hit) = o {
                    seen += 1;
                    assert!(!hit.name.is_empty());
                    assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} outside at {w}x{h} {mode:?}: {r:?}", hit.name);
                    assert!(r.h >= m.min_target() - 0.5, "{} too low at {w}x{h}: {}", hit.name, r.h);
                    assert!(l.owns(hit.action), "{}", hit.name);
                }
            }
            assert!(seen >= 3, "{w}x{h} {mode:?}: {seen}");
        }
    }
}

#[test]
fn actions_of_other_parts_are_not_taken() {
    let mut l = list(Select::Single);
    assert!(!l.owns(899) && !l.owns(900 + ACTIONS) && l.owns(900));
    assert!(!l.action(5));
    assert!(l.action(900));
}

// ---- the nav and card styles (the Radio page of the older tile) -----------------------------------------------------------------------------

fn cards() -> ListView {
    let mut l = ListView::new(900, Select::Single);
    l.style = ListStyle::Cards;
    l.pick.searchable = true;
    l.top_button = Some(("Search (/)".into(), 77));
    l.set_items(vec![
        Item::new("0", "First").with_sub("https://a.example.org/live").with_number("01").with_active(true),
        Item::new("1", "Second").with_sub("https://b.example.org/live").with_number("02").with_detail("trusted certificate"),
        Item::new("2", "Third").with_sub("https://c.example.org/live").with_number("03"),
    ]);
    l
}

fn texts_of(d: &DisplayList) -> Vec<String> {
    d.texts().iter().map(|s| s.to_string()).collect()
}

#[test]
fn a_card_shows_its_number_its_address_and_its_buttons_only_under_the_cursor() {
    let mut l = cards();
    l.row_buttons = vec![("Keep (a)".into(), 78), ("Forget trust (f)".into(), 79)];
    let d = draw(&mut l, 900.0, 500.0, false, 1.0);
    let t = texts_of(&d);
    assert!(t.contains(&"02".to_string()) && t.contains(&"https://b.example.org/live".to_string()), "{t:?}");
    assert!(!t.contains(&"01".to_string()), "the active card shows the level display, not its number");
    assert_eq!(action_named(&d, "Keep (a)"), 78);
    assert_eq!(action_named(&d, "Forget trust (f)"), 79);
    assert_eq!(d.a11y().iter().filter(|n| n.name == "Keep (a)").count(), 1, "one set of buttons, on the cursor's card");
    assert_eq!(action_named(&d, "Search (/)"), 77, "the top button is in the search row");
    // a tap on a button reaches the button, not the card under it
    for (name, action) in [("Keep (a)", 78), ("Forget trust (f)", 79)] {
        let r = d.a11y().into_iter().find(|n| n.name == name).unwrap().rect;
        assert_eq!(d.hit_test(r.x + r.w / 2.0, r.y + r.h / 2.0).map(|h| h.action), Some(action), "{name}");
    }
    // the cursor moves: the buttons follow it
    assert!(l.key(UiKey::Down));
    let d2 = draw(&mut l, 900.0, 500.0, false, 1.0);
    let at = |d: &DisplayList, n: &str| d.a11y().into_iter().find(|x| x.name == n).map(|x| x.rect.y).unwrap();
    assert!(at(&d2, "Keep (a)") > at(&d, "Keep (a)"));
}

#[test]
fn a_card_list_draws_no_panel_of_its_own_and_the_filter_finds_the_address() {
    let mut l = cards();
    let panel = Look::default().theme.panel;
    let d = draw(&mut l, 900.0, 500.0, false, 1.0);
    assert!(!d.ops.iter().any(|o| matches!(o, Op::RoundRect(r, _, c) if *c == panel && r.w >= 899.0)), "the wallpaper shows between the cards");
    l.set_filter("b.example");
    assert_eq!(l.shown(), ["Second"], "the second line is searched too");
}

#[test]
fn a_nav_list_has_a_heading_a_button_at_its_foot_and_tints_the_chosen_row() {
    let mut l = ListView::new(900, Select::Single);
    l.style = ListStyle::Nav;
    l.heading = "LANGUAGES".into();
    l.foot_button = Some(("+ Add station (n)".into(), 55));
    l.set_items(vec![Item::new("0", "My stations").with_detail("0"), Item::new("1", "Tamil").with_detail("16")]);
    l.select("1");
    let d = draw(&mut l, 300.0, 400.0, false, 1.0);
    let t = texts_of(&d);
    assert!(t.contains(&"LANGUAGES".to_string()) && t.contains(&"16".to_string()), "{t:?}");
    assert_eq!(action_named(&d, "+ Add station (n)"), 55);
    let accent = Look::default().theme.accent;
    assert!(d.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if c[..3] == accent[..3] && c[3] < 255)), "the chosen row is tinted in the accent");
}

#[test]
fn the_new_styles_keep_every_control_named_inside_the_area_and_a_finger_high_on_touch() {
    for (w, h, touch, scale) in [(360.0, 740.0, true, 1.0), (800.0, 480.0, false, 1.0), (1280.0, 720.0, false, 3.0), (360.0, 740.0, true, 3.0)] {
        let mut l = cards();
        l.row_buttons = vec![("Keep (a)".into(), 78)];
        let d = draw(&mut l, w, h, touch, scale);
        for n in d.a11y() {
            assert!(!n.name.is_empty());
            assert!(n.rect.x >= -0.5 && n.rect.right() <= w + 0.5 && n.rect.y >= -0.5 && n.rect.bottom() <= h + 0.5, "{} {:?} in {w}x{h}", n.name, n.rect);
            if touch {
                assert!(n.rect.h >= 43.9, "{} is {} high", n.name, n.rect.h);
            }
        }
    }
}

#[test]
fn a_name_only_filter_ignores_the_detail_keeps_pinned_items_and_names_its_field() {
    let mut l = list(Select::Single);
    l.name_only = true;
    l.search_label = "Search names".into();
    l.set_items(vec![Item::new("a", "Alpha").with_detail("12 KB").with_pinned(true), Item::new("b", "beta").with_detail("12 KB"), Item::new("c", "Gamma")]);
    l.set_filter("12");
    assert_eq!(l.shown(), ["Alpha"], "the detail is not searched; the pinned item stays");
    l.set_filter("AM");
    assert_eq!(l.shown(), ["Alpha", "Gamma"], "a part of a name, any case");
    l.set_filter("zz");
    l.foot_text = Some("0 of 2".into());
    let d = draw(&mut l, 360.0, 400.0, false, 1.0);
    assert!(d.texts().contains(&"0 of 2"));
    assert!(d.texts().iter().any(|t| t.starts_with("Nothing matches")), "the line under the pinned item: {:?}", d.texts());
    assert!(d.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Search names")));
}

// ---- reordering by a finger: pick up with a long press, carry, a drop mark, drop (F-SDK-7442)

use crate::event::Gesture;

/// Twelve rows (a long list: more than the pane shows), the first a heading, reorderable.
fn long_reorder_list() -> ListView {
    let mut l = ListView::new(900, Select::None);
    let mut v: Vec<Item> = (0..12).map(|i| Item::new(&format!("i{i}"), &format!("Item {i}"))).collect();
    v[0].heading = true;
    l.set_items(v);
    l.reorder = true;
    l
}

/// The middle of the row `shown_from_top` places under the top of the rows, as drawn now (after a draw).
fn row_middle(l: &ListView, shown_from_top: usize) -> (f32, f32) {
    let a = l.rows_area();
    (a.x + a.w / 2.0, a.y + (shown_from_top as f32 + 0.5) * l.pick.pitch)
}

fn lines_of(d: &DisplayList) -> Vec<[f32; 4]> {
    d.ops.iter().filter_map(|o| if let Op::Line(p, _, _) = o { Some(*p) } else { None }).collect()
}

#[test]
fn a_list_that_is_not_reorderable_does_not_take_a_long_press_or_a_held_drag() {
    let mut l = long_reorder_list();
    l.reorder = false;
    draw(&mut l, 400.0, 400.0, true, 1.0);
    let (x, y) = row_middle(&l, 2);
    assert!(!l.gesture(&Gesture::LongPress { x, y }));
    assert!(!l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: 40.0 }));
    assert!(l.carrying().is_none() && l.take_dropped().is_none());
}

#[test]
fn a_long_press_picks_a_row_up_a_held_drag_moves_a_mark_to_the_row_under_the_finger_and_lifting_drops_it_there() {
    let mut l = long_reorder_list();
    draw(&mut l, 400.0, 400.0, true, 1.0);
    assert!(l.pick.visible_rows < 11, "a list long enough to scroll");
    let (x, y) = row_middle(&l, 2);
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    assert_eq!(l.carrying(), Some("i2"));
    // no mark while the finger is still over the row it picked up
    let d = draw(&mut l, 400.0, 400.0, true, 1.0);
    assert!(lines_of(&d).is_empty() && l.drop_target().is_none());
    // the finger moves two rows down: the mark is the line on the top edge of that row, in the accent
    let pitch = l.pick.pitch;
    assert!(l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: 2.0 * pitch }));
    assert_eq!(l.drop_target().as_deref(), Some("i4"));
    let a = l.rows_area();
    let d = draw(&mut l, 400.0, 400.0, true, 1.0);
    let lines = lines_of(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!((lines[0][1] - (a.y + 4.0 * pitch)).abs() < pitch / 2.0 && lines[0][1] == lines[0][3], "a level line at the top of the row under the finger: {lines:?} area {a:?} pitch {pitch}");
    let th = crate::look::Look::default().theme;
    assert!(d.ops.iter().any(|o| matches!(o, Op::Line(_, _, col) if *col == th.accent)));
    // lifting there drops it: the two ids, once;
    assert!(l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: 2.0 * pitch }));
    assert_eq!(l.take_dropped(), Some(("i2".to_string(), "i4".to_string())));
    assert!(l.take_dropped().is_none() && l.carrying().is_none() && l.drop_target().is_none());
    assert!(lines_of(&draw(&mut l, 400.0, 400.0, true, 1.0)).is_empty(), "the mark is gone");
}

#[test]
fn a_heading_cannot_be_picked_up_but_it_is_a_target_marked_by_an_outline_and_dropping_on_the_row_it_came_from_or_off_the_list_drops_nothing() {
    let mut l = long_reorder_list();
    draw(&mut l, 400.0, 400.0, true, 1.0);
    let (hx, hy) = row_middle(&l, 0);
    assert!(!l.gesture(&Gesture::LongPress { x: hx, y: hy }), "row 0 is a heading");
    assert!(l.carrying().is_none());
    let (x, y) = row_middle(&l, 3);
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    // up over the heading: an outline, not a line
    let pitch = l.pick.pitch;
    l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: -3.0 * pitch });
    assert_eq!(l.drop_target().as_deref(), Some("i0"));
    let d = draw(&mut l, 400.0, 400.0, true, 1.0);
    assert!(lines_of(&d).is_empty());
    let a = l.rows_area();
    assert!(d.ops.iter().any(|o| matches!(o, Op::Outline(r, ..) if (r.y - a.y).abs() < 1.0)), "the heading is outlined");
    // back over the row it came from: nothing to drop
    l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: 0.0 });
    assert!(l.drop_target().is_none());
    l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: 0.0 });
    assert!(l.take_dropped().is_none());
    // off the list entirely (above it): no target, nothing dropped
    let (x, y) = row_middle(&l, 3);
    l.gesture(&Gesture::LongPress { x, y });
    l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: -10_000.0 });
    assert!(l.drop_target().is_none());
    l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: -10_000.0 });
    assert!(l.take_dropped().is_none() && l.carrying().is_none());
}

#[test]
fn carrying_a_row_to_the_edge_of_a_long_list_scrolls_it_so_a_row_that_was_out_of_sight_can_be_the_target_and_escape_puts_it_down() {
    let mut l = long_reorder_list();
    draw(&mut l, 400.0, 400.0, true, 1.0);
    let first_hidden = l.pick.visible_rows;
    let (x, y) = row_middle(&l, 1);
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    assert_eq!(l.carrying(), Some("i1"));
    // the finger goes to the bottom of the rows: each held move there takes the list on by a row
    let a = l.rows_area();
    let to_bottom = a.bottom() - y - 1.0;
    let before = l.pick.scroll;
    for _ in 0..4 {
        l.gesture(&Gesture::HeldDrag { dx: 0.0, dy: to_bottom });
        draw(&mut l, 400.0, 400.0, true, 1.0);
    }
    assert!(l.pick.scroll > before, "the list scrolled while the finger waited at the edge");
    let target = l.drop_target().expect("a row under the finger").to_string();
    let n: usize = target.trim_start_matches('i').parse().unwrap();
    assert!(n >= first_hidden, "the target {target} was out of sight when the row was picked up");
    l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: to_bottom });
    assert_eq!(l.take_dropped(), Some(("i1".to_string(), target)));
    // Esc while carrying puts the row down: no drop, the key is used
    draw(&mut l, 400.0, 400.0, true, 1.0);
    let (x, y) = row_middle(&l, 2);
    l.gesture(&Gesture::LongPress { x, y });
    assert!(l.carrying().is_some());
    assert!(l.key(UiKey::Esc));
    assert!(l.carrying().is_none() && l.drop_target().is_none());
    l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: 100.0 });
    assert!(l.take_dropped().is_none());
}

#[test]
fn a_quick_drag_still_scrolls_a_reorderable_list_and_picks_nothing_up() {
    let mut l = long_reorder_list();
    draw(&mut l, 400.0, 400.0, true, 1.0);
    let (x, y) = row_middle(&l, 3);
    assert!(l.gesture(&Gesture::DragStart { x, y }));
    let pitch = l.pick.pitch;
    assert!(l.gesture(&Gesture::Drag { dx: 0.0, dy: -2.0 * pitch }));
    assert!(l.gesture(&Gesture::DragEnd { dx: 0.0, dy: -2.0 * pitch }));
    assert_eq!(l.pick.scroll, 2);
    assert!(l.carrying().is_none() && l.take_dropped().is_none());
}

// ---- the id range of a list (a regression of the Jobs list merge, found by the gate: the Board's own buttons at 600 were swallowed by its table list at 500)

#[test]
fn a_list_without_row_buttons_owns_exactly_the_old_range_so_its_neighbours_keep_their_ids() {
    assert_eq!(ACTIONS, 72, "the advertised range of a list is what every composite widget and every app counted on: 8 control ids and 64 rows");
    let mut l = ListView::new(500, Select::Single);
    l.set_items(vec![Item::new("a", "A"), Item::new("b", "B")]);
    assert!(l.owns(500) && l.owns(500 + ACTIONS - 1), "its own range");
    assert!(!l.owns(500 + ACTIONS), "the first id after the range belongs to somebody else");
    assert!(!l.owns(600), "an app button at 600 is not a list's");
}

#[test]
fn a_list_whose_rows_carry_buttons_also_owns_the_button_ids_and_only_while_it_has_them() {
    let mut l = ListView::new(500, Select::Single);
    l.set_items(vec![Item::new("a", "A").with_buttons(&["Log", "Stop"]), Item::new("b", "B")]);
    let first_button = 500 + ACTIONS;
    assert!(l.owns(first_button) && l.owns(first_button + 64 * MAX_ROW_BUTTONS as u32 - 1), "the button ids follow the range");
    assert!(!l.owns(first_button + 64 * MAX_ROW_BUTTONS as u32), "and stop at the last slot");
    l.set_items(vec![Item::new("a", "A")]);
    assert!(!l.owns(first_button), "with no button on any row the extra ids are given back");
}
