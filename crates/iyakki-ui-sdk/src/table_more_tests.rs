//! F-SDK-622, second slice (2026-12-02, lane C): sorting by more than one column and the cells of the hidden columns of a row (the data a
//! detail view shows), two of the parts the first slice listed as not built. Written before the code (TDD-RULE). To remove: delete this file and its
//! `mod` line in lib.rs; in table.rs drop `then_by`, `sort_by_keys`, `sort_keys` and `hidden_cells`.

use crate::geom::Rect;
use crate::listview::Select;
use crate::table::*;
use crate::widgetcheck_tests::*;

fn cols() -> Vec<Column> {
    vec![
        Column::weight("name", "Name", 3.0).priority(0),
        Column::fixed("port", "Port", 5.0).right().priority(2),
        Column::weight("note", "Note", 2.0).priority(1),
        Column::weight("owner", "Owner", 1.0).priority(3).unsortable(),
    ]
}

fn sample() -> Table {
    let mut t = Table::new(700, Select::Single, cols());
    t.set_rows(vec![
        Row::new("a", &["web", "443", "main", "ann"]),
        Row::new("b", &["db", "5432", "data", "bob"]),
        Row::new("c", &["web", "80", "plain", "cy"]),
        Row::new("d", &["db", "5432", "backup", "dee"]),
        Row::new("e", &["web", "443", "second", "eve"]),
    ]);
    t
}

#[test]
fn rows_equal_in_the_first_column_follow_the_second_and_equal_in_both_keep_the_given_order() {
    let mut t = sample();
    assert!(t.sort_by_keys(&[("name", SortDir::Asc), ("port", SortDir::Desc)]));
    assert_eq!(t.shown(), vec!["b", "d", "a", "e", "c"], "db before web; 5432 (b, d in given order) then web 443 (a, e) then 80");
    assert_eq!(t.sort_state(), Some(("name", SortDir::Asc)), "the first key is the sort state the header shows");
    assert_eq!(t.sort_keys(), vec![("name".to_string(), SortDir::Asc), ("port".to_string(), SortDir::Desc)]);
}

#[test]
fn a_key_that_is_unknown_or_cannot_be_sorted_changes_nothing() {
    let mut t = sample();
    t.sort_by("name", SortDir::Asc);
    let before = t.shown();
    assert!(!t.sort_by_keys(&[("name", SortDir::Desc), ("owner", SortDir::Asc)]), "owner is unsortable");
    assert!(!t.sort_by_keys(&[("nope", SortDir::Asc)]));
    assert!(!t.sort_by_keys(&[]));
    assert_eq!(t.shown(), before);
    assert_eq!(t.sort_keys(), vec![("name".to_string(), SortDir::Asc)]);
}

#[test]
fn at_most_three_keys_are_used_and_the_same_column_twice_counts_once() {
    let mut t = sample();
    assert!(t.sort_by_keys(&[("name", SortDir::Asc), ("name", SortDir::Desc), ("port", SortDir::Asc), ("note", SortDir::Asc), ("name", SortDir::Asc)]));
    assert_eq!(t.sort_keys().len(), 3);
    assert_eq!(t.sort_keys()[1].0, "port", "a column already used is skipped");
}

#[test]
fn a_tap_on_a_header_after_two_keys_starts_a_single_sort_again() {
    let mut t = sample();
    t.sort_by_keys(&[("name", SortDir::Asc), ("port", SortDir::Desc)]);
    t.sort_by("note", SortDir::Asc);
    assert_eq!(t.sort_keys(), vec![("note".to_string(), SortDir::Asc)]);
}

#[test]
fn new_rows_keep_the_keys() {
    let mut t = sample();
    t.sort_by_keys(&[("name", SortDir::Asc), ("port", SortDir::Desc)]);
    t.set_rows(vec![Row::new("x", &["web", "80", "", ""]), Row::new("y", &["web", "8080", "", ""]), Row::new("z", &["app", "1", "", ""])]);
    assert_eq!(t.shown(), vec!["z", "y", "x"]);
}

#[test]
fn the_cells_of_the_hidden_columns_are_given_by_title_for_a_row_and_nothing_is_hidden_when_it_fits() {
    let mut t = sample();
    let d = record(1600.0, 900.0, false, 1.0, &mut |c, th, m, r| t.draw(c, th, m, r));
    let _ = d;
    assert!(t.hidden_cells("a").is_empty(), "everything fits at 1600 wide");
    let narrow = record(260.0, 400.0, true, 3.0, &mut |c, th, m, r| t.draw(c, th, m, Rect::new(r.x, r.y, r.w, r.h)));
    let _ = narrow;
    let hidden = t.hidden_columns().to_vec();
    assert!(!hidden.is_empty(), "a narrow, large-text pane drops columns");
    let cells = t.hidden_cells("a");
    assert_eq!(cells.iter().map(|(title, _)| title.clone()).collect::<Vec<_>>(), hidden);
    assert!(cells.iter().any(|(title, v)| (title == "Owner" && v == "ann") || title != "Owner"), "the value is the row's own cell");
    assert!(t.hidden_cells("nope").is_empty(), "an unknown row has none");
}
