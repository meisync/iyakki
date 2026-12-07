//! F-SDK-9975 (2026-12-06, lane plan-a, written before the code): a picture the app hands to the text for an image line (`![alt](address)`) is drawn in the
//! text, in proportion and never larger than itself, with its words under it as the caption; with no picture given the line is the named box it was.
//! To remove: delete this file and its `mod` line in lib.rs; in richtext.rs drop `set_picture`, `BlockBox::pic` and the lines marked F-SDK-9975.

use crate::canvas::{Image, ImageFormat};
use crate::list::{DisplayList, Op};
use crate::richtext::*;
use crate::widgetcheck_tests::*;

fn picture(w: u32, h: u32) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq: 1, data: std::sync::Arc::new(vec![200; (w * h * 4) as usize]) }
}

fn text(s: &str) -> RichText {
    let mut t = RichText::new(500);
    t.set_text(s);
    t
}

fn draw_all(t: &mut RichText, w: f32) -> DisplayList {
    record(w, 100_000.0, false, 1.0, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

fn images(d: &DisplayList) -> Vec<crate::geom::Rect> {
    d.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).collect()
}

fn y_of(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, y, .. } = o { (text == word).then_some(*y) } else { None }).unwrap_or_else(|| panic!("no text {word}"))
}

const DOC: &str = "before\n![the logo](docs/logo.png)\nafter";

#[test]
fn a_picture_given_for_an_image_line_is_drawn_in_its_place_and_the_text_after_it_moves_down() {
    let mut t = text(DOC);
    let plain = draw_all(&mut t, 800.0);
    assert!(images(&plain).is_empty(), "no picture is drawn until the app hands one over");
    let after_without = y_of(&plain, "after");
    t.set_picture(0, picture(200, 100));
    let d = draw_all(&mut t, 800.0);
    let r = images(&d);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!((r[0].w - 200.0).abs() < 0.5 && (r[0].h - 100.0).abs() < 0.5, "never larger than itself: {:?}", r[0]);
    assert!(y_of(&d, "before") < r[0].y && r[0].y < y_of(&d, "logo") && y_of(&d, "logo") < y_of(&d, "after"), "the picture, then its words as the caption, then the rest");
    assert!(y_of(&d, "after") > after_without + 90.0, "the text after the picture made room for it");
    let name = d.a11y().into_iter().find(|n| n.name == "the logo" && n.role == crate::canvas::Role::Image);
    assert!(name.is_some(), "a screen reader names the picture by its words: {:?}", d.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
}

#[test]
fn a_picture_wider_or_taller_than_the_room_is_scaled_down_with_its_shape_kept() {
    let mut t = text(DOC);
    t.set_picture(0, picture(400, 200));
    let d = draw_all(&mut t, 100.0);
    let r = images(&d)[0];
    assert!(r.w <= 100.0 + 0.5 && (r.w / r.h - 2.0).abs() < 0.02, "a narrow pane: {r:?}");
    let mut t = text(DOC);
    t.set_picture(0, picture(100, 1000));
    let d = draw_all(&mut t, 800.0);
    let r = images(&d)[0];
    assert!(r.h < 600.0 && (r.w / r.h - 100.0 / 1000.0).abs() < 0.002, "a very tall picture is cut to a height the page can hold, in proportion: {r:?}");
}

#[test]
fn a_picture_for_a_number_that_is_not_an_image_line_is_ignored_and_a_new_one_replaces_the_old() {
    let mut t = text(DOC);
    t.set_picture(5, picture(10, 10));
    assert!(images(&draw_all(&mut t, 800.0)).is_empty());
    t.set_picture(0, picture(200, 100));
    t.set_picture(0, picture(60, 30));
    let r = images(&draw_all(&mut t, 800.0));
    assert_eq!(r.len(), 1);
    assert!((r[0].w - 60.0).abs() < 0.5, "{r:?}");
}
