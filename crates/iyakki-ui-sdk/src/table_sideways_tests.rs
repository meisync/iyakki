//! F-SDK-7803 (lane J, 2026-12-02): a `Table` that scrolls sideways instead of dropping columns, and column widths the person sets (keys + and -, or a drag on
//! the right edge of a header). Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in table.rs drop `sideways`,
//! `first_col`, `widths`, `resizing` and the `set_sideways`, `scroll_columns`, `visible_columns`, `set_column_width` and `column_width` methods.

use crate::canvas::Hit;
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::listview::Select;
use crate::table::*;
use crate::widgetcheck_tests::*;

fn cols() -> Vec<Column> {
    vec![
        Column::weight("name", "Name", 3.0).priority(0),
        Column::fixed("port", "Port", 5.0).right().priority(2),
        Column::weight("note", "Note", 2.0).priority(1),
        Column::weight("owner", "Owner", 1.0).priority(3),
        Column::weight("zone", "Zone", 1.0).priority(4),
    ]
}

fn sample() -> Table {
    let mut t = Table::new(700, Select::Single, cols());
    t.set_rows(vec![Row::new("a", &["web", "443", "main", "ann", "eu"]), Row::new("b", &["db", "5432", "data", "bob", "us"])]);
    t
}

fn draw(t: &mut Table, w: f32, h: f32) -> DisplayList {
    record(w, h, false, 1.0, &mut |c, th, m, r| t.draw(c, th, m, r))
}

fn head(d: &DisplayList, title: &str) -> Option<(Rect, Hit)> {
    d.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == format!("Sort by {title}")).then(|| (*r, h.clone())) } else { None })
}

#[test]
fn a_narrow_table_that_scrolls_sideways_keeps_every_column_and_shows_a_run_of_them() {
    let mut t = sample();
    t.set_sideways(true);
    draw(&mut t, 280.0, 400.0);
    assert!(t.hidden_columns().is_empty(), "nothing is dropped: {:?}", t.hidden_columns());
    let seen = t.visible_columns();
    assert!(!seen.is_empty() && seen.len() < 5, "a run of the columns, not all: {seen:?}");
    assert_eq!(seen[0], "Name");
    assert_eq!(t.first_column(), 0);
}

#[test]
fn scrolling_by_columns_moves_the_run_and_stops_at_the_ends() {
    let mut t = sample();
    t.set_sideways(true);
    draw(&mut t, 280.0, 400.0);
    t.scroll_columns(2);
    let d = draw(&mut t, 280.0, 400.0);
    assert_eq!(t.first_column(), 2);
    assert!(head(&d, "Note").is_some() && head(&d, "Name").is_none(), "the run starts at Note now");
    t.scroll_columns(99);
    draw(&mut t, 280.0, 400.0);
    let last = t.first_column();
    assert!(last <= 4, "never past the last column: {last}");
    assert!(t.visible_columns().contains(&"Zone".to_string()), "the last column can be reached");
    t.scroll_columns(-99);
    assert_eq!(t.first_column(), 0);
}

#[test]
fn the_arrow_keys_follow_the_picked_header_into_view() {
    let mut t = sample();
    t.set_sideways(true);
    draw(&mut t, 280.0, 400.0);
    for _ in 0..4 {
        assert!(t.key(UiKey::Right));
    }
    draw(&mut t, 280.0, 400.0);
    assert!(t.visible_columns().contains(&"Zone".to_string()), "the picked header (Zone) is on the screen: {:?}", t.visible_columns());
    assert!(t.first_column() > 0);
}

#[test]
fn a_finger_dragging_sideways_over_the_rows_scrolls_the_columns() {
    let mut t = sample();
    t.set_sideways(true);
    let d = draw(&mut t, 280.0, 400.0);
    let (r, _) = head(&d, "Name").expect("a header");
    let (x, y) = (r.x + 20.0, r.bottom() + 30.0);
    assert!(t.gesture(&Gesture::DragStart { x, y }));
    t.gesture(&Gesture::DragEnd { dx: -400.0, dy: 0.0 });
    draw(&mut t, 280.0, 400.0);
    assert!(t.first_column() > 0, "dragging left shows later columns");
}

#[test]
fn a_table_that_does_not_scroll_sideways_still_drops_columns_as_before() {
    let mut t = sample();
    draw(&mut t, 280.0, 400.0);
    assert!(!t.hidden_columns().is_empty());
    assert_eq!(t.first_column(), 0);
    t.scroll_columns(2);
    assert_eq!(t.first_column(), 0, "no sideways scroll when it is off");
}

