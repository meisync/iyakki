//! The backgrounds: the sun, moon, stars, rays, clouds, mountain ranges, hills, ground, fog and trails, each drawn with the
//! number of parts it should have, at the place it should be.

use super::super::art::{Art, Time};
use iyakki_story_model::PictureStyle;

fn comic() -> Art {
    Art::new(PictureStyle::Comic, Time::Day, 1)
}

fn count(s: &str, needle: &str) -> usize {
    s.matches(needle).count()
}

#[test]
fn the_sun_is_a_disc_with_twelve_rays_and_a_glow() {
    let mut a = comic();
    a.sun(100.0, 50.0, 10.0, [255, 200, 0]);
    assert_eq!(count(&a.out, "<line "), 12);
    assert!(a.out.contains("<circle cx=\"100\" cy=\"50\" r=\"10\" fill="));
    assert!(a.out.contains("<circle cx=\"100\" cy=\"50\" r=\"34\" fill="));
}

#[test]
fn the_moon_is_a_glow_a_disc_and_four_craters() {
    let mut a = comic();
    a.moon(300.0, 40.0, 12.0);
    assert_eq!(count(&a.out, "<circle "), 6);
    assert!(a.out.contains("<circle cx=\"300\" cy=\"40\" r=\"12\" fill=\"#f6f0d0\""));
}

#[test]
fn stars_are_dots_and_every_seventh_one_is_a_sparkle() {
    let mut a = comic();
    a.stars(10, 100.0);
    assert_eq!(count(&a.out, "<polygon "), 2);
    assert_eq!(count(&a.out, "fill=\"#fffbe6\""), 8);
}

#[test]
fn the_light_rays_are_five_shafts() {
    let mut a = comic();
    a.rays(200.0, 1.0);
    assert_eq!(count(&a.out, "<polygon "), 5);
}

#[test]
fn a_cloud_is_a_group_moved_and_scaled_to_its_place() {
    let mut a = comic();
    a.cloud(100.0, 50.0, 1.0);
    assert!(a.out.starts_with("<g transform=\"translate(100 50) scale(1.00 1.00)\">"));
    assert!(a.out.ends_with("</g>"));
}

#[test]
fn a_mountain_range_is_its_outline_and_one_shadow_per_peak() {
    let mut a = comic();
    a.range(200.0, 100.0, [90, 90, 120], false, 3);
    assert_eq!(count(&a.out, "<polygon "), 4);
}

#[test]
fn a_snowy_range_adds_a_cap_on_every_peak() {
    let mut a = comic();
    a.range(200.0, 100.0, [90, 90, 120], true, 3);
    assert_eq!(count(&a.out, "<polygon "), 7);
}

#[test]
fn a_rolling_hill_is_drawn_as_a_shape_and_a_crest_line() {
    let mut a = comic();
    a.hills(160.0, 10.0, 2.0, [60, 140, 60], 240.0);
    assert_eq!(count(&a.out, "<path "), 2);
}

#[test]
fn the_ground_is_one_wavy_shape_filled_with_a_gradient() {
    let mut a = comic();
    a.ground(180.0, [60, 120, 60], [30, 80, 30], 4.0);
    assert_eq!(count(&a.out, "<path "), 1);
    assert!(a.out.contains("fill=\"url(#"));
    assert_eq!(count(&a.defs, "<linearGradient "), 1);
}

#[test]
fn fog_is_a_soft_ellipse_at_its_height() {
    let mut a = comic();
    a.fog(120.0, 30.0, 0.5);
    assert!(a.out.contains("<ellipse cx=\"200\" cy=\"120\" rx=\"260\" ry=\"30\""));
}
