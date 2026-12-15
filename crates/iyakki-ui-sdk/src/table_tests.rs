use crate::canvas::{Hit, Role};
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::listview::Select;
use crate::table::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 700;

fn cols() -> Vec<Column> {
    vec![
        Column::weight("name", "Name", 3.0).priority(0),
        Column::fixed("port", "Port", 5.0).right().priority(2),
        Column::weight("note", "Note", 2.0).priority(1),
        Column::weight("owner", "Owner", 1.0).priority(3).unsortable(),
    ]
}

fn rows(n: usize) -> Vec<Row> {
    (0..n)
        .map(|i| {
            let r = Row::new(&format!("r{i:02}"), &[&format!("rule {}", (n - i) % 7), &format!("{}", 1000 - i * 7), &format!("note for row {i}"), "admin"]);
            if i % 2 == 0 { r.action("edit", "Edit").danger_action("del", "Delete") } else { r.action("edit", "Edit") }
        })
        .collect()
}

fn table(mode: Select, n: usize) -> Table {
    let mut t = Table::new(BASE, mode, cols());
    t.set_rows(rows(n));
    t
}

fn draw(t: &mut Table, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| t.draw(c, th, m, r))
}

#[test]
fn at_five_sizes_and_both_text_sizes_every_control_is_named_inside_the_area_and_big_enough() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            for mode in [Select::None, Select::Single, Select::Multi] {
                let mut t = table(mode, 30);
                let d = draw(&mut t, w, h, touch, scale);
                let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "table");
                assert!(n >= 3, "a header, a row and a button at {w}x{h} text {scale}: {n}");
                check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "table");
            }
        }
    }
}

#[test]
fn a_wide_pane_shows_every_column_and_a_narrow_one_drops_them_by_priority() {
    let m = metrics(1600.0, 900.0, false, 1.0);
    let all = plan_columns(&cols(), 1200.0, &m);
    assert_eq!(all.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 2, 3]);
    assert!((all[1].1 - m.em(5.0)).abs() < 0.01, "a fixed column is exactly its width");
    assert!(all[0].1 > all[2].1 && all[2].1 > all[3].1, "the weights share what is left: {all:?}");
    let sum: f32 = all.iter().map(|c| c.1).sum::<f32>() + 3.0 * m.gap(crate::tokens::Space::Sm);
    assert!((sum - 1200.0).abs() < 0.5, "the columns fill the room: {sum}");
    // the owner (priority 3), then the port (2), then the note (1) go; the name stays
    let mid = plan_columns(&cols(), m.em(4.0) + m.em(5.0) + m.em(4.0) + m.em(4.0) + 2.0 * m.gap(crate::tokens::Space::Sm), &m);
    assert_eq!(mid.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 2]);
    let two = plan_columns(&cols(), m.em(4.0) + m.em(4.0) + m.gap(crate::tokens::Space::Sm) + 1.0, &m);
    assert_eq!(two.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 2]);
    let one = plan_columns(&cols(), 10.0, &m);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, 0);
    assert!(one[0].1 <= 10.0, "the last column is cut to the room: {one:?}");
    assert!(plan_columns(&[], 100.0, &m).is_empty());
}

