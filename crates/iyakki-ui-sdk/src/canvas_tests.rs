use super::*;
use std::sync::Arc;

use crate::geom::Rect;
use crate::list::ListCanvas;

fn counting() -> ListCanvas {
    // every character is `size` wide: the widths in these tests are plain multiples of the size
    ListCanvas::with_measure(100.0, 100.0, Box::new(|size, s, _| s.chars().count() as f32 * size))
}

fn rgba(w: u32, h: u32, len: usize) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq: 1, data: Arc::new(vec![0; len]) }
}

#[test]
fn with_state_keeps_the_five_flag_bits_and_drops_the_rest() {
    let h = Hit::new(1, "x", Role::Field).with_state(Hit::CHECKED | Hit::SECRET);
    assert_eq!(h.state, 18);
    assert_eq!(Hit::new(1, "x", Role::Field).with_state(255).state, 31);
}

#[test]
fn a_well_formed_rgba_picture_passes_the_check() {
    assert_eq!(rgba(2, 2, 16).check(), Ok(()));
    assert_eq!(rgba(4096, 1, 4096 * 4).check(), Ok(()));
}

#[test]
fn a_picture_with_no_pixels_or_too_many_is_refused_by_its_size() {
    let size_msg = Err("an image is 1 to 4096 pixels each way".to_string());
    assert_eq!(rgba(0, 2, 0).check(), size_msg);
    assert_eq!(rgba(2, 0, 0).check(), size_msg);
    assert_eq!(rgba(4097, 1, 0).check(), size_msg);
    assert_eq!(rgba(1, 4097, 0).check(), size_msg);
}

#[test]
fn an_rgba_picture_must_carry_exactly_width_by_height_by_four_bytes() {
    let msg = Err("an RGBA image has width x height x 4 bytes".to_string());
    assert_eq!(rgba(2, 2, 15).check(), msg);
    assert_eq!(rgba(2, 2, 17).check(), msg);
}

#[test]
fn a_picture_over_one_megabyte_is_refused_whatever_its_format() {
    let big = Image { format: ImageFormat::Jpeg, width: 10, height: 10, seq: 0, data: Arc::new(vec![0xFF; MAX_IMAGE_BYTES + 1]) };
    assert_eq!(big.check(), Err("an image is at most 1024 KB".to_string()));
}

#[test]
fn a_jpeg_must_start_with_the_soi_marker() {
    let good = Image { format: ImageFormat::Jpeg, width: 1, height: 1, seq: 0, data: Arc::new(vec![0xFF, 0xD8, 0x00]) };
    assert_eq!(good.check(), Ok(()));
    let bad = Image { format: ImageFormat::Jpeg, width: 1, height: 1, seq: 0, data: Arc::new(vec![0x89, 0x50]) };
    assert_eq!(bad.check(), Err("a JPEG image starts with FF D8".to_string()));
}

#[test]
fn contain_fits_a_picture_inside_the_area_and_centres_it() {
    assert_eq!(contain(Rect::new(0.0, 0.0, 200.0, 100.0), 100, 100), Rect::new(50.0, 0.0, 100.0, 100.0));
    assert_eq!(contain(Rect::new(10.0, 20.0, 100.0, 100.0), 200, 50), Rect::new(10.0, 57.5, 100.0, 25.0));
    assert_eq!(contain(Rect::new(0.0, 0.0, 300.0, 100.0), 100, 200), Rect::new(125.0, 0.0, 50.0, 100.0));
}

#[test]
fn contain_gives_an_empty_rectangle_for_an_empty_picture_or_area() {
    assert_eq!(contain(Rect::new(5.0, 6.0, 100.0, 100.0), 0, 10), Rect::new(5.0, 6.0, 0.0, 0.0));
    assert_eq!(contain(Rect::new(5.0, 6.0, 0.0, 100.0), 10, 10), Rect::new(5.0, 6.0, 0.0, 0.0));
}

#[test]
fn fit_keeps_text_that_already_fits_unchanged() {
    let mut c = counting();
    assert_eq!(fit(&mut c, 10.0, "hello world", TextStyle::Regular, 110.0), "hello world");
}

#[test]
fn fit_cuts_text_and_adds_an_ellipsis_so_it_fits_the_width() {
    let mut c = counting();
    // 11 characters at 10 wide: 9 letters and the ellipsis make 100, which fits 100
    assert_eq!(fit(&mut c, 10.0, "hello world", TextStyle::Regular, 100.0), "hello wor\u{2026}");
    // 2 letters and the ellipsis make 30
    assert_eq!(fit(&mut c, 10.0, "hello world", TextStyle::Regular, 30.0), "he\u{2026}");
}

#[test]
fn fit_gives_just_an_ellipsis_when_not_even_one_letter_fits() {
    let mut c = counting();
    assert_eq!(fit(&mut c, 10.0, "hello", TextStyle::Regular, 5.0), "\u{2026}");
}

// F-SDK-7904: the radial glow primitive. It is a provided method of `Canvas` (rings of round rectangles), so every canvas shows it.
// To remove: delete these tests and `Canvas::radial_glow`.

fn glow_rects(c: ListCanvas) -> Vec<(Rect, f32, crate::geom::Color)> {
    c.finish().ops.into_iter().filter_map(|o| if let crate::list::Op::RoundRect(r, rad, col) = o { Some((r, rad, col)) } else { None }).collect()
}

#[test]
fn a_radial_glow_is_rings_that_shrink_from_the_outer_colour_at_the_edge_to_the_inner_colour_at_the_centre() {
    let mut c = counting();
    let (inner, outer) = ([255u8, 0, 0, 200], [0u8, 0, 255, 0]);
    c.radial_glow(50.0, 40.0, 30.0, inner, outer);
    let rings = glow_rects(c);
    assert!(rings.len() >= 8, "a smooth glow is several rings, got {}", rings.len());
    for (r, rad, _) in &rings {
        assert!((r.x + r.w / 2.0 - 50.0).abs() < 0.01 && (r.y + r.h / 2.0 - 40.0).abs() < 0.01, "ring is centred");
        assert!((rad - r.w / 2.0).abs() < 0.01 && (r.w - r.h).abs() < 0.01, "ring is a circle");
    }
    assert!(rings.windows(2).all(|w| w[0].0.w > w[1].0.w), "rings shrink");
    assert!((rings[0].0.w - 60.0).abs() < 0.01, "the biggest ring is the radius across");
    assert!(rings.windows(2).all(|w| w[0].2[3] <= w[1].2[3]), "the alpha rises towards the centre");
    assert!(rings.last().unwrap().2[2] < 20 && rings[0].2[2] > 200, "the centre is nearly the inner colour (little blue), the edge nearly the outer one");
}

#[test]
fn a_radial_glow_of_no_radius_or_no_alpha_draws_nothing() {
    let mut c = counting();
    c.radial_glow(10.0, 10.0, 0.0, [1, 2, 3, 255], [1, 2, 3, 0]);
    c.radial_glow(10.0, 10.0, 20.0, [1, 2, 3, 0], [1, 2, 3, 0]);
    assert!(glow_rects(c).is_empty());
}


/// F-SDK-227: the switch role has its own key in the display list text form, and the key reads back to the role.
/// Written test first (red: `Role::Switch` did not exist).
#[test]
fn the_switch_role_has_its_own_key_and_reads_back() {
    assert_eq!(Role::Switch.key(), "switch");
    assert_eq!(Role::from_key("switch"), Some(Role::Switch));
}
