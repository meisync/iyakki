use super::*;
use crate::canvas::TextStyle;
use crate::geom::Rect;
use crate::tokens::{Line, Radius, Space, Tokens};
use crate::typeface::{Family, FontRole, TextOpts, TypeStyle};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn the_width_breakpoints_are_600_and_900_units() {
    assert_eq!((COMPACT_BELOW, MEDIUM_BELOW), (600.0, 900.0));
    assert_eq!(SizeClass::for_width(0.0), SizeClass::Compact);
    assert_eq!(SizeClass::for_width(599.9), SizeClass::Compact);
    assert_eq!(SizeClass::for_width(600.0), SizeClass::Medium);
    assert_eq!(SizeClass::for_width(899.9), SizeClass::Medium);
    assert_eq!(SizeClass::for_width(900.0), SizeClass::Expanded);
    assert_eq!(SizeClass::for_width(4096.0), SizeClass::Expanded);
}

#[test]
fn the_touch_and_pointer_target_minimums_are_44_and_24() {
    assert_eq!((MIN_TOUCH, MIN_POINTER), (44.0, 24.0));
    assert_eq!(Metrics::new(800.0, 600.0, 1.0, 1.0, true).min_target(), 44.0);
    assert_eq!(Metrics::new(800.0, 600.0, 1.0, 1.0, false).min_target(), 24.0);
}

#[test]
fn metrics_new_takes_the_class_area_and_density_from_the_window() {
    let m = Metrics::new(800.0, 600.0, 2.0, 1.0, true);
    assert_eq!(m.class, SizeClass::Medium);
    assert_eq!(m.area, Rect::new(0.0, 0.0, 800.0, 600.0));
    assert_eq!(m.density, 2.0);
    assert!(m.touch);
    assert_eq!(m.tokens, Tokens::default());
    assert_eq!(m.type_style, TypeStyle::default());
}

#[test]
fn the_person_text_scale_is_kept_inside_half_to_triple() {
    assert_eq!(Metrics::new(800.0, 600.0, 1.0, 10.0, false).text_scale, 3.0);
    assert_eq!(Metrics::new(800.0, 600.0, 1.0, 0.1, false).text_scale, 0.5);
    assert_eq!(Metrics::new(800.0, 600.0, 1.0, 1.5, false).text_scale, 1.5);
}

#[test]
fn the_type_scale_bases_are_the_sizes_the_widgets_were_drawn_at() {
    let bases = [
        TypeRole::Caption,
        TypeRole::Small,
        TypeRole::Body,
        TypeRole::Label,
        TypeRole::Large,
        TypeRole::Title,
        TypeRole::Heading,
        TypeRole::Display,
    ]
    .map(TypeRole::base);
    assert_eq!(bases, [12.0, 13.0, 14.0, 15.0, 17.0, 20.0, 22.0, 24.0]);
}

#[test]
fn a_type_role_size_follows_the_person_text_scale() {
    let normal = Metrics::new(800.0, 600.0, 1.0, 1.0, false);
    let big = Metrics::new(800.0, 600.0, 1.0, 1.5, false);
    assert_eq!(normal.size(TypeRole::Body), 14.0);
    assert_eq!(big.size(TypeRole::Body), 21.0);
    assert_eq!(big.size(TypeRole::Display), 36.0);
}

#[test]
fn leading_is_the_size_times_the_line_height_of_the_type_style() {
    let m = Metrics::new(800.0, 600.0, 1.0, 1.0, false);
    assert!(close(m.leading(14.0), 14.0 * TypeStyle::NORMAL_LINE));
    let tall = Metrics::new(800.0, 600.0, 1.0, 1.0, false).with_type(TypeStyle::new(Family::Default, 2.0, 0.0, false));
    // the line height is clamped to 1.8 before it is used
    assert!(close(tall.leading(10.0), 18.0));
}

#[test]
fn with_type_puts_the_family_and_figures_into_the_text_options() {
    let m = Metrics::new(800.0, 600.0, 1.0, 1.0, false).with_type(TypeStyle::new(Family::Liberation, 1.5, 0.1, true));
    assert_eq!(m.type_style.family, Family::Liberation);
    assert_eq!(m.type_style.opts(), TextOpts { family: Family::Liberation, tracking: 0.1, tabular: true });
}

#[test]
fn text_style_gives_the_size_leading_and_the_role_style() {
    let m = Metrics::new(800.0, 600.0, 1.0, 1.0, false);
    let body = m.text_style(FontRole::Body, TypeRole::Body);
    assert_eq!(body.style, TextStyle::Regular);
    assert_eq!(body.size, 14.0);
    assert!(close(body.leading, 14.0 * TypeStyle::NORMAL_LINE));
    assert!(body.opts.is_default());

    let heading = m.text_style(FontRole::Display, TypeRole::Display);
    assert_eq!((heading.style, heading.size), (TextStyle::Bold, 24.0));

    let code = m.text_style(FontRole::Mono, TypeRole::Caption);
    assert_eq!((code.style, code.size), (TextStyle::Mono, 12.0));
}

#[test]
fn gaps_radii_and_lines_come_from_the_default_tokens() {
    let m = Metrics::new(800.0, 600.0, 1.0, 1.0, false);
    assert_eq!(m.gap(Space::Xxs), 2.0);
    assert_eq!(m.gap(Space::Md), 8.0);
    assert_eq!(m.gap(Space::Xl), 16.0);
    assert_eq!([m.radius(Radius::Sm), m.radius(Radius::Md), m.radius(Radius::Lg)], [6.0, 8.0, 10.0]);
    assert_eq!([m.line(Line::Hair), m.line(Line::Normal), m.line(Line::Thick)], [1.0, 1.0, 2.0]);
}

#[test]
fn the_side_gutter_grows_with_the_size_class() {
    assert_eq!(Metrics::new(500.0, 600.0, 1.0, 1.0, false).gutter(), 12.0);
    assert_eq!(Metrics::new(700.0, 600.0, 1.0, 1.0, false).gutter(), 20.0);
    assert_eq!(Metrics::new(1200.0, 600.0, 1.0, 1.0, false).gutter(), 28.0);
}
