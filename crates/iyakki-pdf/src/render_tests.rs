use super::*;
use crate::file::File;
use crate::geom::Matrix;
use crate::interp::{GState, Sink};
use crate::obj::parse_value;
use crate::tests_support::*;

const STYLE: FontStyle = FontStyle { bold: false, italic: false, mono: false, serif: false };

fn px(s: &RenderSink, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * s.canvas.w + x) * 4) as usize;
    [s.canvas.rgba[i], s.canvas.rgba[i + 1], s.canvas.rgba[i + 2], s.canvas.rgba[i + 3]]
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Seg> {
    vec![Seg::Move(x0, y0), Seg::Line(x1, y0), Seg::Line(x1, y1), Seg::Line(x0, y1), Seg::Close]
}

fn gs_with_fill(rgb: [f32; 3]) -> GState {
    let mut gs = GState::new(Matrix::ID);
    gs.fill = rgb;
    gs
}

fn dict(s: &str) -> Dict {
    parse_value(s.as_bytes(), 0).and_then(|o| o.dict().map(|d| (**d).clone())).expect("a dictionary")
}

#[test]
fn box_glyphs_draw_a_hollow_box_and_leave_spaces_empty() {
    let space = BoxGlyphs.glyph(' ', STYLE, 12.0).unwrap();
    assert_eq!((space.w, space.h, space.alpha.len()), (0, 0, 0));

    // 10 px: a 5 x 7 box, outline only, sitting on the baseline
    let a = BoxGlyphs.glyph('A', STYLE, 10.0).unwrap();
    assert_eq!((a.left, a.top, a.w, a.h), (0, -7, 5, 7));
    assert_eq!(a.alpha[0], 255);
    assert_eq!(a.alpha[4], 255);
    assert_eq!(a.alpha[6], 0);
}

#[test]
fn box_glyph_size_is_clamped_to_a_usable_minimum() {
    let a = BoxGlyphs.glyph('A', STYLE, 0.0).unwrap();
    assert_eq!((a.w, a.h), (2, 2));
}

#[test]
fn a_fill_paints_the_covered_pixels_only() {
    let mut s = RenderSink::new(10, 10, &BoxGlyphs);
    s.fill(&rect(2.0, 2.0, 6.0, 6.0), false, &gs_with_fill([1.0, 0.0, 0.0]));
    assert_eq!(px(&s, 3, 3), [255, 0, 0, 255]);
    assert_eq!(px(&s, 7, 7), [255, 255, 255, 255]);
}

#[test]
fn a_clip_limits_what_a_later_fill_can_paint() {
    let mut s = RenderSink::new(10, 10, &BoxGlyphs);
    s.clip(&rect(0.0, 0.0, 5.0, 10.0), false);
    s.fill(&rect(0.0, 0.0, 10.0, 10.0), false, &gs_with_fill([1.0, 0.0, 0.0]));
    assert_eq!(px(&s, 2, 2), [255, 0, 0, 255]);
    assert_eq!(px(&s, 7, 2), [255, 255, 255, 255]);
}

#[test]
fn restore_brings_back_the_clip_saved_before_it() {
    let mut s = RenderSink::new(10, 10, &BoxGlyphs);
    s.save();
    s.clip(&rect(0.0, 0.0, 2.0, 2.0), false);
    s.restore();
    s.fill(&rect(0.0, 0.0, 10.0, 10.0), false, &gs_with_fill([1.0, 0.0, 0.0]));
    assert_eq!(px(&s, 9, 9), [255, 0, 0, 255]);
}

#[test]
fn an_image_that_cannot_be_read_draws_a_grey_box_and_says_why() {
    let mut s = RenderSink::new(4, 4, &BoxGlyphs);
    let d = dict("<< /Width 1 /Height 1 /Filter /JPXDecode >>");
    let mut gs = GState::new(Matrix([4.0, 0.0, 0.0, 4.0, 0.0, 0.0]));
    gs.fill = [0.0; 3];
    let res = Dict::new();
    let f = File::open(simple(&["BT ET"])).unwrap();
    s.image(&f, ImageSrc::Inline(&d, &[0u8]), &res, &gs);
    assert!(s.notes.contains("JPXDecode pictures are not shown (a grey box is drawn)"), "{:?}", s.notes);
    assert_eq!(px(&s, 1, 1)[0], 209);
}

