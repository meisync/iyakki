//! F-SDK-807 (2026-12-03, lane S3): `@media (max-width: N) { ... }` blocks and fills that run across (`linear(to right, a, b)`) in the CSS-like skin
//! text. Written before the code (TDD-RULE). To remove: this file, its `mod` line in lib.rs, `parse_for` and the media handling in `stylesheet.rs`,
//! `Fill::across` and `rrect_gradient_across` in `effects.rs`.

use crate::effects::{rrect_gradient_across, Fill};
use crate::geom::Rect;
use crate::list::{ListCanvas, Op};
use crate::stylesheet::{parse, parse_for, to_css};

const SHEET: &str = "skin { base: futuristic; glow: 1; }\n@media (max-width: 480) { skin { glow: 0.2; } button { radius: 4; } }\n@media (min-width: 900) { skin { glow: 2.5; } }\n";

fn glow_of(text: &str, width: Option<f32>) -> String {
    let s = parse_for(text, width).unwrap_or_else(|e| panic!("{e:?}"));
    to_css(&s.skin).lines().find(|l| l.trim_start().starts_with("glow:")).unwrap_or("").trim().to_string()
}

#[test]
fn a_media_block_applies_only_when_the_width_matches() {
    assert_eq!(glow_of(SHEET, Some(360.0)), "glow: 0.2;", "a phone takes the max-width block");
    assert_eq!(glow_of(SHEET, Some(480.0)), "glow: 0.2;", "the limit itself is inside");
    assert_eq!(glow_of(SHEET, Some(700.0)), "glow: 1;", "neither block in the middle");
    assert_eq!(glow_of(SHEET, Some(1200.0)), "glow: 2.5;", "a wide screen takes the min-width block");
    assert_eq!(glow_of(SHEET, None), "glow: 2.5;", "no width given: a wide screen, so `parse` is the same as a wide `parse_for`");
    let narrow = to_css(&parse_for(SHEET, Some(360.0)).unwrap().skin);
    assert!(narrow.contains("radius: 4"), "{narrow}");
    let wide = to_css(&parse_for(SHEET, Some(1200.0)).unwrap().skin);
    assert!(!wide.contains("radius: 4"), "{wide}");
    assert!(!narrow.contains("@media"), "the text written back holds the chosen values only");
}

#[test]
fn a_block_that_does_not_match_is_still_checked_with_its_line_and_column() {
    let t = "skin { glow: 1; }\n@media (max-width: 480) {\n  button { glow: banana; }\n}\n";
    let e = parse_for(t, Some(1000.0)).unwrap_err();
    assert!(e.iter().any(|x| x.line == 3), "{e:?}");
}

#[test]
fn a_bad_condition_an_unclosed_block_a_nested_media_and_a_theme_inside_are_refused() {
    for (t, line) in [
        ("@media (width: 480) { skin { glow: 1; } }", 1),
        ("@media (max-width: wide) { skin { glow: 1; } }", 1),
        ("@media (max-width: 480) { skin { glow: 1; }", 1),
        ("skin { glow: 1; }\n@media (max-width: 480) { @media (min-width: 100) { skin { glow: 1; } } }", 2),
        ("@media (max-width: 480) { theme { accent: #b79cff; } }", 1),
        ("@media (max-width: 480) { skin { glow: 1; } } }", 1),
    ] {
        let e = parse_for(t, Some(360.0)).unwrap_err();
        assert!(e.iter().any(|x| x.line == line), "{t}: {e:?}");
    }
}

#[test]
fn media_works_beside_variables_and_the_plain_parse_reads_a_sheet_without_media_as_before() {
    let t = ":root { --soft: 0.3; }\n@media (max-width: 600) { skin { glow: var(--soft); } }\n";
    assert_eq!(glow_of(t, Some(300.0)), "glow: 0.3;");
    assert!(parse("skin { glow: 1; }").is_ok());
}

#[test]
fn a_fill_that_runs_across_is_read_written_back_and_a_plain_one_is_unchanged() {
    let f = Fill::parse("linear(to right, accent+10, accent-10)").unwrap();
    assert!(f.across);
    assert_eq!(f.text(), "linear(to right, accent+10, accent-10)");
    let v = Fill::parse("linear(accent+10, accent-10)").unwrap();
    assert!(!v.across);
    assert_eq!(v.text(), "linear(accent+10, accent-10)", "a vertical fill is written exactly as before");
    assert!(Fill::parse("linear(to left, accent, card)").is_err(), "only `to right` and `to bottom` are known");
    assert!(!Fill::parse("linear(to bottom, accent, card)").unwrap().across);
    let s = parse("button.primary:hover { fill: linear(to right, accent+14, accent-4); }").unwrap_or_else(|e| panic!("{e:?}"));
    let again = parse(&to_css(&s.skin)).unwrap();
    assert_eq!(to_css(&s.skin), to_css(&again.skin));
    assert!(to_css(&s.skin).contains("to right"));
}

#[test]
fn the_across_fill_goes_from_the_left_colour_to_the_right_one_inside_the_rectangle() {
    let mut c = ListCanvas::new(300.0, 100.0);
    let r = Rect::new(10.0, 10.0, 200.0, 40.0);
    rrect_gradient_across(&mut c, r, 8.0, [200, 0, 0, 255], [0, 0, 200, 255]);
    let ops = c.finish().ops;
    let mut clip = None;
    let mut strips: Vec<(Rect, [u8; 4])> = Vec::new();
    for o in &ops {
        match o {
            Op::PushClip(r) => clip = Some(*r),
            Op::RoundRect(_, _, col) => {
                if let Some(r) = clip {
                    strips.push((r, *col));
                }
            }
            _ => {}
        }
    }
    assert!(strips.len() >= 8, "a handful of strips, got {}", strips.len());
    assert!(strips.windows(2).all(|w| w[0].0.x < w[1].0.x), "left to right");
    assert!(strips.windows(2).all(|w| w[0].1[0] >= w[1].1[0] && w[0].1[2] <= w[1].1[2]), "red falls and blue rises");
    assert!(strips[0].1[0] > 190 && strips[strips.len() - 1].1[2] > 190, "the ends are the two colours");
    assert!(strips.iter().all(|(s, _)| s.x >= r.x - 0.01 && s.x + s.w <= r.x + r.w + 0.01), "inside the rectangle");
    let mut flat = ListCanvas::new(300.0, 100.0);
    rrect_gradient_across(&mut flat, r, 8.0, [9, 9, 9, 255], [9, 9, 9, 255]);
    assert_eq!(flat.finish().ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).count(), 1, "two equal colours are one flat fill");
}