#[test]
fn equal_priorities_drop_the_right_most_first() {
    let m = metrics(800.0, 600.0, false, 1.0);
    let c = vec![Column::weight("a", "A", 1.0), Column::weight("b", "B", 1.0), Column::weight("c", "C", 1.0)];
    let p = plan_columns(&c, 2.0 * m.em(4.0) + m.gap(crate::tokens::Space::Sm) + 1.0, &m);
    assert_eq!(p.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn a_narrow_pane_draws_fewer_columns_and_the_footer_says_how_many_are_hidden() {
    let mut t = table(Select::Single, 10);
    draw(&mut t, 1600.0, 900.0, false, 1.0);
    assert!(t.hidden_columns().is_empty());
    let d = draw(&mut t, 320.0, 480.0, true, 1.0);
    assert!(!t.hidden_columns().is_empty());
    assert!(t.hidden_columns().contains(&"Owner".to_string()));
    assert!(d.texts().iter().any(|s| s.contains("hidden")), "{:?}", d.texts());
    // a hidden column is still heard in the row
    let (_, row) = hit_named(&d, "rule 3");
    assert!(row.value.contains("admin"), "{}", row.value);
    // a header of a hidden column has no region
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Sort by Owner"));
}

#[test]
fn a_tap_on_a_header_sorts_ascending_then_descending_and_numbers_compare_as_numbers() {
    let mut t = Table::new(BASE, Select::None, cols());
    t.set_rows(vec![Row::new("a", &["b", "100", "", ""]), Row::new("b", &["A", "9", "", ""]), Row::new("c", &["c", "20", "", ""]), Row::new("d", &["B", "9", "", ""])]);
    assert_eq!(t.shown(), ["a", "b", "c", "d"]);
    let d = draw(&mut t, 1200.0, 600.0, false, 1.0);
    assert!(t.action(action_named(&d, "Sort by Port")));
    assert_eq!(t.shown(), ["b", "d", "c", "a"], "9, 9 (kept in the order given), 20, 100");
    assert_eq!(t.take_sorted(), Some(("port".into(), SortDir::Asc)));
    assert_eq!(t.take_sorted(), None, "told once");
    let d = draw(&mut t, 1200.0, 600.0, false, 1.0);
    let (_, h) = hit_named(&d, "Sort by Port");
    assert_eq!((h.state & Hit::SELECTED, h.value.as_str()), (Hit::SELECTED, "ascending"));
    t.action(action_named(&d, "Sort by Port"));
    assert_eq!(t.shown(), ["a", "c", "b", "d"]);
    assert_eq!(t.sort_state(), Some(("port", SortDir::Desc)));
    t.action(action_named(&d, "Sort by Name"));
    assert_eq!(t.shown(), ["b", "a", "d", "c"], "text without regard to case, equal ones in the order given");
    assert_eq!(t.take_sorted(), Some(("name".into(), SortDir::Asc)), "the last choice stays until asked");
    // the app can sort too, without a report; an unsortable or unknown column does nothing
    assert!(t.sort_by("port", SortDir::Desc));
    assert_eq!(t.take_sorted(), None);
    assert!(!t.sort_by("owner", SortDir::Asc) && !t.sort_by("nope", SortDir::Asc));
    assert!(!hits(&d).iter().any(|(_, h)| h.name == "Sort by Owner"), "an unsortable header is no button");
}

#[test]
fn the_choice_survives_a_sort_and_a_new_set_of_rows_keeps_only_ids_that_are_still_there() {
    let mut t = table(Select::Multi, 12);
    t.select("r03");
    t.select("r05");
    t.sort_by("name", SortDir::Desc);
    assert_eq!(t.selection().len(), 2);
    let mut rs = rows(12);
    rs.remove(3);
    rs.push(Row::new("r05", &["dup", "", "", ""]));
    t.set_rows(rs);
    assert_eq!(t.selection(), ["r05"], "r03 is gone; the second r05 was dropped");
    assert_eq!(t.rows().len(), 11);
}

#[test]
fn a_tap_on_a_row_chooses_it_and_a_tap_on_its_button_is_the_button_only() {
    let mut t = table(Select::Single, 10);
    let d = draw(&mut t, 1200.0, 700.0, false, 1.0);
    let row = action_named(&d, "rule 3");
    assert!(t.action(row));
    assert_eq!(t.take_activated().as_deref(), Some("r00"));
    assert_eq!(t.selection(), ["r00"]);
    assert!(t.take_changed());
    let edit = action_named(&d, "Edit rule 3");
    assert!(t.action(edit));
    assert_eq!(t.take_row_action(), Some(("r00".into(), "edit".into())));
    assert_eq!(t.take_row_action(), None);
    assert_eq!(t.take_activated(), None, "the button did not activate the row");
    t.action(action_named(&d, "Delete rule 3"));
    assert_eq!(t.take_row_action(), Some(("r00".into(), "del".into())));
    let (_, h) = hit_named(&d, "Edit rule 3");
    assert_eq!(h.role, Role::Button);
    assert!(!t.action(BASE - 1) && !t.action(BASE + ACTIONS));
}

#[test]
fn in_a_many_choice_table_a_tap_flips_the_row() {
    let mut t = table(Select::Multi, 6);
    let d = draw(&mut t, 1200.0, 700.0, false, 1.0);
    let a = action_named(&d, "rule 6");
    t.action(a);
    assert_eq!(t.selection().len(), 1);
    t.action(a);
    assert!(t.selection().is_empty());
}

#[test]
fn the_keyboard_moves_the_cursor_activates_sorts_and_presses_row_buttons() {
    let mut t = table(Select::Multi, 30);
    draw(&mut t, 1200.0, 500.0, false, 1.0);
    assert!(t.key(UiKey::Down) && t.key(UiKey::Down));
    assert_eq!(t.cursor_id(), Some("r02"));
    assert!(t.key(UiKey::Up));
    assert!(t.key(UiKey::End));
    assert_eq!(t.cursor_id(), Some("r29"));
    assert!(t.key(UiKey::Home));
    assert_eq!(t.cursor_id(), Some("r00"));
    assert!(t.key(UiKey::PageDown));
    assert!(t.pick.cursor > 1);
    t.key(UiKey::Home);
    assert!(t.key(UiKey::Char(' ')));
    assert_eq!(t.selection(), ["r00"]);
    assert!(t.key(UiKey::Enter));
    assert_eq!(t.take_activated().as_deref(), Some("r00"));
    assert!(t.key(UiKey::Char('1')));
    assert_eq!(t.take_row_action(), Some(("r00".into(), "edit".into())));
    assert!(t.key(UiKey::Char('2')));
    assert_eq!(t.take_row_action(), Some(("r00".into(), "del".into())));
    assert!(!t.key(UiKey::Char('3')), "no third button");
    t.key(UiKey::Down);
    assert!(!t.key(UiKey::Char('2')), "row r01 has one button");
    // Left and Right pick a header, S sorts by it
    assert!(t.key(UiKey::Right));
    assert!(t.key(UiKey::Char('s')));
    assert_eq!(t.take_sorted(), Some(("port".into(), SortDir::Asc)));
    assert!(t.key(UiKey::Char('S')));
    assert_eq!(t.take_sorted(), Some(("port".into(), SortDir::Desc)));
    assert!(t.key(UiKey::Left) && t.key(UiKey::Left));
    assert!(!t.key(UiKey::Esc) && !t.key(UiKey::Tab) && !t.key(UiKey::Char('x')));
    let d = draw(&mut t, 1200.0, 500.0, false, 1.0);
    check_hits(&d, Rect::new(0.0, 0.0, 1200.0, 500.0), &metrics(1200.0, 500.0, false, 1.0), "table");
}

#[test]
fn the_wheel_and_a_drag_scroll_the_rows_and_choose_nothing() {
    let mut t = table(Select::Single, 60);
    let d = draw(&mut t, 800.0, 480.0, true, 1.0);
    let first = hits(&d).iter().find(|(_, h)| h.role == Role::ListItem).map(|(r, _)| *r).unwrap();
    t.wheel(-5);
    assert_eq!(t.pick.scroll, 5);
    t.wheel(100);
    assert_eq!(t.pick.scroll, 0);
    assert!(!t.gesture(&Gesture::DragStart { x: 1.0, y: 1.0 }), "a drag outside the rows is not the table's");
    assert!(t.gesture(&Gesture::DragStart { x: first.x + 5.0, y: first.y + 5.0 }));
    assert!(t.gesture(&Gesture::DragEnd { dx: 0.0, dy: -3.0 * t.pick.pitch }));
    assert_eq!(t.pick.scroll, 3);
    assert!(t.selection().is_empty() && t.take_activated().is_none());
}

#[test]
fn where_the_buttons_do_not_fit_beside_the_cells_they_stack_and_still_fit_the_pane() {
    let mut t = Table::new(BASE, Select::None, vec![Column::weight("n", "Name", 1.0)]);
    t.set_rows(vec![Row::new("a", &["alpha"]).action("one", "Rename it").action("two", "Duplicate it").danger_action("three", "Delete it")]);
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = draw(&mut t, w, h, touch, scale);
            let m = metrics(w, h, touch, scale);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "stacked");
            let bs: Vec<Rect> = hits(&d).into_iter().filter(|(_, x)| x.name.ends_with(" alpha")).map(|(r, _)| r).collect();
            if !bs.is_empty() {
                assert_eq!(bs.len(), 3, "all three buttons at {w}x{h} text {scale}");
            }
        }
    }
    let d = draw(&mut t, 320.0, 480.0, true, 1.0);
    let mut ys: Vec<f32> = hits(&d).into_iter().filter(|(_, x)| x.name.ends_with(" alpha")).map(|(r, _)| r.y).collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(ys.len(), 3);
    assert!(ys[0] < ys[1] && ys[1] < ys[2], "one under the other: {ys:?}");
}

