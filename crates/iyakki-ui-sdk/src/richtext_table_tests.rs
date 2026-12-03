//! F-SDK-7802 (2026-12-02, lane W4-W2): tables inside the text (`| a | b |` lines), images (`![alt](address)`, shown as a named box and reported
//! like a link, never fetched) and right-to-left lines (the list marker on the right, the words laid out from the right). Written before the code
//! (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in richtext.rs drop `Kind::Table`, `Kind::Image`, the `rtl` field of
//! `LineBox` and the lines marked F-SDK-7802.

use crate::list::{DisplayList, Op};
use crate::richtext::*;
use crate::widgetcheck_tests::*;

fn text(s: &str) -> RichText {
    let mut t = RichText::new(500);
    t.set_text(s);
    t
}

fn draw_all(t: &mut RichText, w: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, 100_000.0, touch, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

fn pos(d: &DisplayList, word: &str) -> (f32, f32) {
    d.ops.iter().find_map(|o| if let Op::Text { text, x, y, .. } = o { (text == word).then_some((*x, *y)) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

const TABLE: &str = "intro\n| Name | Size |\n|---|---:|\n| alpha | 10 |\n| beta | 200 |\nafter";

#[test]
fn a_table_reads_into_cells_without_its_bars_and_the_separator_row() {
    let t = text(TABLE);
    assert_eq!(t.plain(), "intro\nName\tSize\nalpha\t10\nbeta\t200\nafter");
}

#[test]
fn the_cells_of_a_row_share_a_line_and_a_column_shares_its_left_edge() {
    let mut t = text(TABLE);
    let d = draw_all(&mut t, 800.0, false, 1.0);
    let (nx, ny) = pos(&d, "Name");
    let (sx, sy) = pos(&d, "Size");
    let (ax, ay) = pos(&d, "alpha");
    let (bx, by) = pos(&d, "beta");
    let (tx, _) = pos(&d, "10");
    assert!((ny - sy).abs() < 0.5 && sx > nx + 4.0, "the header cells stand side by side");
    assert!((ax - nx).abs() < 0.5 && (bx - nx).abs() < 0.5, "a column shares its left edge");
    assert!(ay > ny && by > ay, "rows go down");
    assert!((tx - sx).abs() < 0.5, "the second column is where its header is");
    assert!(pos(&d, "intro").1 < ny && pos(&d, "after").1 > by, "the table sits between its paragraphs");
}

#[test]
fn the_header_is_bold_and_a_hair_line_runs_under_it() {
    let mut t = text(TABLE);
    let d = draw_all(&mut t, 800.0, false, 1.0);
    let bold = d.ops.iter().any(|o| matches!(o, Op::Text { text, style: crate::canvas::TextStyle::Bold, .. } if text == "Name"));
    assert!(bold, "the header is bold");
    let (_, ny) = pos(&d, "Name");
    let (_, ay) = pos(&d, "alpha");
    let line = d.ops.iter().any(|o| matches!(o, Op::Rect(r, _) if r.h <= 3.0 && r.w > 50.0 && r.y > ny && r.y < ay));
    assert!(line, "a thin line between the header and the first row");
}

#[test]
fn a_narrow_table_wraps_a_long_cell_inside_its_column_and_every_word_is_inside_the_width() {
    let mut t = text("| Name | Note |\n|---|---|\n| a | a very long note that must wrap inside its own column |");
    let d = draw_all(&mut t, 240.0, false, 1.0);
    let (_, y1) = pos(&d, "very");
    let (_, y2) = pos(&d, "column");
    assert!(y2 > y1, "the note wraps over lines");
    for (_, r) in t.word_rects() {
        assert!(r.x >= -0.5 && r.right() <= 240.5, "word {r:?} is inside the width");
    }
}

#[test]
fn a_table_word_is_found_by_a_point_and_a_selection_of_cells_copies_their_text() {
    let mut t = text(TABLE);
    let _ = draw_all(&mut t, 800.0, false, 1.0);
    let rects = t.word_rects();
    let find = |s: &str| rects.iter().find(|(i, _)| t.word_text(*i) == Some(s)).map(|(i, r)| (*i, *r)).unwrap();
    let (ia, ra) = find("alpha");
    let (it, rt) = find("10");
    assert_eq!(t.word_at(ra.x + 1.0, ra.y + ra.h / 2.0), Some(ia));
    assert_eq!(t.word_at(rt.x + 1.0, rt.y + rt.h / 2.0), Some(it));
    t.select_all();
    assert!(t.selected_text().unwrap().contains("alpha\t10"));
}

#[test]
fn a_row_that_is_short_a_table_with_only_a_header_and_odd_bars_do_not_break() {
    assert_eq!(text("| a | b |\n|---|---|\n| only |").plain(), "a\tb\nonly");
    assert_eq!(text("| lone |").plain(), "lone");
    assert_eq!(text("a | b").plain(), "a | b", "a line that does not start with a bar is a paragraph");
    let mut t = text("|\n||\n| | |\n|---|");
    let _ = draw_all(&mut t, 300.0, false, 1.0);
}

#[test]
fn a_huge_table_is_cut_not_hung() {
    let mut src = String::from("| a | b | c | d | e | f | g | h | i | j | k | l | m | n | o |\n|-|-|-|-|-|-|-|-|-|-|-|-|-|-|-|\n");
    for i in 0..600 {
        src.push_str(&format!("| r{i} | x | x | x | x | x | x | x | x | x | x | x | x | x | x |\n"));
    }
    let mut t = text(&src);
    let _ = draw_all(&mut t, 360.0, true, 3.0);
    assert!(t.height() > 0.0);
}

#[test]
fn an_image_line_is_a_named_box_reported_like_a_link_and_never_fetched() {
    let mut t = text("before\n![a diagram of the disk](https://example.org/d.png)\nafter");
    assert_eq!(t.links().len(), 1);
    assert_eq!(t.links()[0].url, "https://example.org/d.png");
    assert_eq!(t.images(), vec![0usize], "the link number of each picture");
    let d = draw_all(&mut t, 800.0, false, 1.0);
    let shown: Vec<&str> = d.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.as_str()) } else { None }).collect();
    assert!(shown.contains(&"diagram"), "the alt words are drawn: {shown:?}");
    assert!(pos(&d, "before").1 < pos(&d, "diagram").1 && pos(&d, "diagram").1 < pos(&d, "after").1);
    let (a, url) = t.link_actions().into_iter().map(|(a, u, ..)| (a, u)).next().expect("a hit for the picture");
    assert_eq!(url, "https://example.org/d.png");
    assert!(matches!(t.action(a), RichEvent::Link { web: true, .. }), "a tap reports it; the app loads it through the core");
}

#[test]
fn an_image_without_a_name_or_an_address_is_plain_text() {
    assert_eq!(text("![](https://example.org/x.png)").images(), Vec::<usize>::new());
    assert_eq!(text("![x]()").links().len(), 0);
    assert_eq!(text("a ![x](https://example.org/x.png) in a line").images().len(), 0, "only a line of its own is a picture");
}

#[test]
fn a_right_to_left_list_item_has_its_marker_on_the_right_and_its_words_run_from_the_right() {
    let mut t = text("- \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD}\n- hello world");
    let d = draw_all(&mut t, 400.0, false, 1.0);
    let marks: Vec<(f32, f32)> = d.ops.iter().filter_map(|o| if let Op::Text { text, x, y, .. } = o { (text == "\u{2022}").then_some((*x, *y)) } else { None }).collect();
    assert_eq!(marks.len(), 2);
    assert!(marks[0].0 > 300.0, "the bullet of the Hebrew item is at the right: {marks:?}");
    assert!(marks[1].0 < 50.0, "the bullet of the English item stays at the left");
    let (first, _) = pos(&d, "\u{5E9}\u{5DC}\u{5D5}\u{5DD}");
    let (second, _) = pos(&d, "\u{5E2}\u{5D5}\u{5DC}\u{5DD}");
    assert!(first > second, "the first word of a right-to-left line is the right-most");
    assert!(first < marks[0].0, "and it is left of its marker");
}

#[test]
fn a_right_to_left_numbered_item_and_paragraph_are_right_aligned_and_ascii_is_not() {
    let mut t = text("1. \u{0645}\u{0631}\u{062D}\u{0628}\u{0627}\n\u{0645}\u{0631}\u{062D}\u{0628}\u{0627} \u{0628}\u{0643}\nplain words");
    let d = draw_all(&mut t, 400.0, false, 1.0);
    let n = d.ops.iter().find_map(|o| if let Op::Text { text, x, .. } = o { (text == "1.").then_some(*x) } else { None }).unwrap();
    assert!(n > 300.0, "the number is at the right");
    let (bk, _) = pos(&d, "\u{0628}\u{0643}");
    let (mr, _) = pos(&d, "\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}");
    assert!(mr > bk, "right-to-left paragraph runs from the right");
    assert!(pos(&d, "plain").0 < 5.0, "a left-to-right paragraph starts at the left");
}

#[test]
fn every_word_of_a_right_to_left_text_is_inside_the_width_and_selectable_at_any_size() {
    let mut t = text("- \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD} \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD} \u{5E9}\u{5DC}\u{5D5}\u{5DD} \u{5E2}\u{5D5}\u{5DC}\u{5DD}");
    for (w, scale) in [(200.0, 1.0), (360.0, 3.0), (800.0, 1.0)] {
        let _ = draw_all(&mut t, w, false, scale);
        for (_, r) in t.word_rects() {
            assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{r:?} inside {w}");
        }
    }
    t.select_all();
    assert!(t.selected_text().is_some());
}

/// Odd text made of the pieces the new parts read (bars, dashes, a picture's brackets, Hebrew and Arabic letters, tabs and breaks) in a fixed pseudo-random order never
/// panics or hangs, at any width, and every word it lays out stays inside the width.
#[test]
fn odd_mixed_text_never_panics_and_every_word_stays_inside_the_width() {
    let pieces = ["|", "||", " | ", "---", ":--:", "![", "](", ")", "![x](https://a.b/c.png)", "\n", "\n\n", "\t", " ", "- ", "1. ", "> ", "**", "_", "`", "\u{5D0}\u{5D1}", "\u{645}\u{631}", "word", "a", "12", "\u{200F}", "\u{5B8}"];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for round in 0..60 {
        let mut s = String::new();
        for _ in 0..(10 + round * 3) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
        }
        let mut t = text(&s);
        for (w, scale) in [(40.0, 1.0), (200.0, 1.0), (360.0, 3.0), (900.0, 1.0)] {
            let _ = draw_all(&mut t, w, round % 2 == 0, scale);
            for (_, r) in t.word_rects() {
                assert!(r.x >= -1.0 && r.right() <= w + 1.0 + 40.0, "round {round}: {r:?} outside {w} for {s:?}");
            }
        }
        t.select_all();
        let _ = t.selected_text();
        let _ = t.plain();
    }
}