#[test]
fn a_width_the_person_sets_is_kept_never_below_two_text_sizes_and_drawn() {
    let mut t = sample();
    let m = metrics(1600.0, 900.0, false, 1.0);
    assert!(t.set_column_width("name", 20.0));
    assert!(!t.set_column_width("nope", 20.0));
    assert_eq!(t.column_width("name"), Some(20.0));
    let d = draw(&mut t, 1600.0, 900.0);
    let (r, _) = head(&d, "Name").unwrap();
    assert!((r.w - m.em(20.0)).abs() < 1.5, "Name is 20 text sizes wide: {} vs {}", r.w, m.em(20.0));
    t.set_column_width("name", 0.5);
    assert_eq!(t.column_width("name"), Some(2.0), "never narrower than two text sizes");
    assert_eq!(t.column_width("port"), None, "a column nobody resized has no set width");
}

#[test]
fn plus_and_minus_resize_the_picked_header_and_a_drag_on_its_edge_does_too() {
    let mut t = sample();
    draw(&mut t, 1600.0, 900.0);
    t.key(UiKey::Right); // picks Port (column 1 after the first Right: the cursor starts at 0)
    let before = t.column_width("port").unwrap_or(5.0);
    assert!(t.key(UiKey::Char('+')));
    assert_eq!(t.column_width("port"), Some(before + 1.0));
    assert!(t.key(UiKey::Char('-')));
    assert_eq!(t.column_width("port"), Some(before));
    // a drag that starts on the right edge of the Name header
    let d = draw(&mut t, 1600.0, 900.0);
    let (r, _) = head(&d, "Name").unwrap();
    assert!(t.gesture(&Gesture::DragStart { x: r.right() - 2.0, y: r.y + r.h / 2.0 }));
    t.gesture(&Gesture::DragEnd { dx: 60.0, dy: 0.0 });
    let d = draw(&mut t, 1600.0, 900.0);
    let (r2, _) = head(&d, "Name").unwrap();
    assert!((r2.w - (r.w + 60.0)).abs() < 2.0, "the header grew by the drag: {} -> {}", r.w, r2.w);
}

#[test]
fn the_sideways_wheel_moves_the_first_column_and_a_table_that_does_not_scroll_sideways_ignores_it() {
    let mut t = sample();
    assert!(!t.wheel_x(-1), "a table that drops columns has nothing to scroll sideways");
    t.set_sideways(true);
    draw(&mut t, 300.0, 200.0);
    assert!(!t.wheel_x(1), "positive is towards the start: already there");
    assert!(!t.wheel_x(0));
    assert!(t.wheel_x(-1), "negative is towards the end: one column");
    assert_eq!(t.first_column(), 1);
    assert!(t.wheel_x(-2));
    assert_eq!(t.first_column(), 3);
    assert!(t.wheel_x(1) && t.first_column() == 2, "and back");
    assert!(t.wheel_x(-1000) && t.first_column() == 4, "stops at the last column");
    assert!(!t.wheel_x(-1));
}

// Test-phase 2026-12-04 (lane test-sdk3): the sideways table and the widths at five sizes and both text sizes, the upper bound of a width, and a header
// that still sorts while the table scrolls sideways.

#[test]
fn a_sideways_table_keeps_every_control_named_inside_and_pressable_at_five_sizes_and_both_text_sizes() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut t = sample();
            t.set_sideways(true);
            let d = record(w, h, touch, scale, &mut |c, th, m, r| t.draw(c, th, m, r));
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "sideways table");
            assert!(n >= 1, "{w}x{h} text {scale}: at least a header to press");
            assert!(t.hidden_columns().is_empty(), "{w}x{h} text {scale}: sideways drops nothing");
            assert!(!t.visible_columns().is_empty(), "{w}x{h} text {scale}: a run of columns is shown");
        }
    }
}

#[test]
fn a_width_is_never_over_eighty_text_sizes() {
    let mut t = sample();
    t.set_column_width("name", 500.0);
    assert_eq!(t.column_width("name"), Some(80.0), "never wider than eighty text sizes");
}

#[test]
fn a_header_still_sorts_when_the_table_scrolls_sideways_and_the_sort_survives_a_scroll() {
    let mut t = sample();
    t.set_sideways(true);
    let d = draw(&mut t, 280.0, 400.0);
    let (_, name) = head(&d, "Name").expect("the Name header is in the first run");
    assert!(t.action(name.action));
    assert_eq!(t.sort_state().map(|(c, _)| c.to_string()), Some("name".to_string()), "the header sorts");
    t.scroll_columns(2);
    draw(&mut t, 280.0, 400.0);
    assert_eq!(t.sort_state().map(|(c, _)| c.to_string()), Some("name".to_string()), "scrolling sideways keeps the sort");
    assert_eq!(t.shown().len(), 2, "both rows are still there after the scroll");
}