#[test]
fn an_empty_table_a_long_cell_and_odd_input_are_harmless() {
    let mut t = Table::new(BASE, Select::Multi, cols());
    let d = draw(&mut t, 320.0, 480.0, true, 3.0);
    assert!(d.texts().iter().any(|s| s.contains("Nothing here")), "{:?}", d.texts());
    assert!(!t.key(UiKey::Enter) && !t.key(UiKey::Char(' ')) && !t.key(UiKey::Char('1')));
    t.key(UiKey::Down);
    t.key(UiKey::PageUp);
    let mut t = Table::new(BASE, Select::Single, cols());
    t.set_rows(vec![Row::new("x\n", &["very long ".repeat(500).as_str(), "\u{0}\u{202e}1", "", "ünïcödé 日本語 🙂"]).action("a\n", "Do it").action("b", &"label ".repeat(200)), Row::new("only", &[]), Row::new("many", &["1", "2", "3", "4", "5", "6", "7"])]);
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = draw(&mut t, w, h, touch, scale);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "odd table");
        }
    }
    let none = Table::new(BASE, Select::None, vec![]);
    let mut none = none;
    draw(&mut none, 100.0, 100.0, true, 3.0);
    for (w, h) in [(0.0, 0.0), (5.0, 5.0)] {
        draw(&mut t, w, h, true, 3.0);
    }
    assert_eq!(MAX_COLUMNS, 16);
    let many: Vec<Column> = (0..40).map(|i| Column::weight(&format!("c{i}"), "C", 1.0)).collect();
    assert_eq!(Table::new(BASE, Select::None, many).columns().len(), MAX_COLUMNS);
}

#[test]
fn compare_cells_orders_numbers_then_text_without_regard_to_case() {
    use std::cmp::Ordering::*;
    assert_eq!(compare_cells("9", "10"), Less);
    assert_eq!(compare_cells("-1.5", "2"), Less);
    assert_eq!(compare_cells("apple", "Banana"), Less);
    assert_eq!(compare_cells("B", "b"), Equal);
    assert_eq!(compare_cells("10", "9a"), Less, "mixed compares as text");
    assert_eq!(compare_cells("NaN", "1"), Greater, "not a number for sorting: text");
}

#[test]
fn the_source_has_no_styling_numbers_of_its_own() {
    assert!(crate::lint::style_literals(include_str!("table.rs")).is_empty());
}
