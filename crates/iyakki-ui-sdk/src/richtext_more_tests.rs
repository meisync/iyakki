//! F-SDK-620, second slice (2026-12-02, lane C): quote lines (`> words`) and rule lines (`---`, `***`, `___`), two of the parts the first slice listed
//! as not built. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in richtext.rs drop `Kind::Quote`,
//! `Kind::Rule`, their lines in `parse`, `build` and `paint`.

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

fn word_x(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, x, .. } = o { (text == word).then_some(*x) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

fn word_y(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, y, .. } = o { (text == word).then_some(*y) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

#[test]
fn a_quote_line_reads_without_its_marker_is_set_in_from_the_edge_and_has_a_bar() {
    let mut t = text("> quoted words\nafter");
    assert_eq!(t.plain(), "quoted words\nafter");
    let d = draw_all(&mut t, 800.0, false, 1.0);
    assert!(word_x(&d, "quoted") > word_x(&d, "after") + 4.0, "the quote is set in");
    let qy = word_y(&d, "quoted");
    let bar = d.ops.iter().find_map(|o| if let Op::Rect(r, _) = o { (r.w < 8.0 && r.w > 0.5 && r.h > 8.0 && r.y <= qy + 1.0 && r.bottom() >= qy + 4.0 && r.x < word_x(&d, "quoted")).then_some(*r) } else { None });
    assert!(bar.is_some(), "a bar stands at the left of the quote");
}

#[test]
fn a_greater_than_sign_without_a_space_or_in_the_middle_is_plain_text() {
    assert_eq!(text(">no space").plain(), ">no space");
    assert_eq!(text("a > b").plain(), "a > b");
}

#[test]
fn a_quote_may_hold_bold_words_and_a_link() {
    let t = text("> see **this** and [the guide](https://example.org/g)");
    assert_eq!(t.plain(), "see this and the guide");
    assert_eq!(t.links().len(), 1);
}

#[test]
fn three_or_more_dashes_stars_or_underscores_alone_on_a_line_are_a_rule() {
    for rule in ["---", "***", "___", "------"] {
        let mut t = text(&format!("above\n{rule}\nbelow"));
        assert_eq!(t.plain(), "above\n\nbelow", "{rule}");
        let d = draw_all(&mut t, 800.0, false, 1.0);
        let (ya, yb) = (word_y(&d, "above"), word_y(&d, "below"));
        let line = d.ops.iter().find_map(|o| if let Op::Rect(r, _) = o { (r.w >= 799.0 && r.h <= 3.0 && r.y > ya && r.y < yb).then_some(*r) } else { None });
        assert!(line.is_some(), "a thin line the width of the text between the two paragraphs for {rule}");
    }
}

#[test]
fn two_dashes_a_dash_with_words_and_a_mixed_line_are_not_rules() {
    assert_eq!(text("--").plain(), "--");
    assert_eq!(text("---x").plain(), "---x");
    assert_eq!(text("-*-").plain(), "-*-");
}

#[test]
fn a_plain_text_never_reads_a_quote_or_a_rule() {
    let mut t = RichText::new(500);
    t.set_plain("> from a log\n---");
    assert_eq!(t.plain(), "> from a log\n---");
}

#[test]
fn every_word_stays_where_the_plain_text_says_with_quotes_and_rules_and_everything_fits_at_every_size() {
    let src = "# Head\n> quoted line that is long enough to wrap onto more lines than one at a narrow width, with words\n---\n- item\n> second quote\nend";
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut t = text(src);
            let d = record(w, h * 20.0, touch, s, &mut |c, th, m, r| {
                t.draw(c, th, m, r);
            });
            let m = metrics(w, h * 20.0, touch, s);
            check_hits(&d, crate::geom::Rect::new(0.0, 0.0, w, h * 20.0), &m, "richtext quote and rule");
            for i in 0..t.word_count() {
                let (a, b) = t.word_span(i).unwrap();
                let got: String = t.plain().chars().skip(a).take(b - a).collect();
                assert_eq!(got, t.word_text(i).unwrap());
            }
        }
    }
}
