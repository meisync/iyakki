//! F-SDK-807 (2026-12-03, lane W6-1): radial fills `radial(centre, edge)` in the CSS-like skin text. Written before the code (TDD-RULE).
//! To remove: this file, its `mod` line in lib.rs, `Fill::radial` and `rrect_gradient_radial` in `effects.rs`.

use crate::effects::{rrect_gradient_radial, Fill};
use crate::geom::Rect;
use crate::list::{ListCanvas, Op};
use crate::stylesheet::{parse, to_css};

#[test]
fn a_radial_fill_is_read_written_back_and_the_other_fills_are_unchanged() {
    let f = Fill::parse("linear(accent, card)").unwrap();
    assert!(!f.radial);
    let r = Fill::parse("radial(accent+10, accent-10)").unwrap();
    assert!(r.radial && !r.across);
    assert_eq!(r.text(), "radial(accent+10, accent-10)");
    assert_eq!(Fill::parse("linear(to right, accent, card)").unwrap().text(), "linear(to right, accent, card)");
    assert!(Fill::parse("radial(accent)").is_err(), "two colours are needed");
    assert!(Fill::parse("radial(accent, card, card)").is_err(), "no more than two colours");
    assert!(Fill::parse("radial(bogus, card)").is_err(), "an unknown colour is refused");
    let s = parse("button.primary:hover { fill: radial(accent+14, accent-4); }").unwrap_or_else(|e| panic!("{e:?}"));
    let css = to_css(&s.skin);
    assert!(css.contains("radial("), "{css}");
    assert_eq!(css, to_css(&parse(&css).unwrap().skin), "the text round-trips");
}

#[test]
fn a_radial_fill_goes_from_the_centre_colour_outwards_to_the_edge_colour_inside_the_rectangle() {
    let mut c = ListCanvas::new(300.0, 200.0);
    let r = Rect::new(10.0, 10.0, 200.0, 100.0);
    rrect_gradient_radial(&mut c, r, 8.0, [250, 0, 0, 255], [0, 0, 250, 255]);
    let rects: Vec<(Rect, [u8; 4])> = c
        .finish()
        .ops
        .iter()
        .filter_map(|o| if let Op::RoundRect(rc, _, col) = o { Some((*rc, *col)) } else { None })
        .collect();
    assert!(rects.len() >= 6, "several rings, got {}", rects.len());
    assert_eq!(rects[0].0, r, "the outermost ring is the whole rectangle");
    assert!(rects[0].1[2] > 220 && rects[0].1[0] < 30, "and it is the edge colour");
    assert!(rects.windows(2).all(|w| w[1].0.w < w[0].0.w && w[1].0.h < w[0].0.h), "each ring is smaller than the one under it");
    assert!(rects.windows(2).all(|w| w[1].1[0] >= w[0].1[0] && w[1].1[2] <= w[0].1[2]), "red rises and blue falls towards the centre");
    let last = rects[rects.len() - 1];
    assert!(last.1[0] > 200, "the middle is nearly the centre colour");
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert!(rects.iter().all(|(q, _)| (q.x + q.w / 2.0 - cx).abs() < 0.01 && (q.y + q.h / 2.0 - cy).abs() < 0.01), "every ring is centred");
    assert!(rects.iter().all(|(q, _)| q.x >= r.x - 0.01 && q.y >= r.y - 0.01 && q.x + q.w <= r.x + r.w + 0.01 && q.y + q.h <= r.y + r.h + 0.01), "inside");
}

#[test]
fn equal_colours_a_tiny_rectangle_and_an_empty_one_are_safe() {
    let mut flat = ListCanvas::new(300.0, 100.0);
    rrect_gradient_radial(&mut flat, Rect::new(0.0, 0.0, 100.0, 40.0), 8.0, [9, 9, 9, 255], [9, 9, 9, 255]);
    assert_eq!(flat.finish().ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).count(), 1, "two equal colours are one flat fill");
    for (w, h) in [(0.0, 0.0), (1.0, 1.0), (3.0, 90.0), (-5.0, 10.0)] {
        let mut c = ListCanvas::new(100.0, 100.0);
        rrect_gradient_radial(&mut c, Rect::new(0.0, 0.0, w, h), 4.0, [1, 2, 3, 255], [200, 100, 50, 255]);
        let n = c.finish().ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).count();
        assert!(n <= 1 || (w > 0.0 && h > 0.0), "no ring for an empty rectangle");
    }
}
