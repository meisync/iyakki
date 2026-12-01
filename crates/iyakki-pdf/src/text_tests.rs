use super::*;
use crate::file::File;
use crate::geom::Matrix;
use crate::interp::{GState, Interp};
use crate::tests_support::*;

const F1: &str = "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >>";

fn line(y: f64, size: f64, cells: &[(&str, f64, f64)]) -> TextLine {
    TextLine { cells: cells.iter().map(|(t, x, w)| Cell { text: t.to_string(), x: *x, w: *w }).collect(), y, size }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Run a content stream over a one-page file with Helvetica as /F1 and return the text sink.
fn sink_for(content: &str) -> TextSink {
    let f = File::open(simple(&[content])).unwrap();
    let res = crate::obj::parse_value(F1.as_bytes(), 0).and_then(|o| o.dict().map(|d| (**d).clone())).unwrap();
    let mut sink = TextSink::default();
    let mut it = Interp::new(&f);
    it.run(content.as_bytes(), &res, GState::new(Matrix::ID), &mut sink, 0);
    sink
}

#[test]
fn a_line_text_is_its_cells_in_order() {
    let l = line(100.0, 10.0, &[("Hello", 10.0, 25.0), (" ", 35.0, 3.0), ("World", 38.0, 25.0)]);
    assert_eq!(l.text(), "Hello World");
}

#[test]
fn find_gives_the_box_of_the_match_and_its_context() {
    let lines = [line(100.0, 10.0, &[("Hello", 10.0, 25.0), (" ", 35.0, 3.0), ("World", 38.0, 25.0)])];
    let hits = find(&lines, "world", false);
    assert_eq!(hits.len(), 1);
    let r = hits[0].rects[0];
    // x from the first cell to the end of the last; y from 0.22 em below the baseline to 0.82 em above
    assert!(close(r[0], 38.0) && close(r[1], 97.8) && close(r[2], 63.0) && close(r[3], 108.2), "{r:?}");
    assert_eq!(hits[0].context, "Hello World");
}

#[test]
fn case_sensitive_search_only_matches_the_same_case() {
    let lines = [line(100.0, 10.0, &[("Hello World", 0.0, 60.0)])];
    assert!(find(&lines, "world", true).is_empty());
    assert_eq!(find(&lines, "World", true).len(), 1);
    assert_eq!(find(&lines, "WORLD", false).len(), 1);
}

#[test]
fn an_empty_or_over_long_query_finds_nothing() {
    let lines = [line(100.0, 10.0, &[("aaaa", 0.0, 40.0)])];
    assert!(find(&lines, "", false).is_empty());
    assert!(find(&lines, &"a".repeat(201), false).is_empty());
}

#[test]
fn matches_do_not_overlap() {
    // "aa" in "aaaa" matches at 0 and 2 but not at 1
    let lines = [line(100.0, 10.0, &[("aa", 0.0, 20.0), ("aa", 20.0, 20.0)])];
    let hits = find(&lines, "aa", false);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].rects[0][0], 20.0);
}

#[test]
fn a_match_across_cells_spans_from_its_first_cell_to_its_last() {
    let lines = [line(100.0, 10.0, &[("He", 0.0, 10.0), ("llo", 10.0, 15.0), (" World", 25.0, 30.0)])];
    let hits = find(&lines, "llo W", false);
    assert_eq!(hits.len(), 1);
    assert!(close(hits[0].rects[0][0], 10.0) && close(hits[0].rects[0][2], 55.0), "{:?}", hits[0].rects[0]);
}

#[test]
fn page_text_puts_a_blank_line_where_the_gap_is_large() {
    // a 10 point gap is a line break; a 30 point gap is a paragraph
    let lines = [line(100.0, 10.0, &[("A", 0.0, 5.0)]), line(90.0, 10.0, &[("B", 0.0, 5.0)]), line(60.0, 10.0, &[("C", 0.0, 5.0)])];
    assert_eq!(page_text(&lines), "A\nB\n\nC");
}

#[test]
fn page_text_skips_lines_that_are_only_spaces() {
    let lines = [line(100.0, 10.0, &[("A", 0.0, 5.0)]), line(95.0, 10.0, &[("   ", 0.0, 5.0)]), line(90.0, 10.0, &[("B", 0.0, 5.0)])];
    assert_eq!(page_text(&lines), "A\nB");
}

#[test]
fn text_on_a_new_baseline_starts_a_new_line_in_the_sink() {
    let sink = sink_for("BT /F1 10 Tf 10 50 Td (Hi) Tj 0 -12 Td (Yo) Tj ET");
    assert_eq!(sink.lines.len(), 2);
    assert_eq!(sink.lines[0].text(), "Hi");
    assert_eq!(sink.lines[1].text(), "Yo");
    assert!(close(sink.lines[0].y, 50.0));
    assert_eq!(sink.glyph_count, 4);
    assert_eq!(page_text(&sink.lines), "Hi\nYo");
}

#[test]
fn a_wide_gap_on_the_same_line_becomes_a_space() {
    // "A" is 6.67 wide at 10 pt, so starting "B" at x = 20 leaves a gap well over 0.2 em
    let sink = sink_for("BT /F1 10 Tf 0 0 Td (A) Tj 20 0 Td (B) Tj ET");
    assert_eq!(sink.lines.len(), 1);
    assert_eq!(sink.lines[0].text(), "A B");
}
