use std::collections::BTreeSet;

use crate::canvas::{Canvas, Hit, Image, Role, TextStyle};
use crate::geom::{Color, Rect};
use crate::icons::*;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::path::Seg;
use crate::raster::RasterCanvas;
use crate::widgetcheck_tests::*;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

/// The names of the 41 icons of the older toolkit (`gfx.rs` `Icon`); the volume icon has five states there.
const OLD_ICONS: [&str; 40] = [
    "chat", "rag", "mcp", "cli", "users", "lock", "power", "logout", "settings", "clipboard", "mic", "speaker", "runs", "edit", "browser", "camera", "mesh", "k8s", "radio", "scan", "skills", "usage", "calendar", "system", "media", "ide", "bell", "data", "tales", "store",
    "dash", "flows", "devices", "disks", "lab", "git", "doctor", "checkup", "learn", "home",
];

const INK: Color = [250, 250, 250, 255];

fn points(s: &Shape) -> Vec<(f32, f32)> {
    s.segs
        .iter()
        .flat_map(|g| match *g {
            Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
            Seg::Quad(a, b, x, y) => vec![(a, b), (x, y)],
            Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
            Seg::Close => vec![],
        })
        .collect()
}

fn paths(d: &DisplayList) -> Vec<(Option<Color>, Option<(Color, f32)>, Vec<Seg>)> {
    d.ops.iter().filter_map(|o| if let Op::Path { fill, stroke, segs } = o { Some((*fill, *stroke, segs.clone())) } else { None }).collect()
}

fn listed(name: &str, r: Rect) -> DisplayList {
    let mut c = ListCanvas::new(200.0, 200.0);
    c.icon(name, r, INK);
    c.finish()
}

/// The pixels an icon inks on a black ground, `side` pixels square.
fn inked(name: &str, side: u32) -> Vec<bool> {
    let mut g = Gfx::new(side, side);
    g.clear([0, 0, 0, 255]);
    {
        let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: side as f32, h: side as f32 }, 1.0);
        c.icon(name, Rect::new(0.0, 0.0, side as f32, side as f32), INK);
    }
    g.rgba().chunks(4).map(|p| p[0] > 60).collect()
}

#[test]
fn all_forty_one_older_icons_are_there_under_a_name_and_the_names_are_unique() {
    assert_eq!(NAMES.len(), 70);
    let set: BTreeSet<&str> = NAMES.iter().copied().collect();
    assert_eq!(set.len(), NAMES.len(), "no name twice");
    for n in OLD_ICONS {
        assert!(set.contains(n), "{n}");
    }
    for v in 0..5 {
        assert!(set.contains(format!("volume-{v}").as_str()), "volume-{v}");
    }
    assert_eq!(OLD_ICONS.len() + 1, 41, "40 names and the volume icon (five states): the 41 icons of the older toolkit");
    for n in NAMES {
        assert!(n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{n}");
    }
}

#[test]
fn every_icon_is_a_few_shapes_with_finite_points_inside_the_unit_box() {
    for n in NAMES {
        let list = shapes(n).unwrap_or_else(|| panic!("{n} has no shapes"));
        assert!(!list.is_empty() && list.len() < 24, "{n}: {}", list.len());
        for s in &list {
            assert!(matches!(s.segs[0], Seg::Move(..)), "{n} starts with a move");
            for (x, y) in points(s) {
                assert!(x.is_finite() && y.is_finite() && (-0.01..=1.01).contains(&x) && (-0.01..=1.01).contains(&y), "{n}: ({x}, {y}) is outside the box");
            }
        }
    }
    assert!(shapes("nothing").is_none() && shapes("").is_none() && shapes("Chat").is_none(), "names are exact");
    // `volume` is the loudest wave state
    assert_eq!(shapes("volume"), shapes("volume-3"));
}

#[test]
fn the_volume_icon_has_five_states_a_cross_one_to_three_waves_and_a_slash() {
    let count = |n: &str| shapes(n).unwrap().len();
    assert_eq!(count("volume-0"), 3, "the speaker and the two bars of a cross");
    assert_eq!((count("volume-1"), count("volume-2"), count("volume-3")), (2, 3, 4), "the speaker and one to three waves");
    assert_eq!(count("volume-4"), 2, "the speaker and one slash");
}

#[test]
fn an_icon_draws_only_paths_in_the_given_colour_inside_the_largest_centred_square_with_a_stroke_in_proportion() {
    for n in NAMES {
        let r = Rect::new(20.0, 30.0, 100.0, 60.0);
        let d = listed(n, r);
        let p = paths(&d);
        assert!(!p.is_empty() && p.len() == d.ops.len(), "{n}: only paths");
        let side = 60.0;
        let (x0, y0) = (20.0 + (100.0 - side) / 2.0, 30.0);
        for (fill, stroke, segs) in p {
            let (c, w) = match (fill, stroke) {
                (Some(c), None) => (c, 0.0),
                (None, Some((c, w))) => (c, w),
                other => panic!("{n}: a shape is a fill or a stroke, got {other:?}"),
            };
            assert_eq!(c, INK, "{n}");
            if w > 0.0 {
                assert!((w - side * 0.075).abs() < 0.01, "{n}: stroke {w}");
            }
            for g in segs {
                let pts = match g {
                    Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
                    Seg::Quad(a, b, x, y) => vec![(a, b), (x, y)],
                    Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
                    Seg::Close => vec![],
                };
                for (x, y) in pts {
                    assert!(x >= x0 - 1.0 && x <= x0 + side + 1.0 && y >= y0 - 1.0 && y <= y0 + side + 1.0, "{n}: ({x}, {y}) outside the square {x0},{y0} {side}");
                }
            }
        }
    }
    // a small icon keeps a stroke you can see
    let d = listed("chat", Rect::new(0.0, 0.0, 12.0, 12.0));
    assert!(paths(&d).iter().filter_map(|p| p.1).all(|(_, w)| w >= 1.5), "never thinner than a point and a half");
}

#[test]
fn a_name_that_is_not_an_icon_draws_nothing_and_an_empty_rectangle_is_harmless() {
    assert!(listed("no-such-icon", Rect::new(0.0, 0.0, 24.0, 24.0)).ops.is_empty());
    assert!(!draw(&mut ListCanvas::new(10.0, 10.0), "nope", Rect::new(0.0, 0.0, 10.0, 10.0), INK));
    assert!(draw(&mut ListCanvas::new(10.0, 10.0), "home", Rect::new(0.0, 0.0, 10.0, 10.0), INK));
    assert!(listed("home", Rect::new(0.0, 0.0, 0.0, 24.0)).ops.is_empty());
    assert!(listed("home", Rect::new(0.0, 0.0, 24.0, -3.0)).ops.is_empty());
}

/// A canvas that implements only what the trait requires: the default `icon` and `path` must still show an icon on it.
struct Bare {
    lines: usize,
    rects: usize,
}

impl Canvas for Bare {
    fn size(&self) -> (f32, f32) {
        (100.0, 100.0)
    }
    fn rect(&mut self, _: Rect, _: Color) {
        self.rects += 1;
    }
    fn rrect(&mut self, _: Rect, _: f32, _: Color) {}
    fn outline(&mut self, _: Rect, _: f32, _: f32, _: Color) {}
    fn line(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: Color) {
        self.lines += 1;
    }
    fn gradient(&mut self, _: Rect, _: Color, _: Color) {}
    fn shadow(&mut self, _: Rect, _: f32, _: f32, _: Color) {}
    fn text(&mut self, _: f32, _: f32, _: f32, _: Color, _: &str, _: TextStyle) -> f32 {
        0.0
    }
    fn measure(&mut self, _: f32, _: &str, _: TextStyle) -> f32 {
        0.0
    }
    fn clipped(&mut self, _: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        f(self)
    }
    fn image(&mut self, _: Rect, _: &Image) {}
    fn layer(&mut self, _: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        f(self)
    }
    fn defer(&mut self, f: Box<dyn FnOnce(&mut dyn Canvas)>) {
        f(self);
    }
    fn hit(&mut self, _: Rect, _: crate::canvas::Hit) {}
}

#[test]
fn a_canvas_that_knows_nothing_of_icons_or_paths_still_draws_them_through_the_defaults() {
    for n in ["chat", "settings", "volume-4", "calendar"] {
        let mut b = Bare { lines: 0, rects: 0 };
        b.icon(n, Rect::new(0.0, 0.0, 48.0, 48.0), INK);
        assert!(b.lines > 4, "{n}: strokes become lines ({})", b.lines);
    }
    let mut b = Bare { lines: 0, rects: 0 };
    b.icon("nothing", Rect::new(0.0, 0.0, 48.0, 48.0), INK);
    assert_eq!((b.lines, b.rects), (0, 0));
    // a filled dot becomes bands
    let mut b = Bare { lines: 0, rects: 0 };
    b.icon("chat", Rect::new(0.0, 0.0, 48.0, 48.0), INK);
    assert!(b.rects > 0, "the dots of the chat bubble are filled");
}

#[test]
fn the_pixel_canvas_inks_every_icon_a_reasonable_share_of_its_square_and_no_two_icons_look_alike() {
    let mut seen: Vec<(&str, Vec<bool>)> = Vec::new();
    for n in NAMES {
        let px = inked(n, 48);
        let share = px.iter().filter(|p| **p).count() as f32 / px.len() as f32;
        assert!(share > 0.03 && share < 0.5, "{n}: inks {:.1} percent of its square", share * 100.0);
        // nothing at the very edge of the square (the drawing has a margin)
        for i in 0..48 {
            assert!(!px[i] && !px[47 * 48 + i] && !px[i * 48] && !px[i * 48 + 47] || n.starts_with("chevron") || n == "plus" || n == "minus", "{n}: ink at the edge");
        }
        for (m, other) in &seen {
            let diff = px.iter().zip(other).filter(|(a, b)| a != b).count();
            assert!(diff > 40, "{n} and {m} look alike ({diff} pixels differ)");
        }
        seen.push((n, px));
    }
    // small sizes still show something
    for n in NAMES {
        assert!(inked(n, 16).iter().any(|p| *p), "{n} at 16 pixels");
    }
}

#[test]
fn an_icon_survives_the_text_form_of_the_display_list_so_a_browser_and_a_client_draw_it() {
    let mut c = ListCanvas::new(100.0, 100.0);
    for (i, n) in NAMES.iter().enumerate() {
        c.icon(n, Rect::new((i % 8) as f32 * 12.0, (i / 8) as f32 * 12.0, 12.0, 12.0), INK);
    }
    let d = c.finish();
    let back = DisplayList::parse(&d.to_text()).expect("the list parses");
    assert_eq!(back.ops.len(), d.ops.len());
    assert_eq!(back.to_text(), d.to_text());
}

#[test]
fn an_icon_button_is_a_named_button_big_enough_with_the_icon_inside_it_at_every_size() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let area = Rect::new(0.0, 0.0, w, h);
            let m = metrics(w, h, touch, scale);
            let d = record(w, h, touch, scale, &mut |c, th, m, r| {
                let a = icon_button(c, th, m, Rect::new(r.x, r.y, 1.0, 1.0), "settings", "Open Settings", 11);
                icon_button(c, th, m, Rect::new(a.right() + 4.0, r.y, 80.0, 80.0), "chat", "Open Chat", 12);
            });
            assert_eq!(check_hits(&d, area, &m, "icon_button"), 2);
            let (r, hit) = hit_named(&d, "Open Settings");
            assert_eq!((hit.action, hit.role), (11, Role::Button));
            assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target() - 0.5, "grown to the smallest target: {r:?}");
            assert_eq!(hit.state & Hit::DISABLED, 0);
            // the icon is drawn inside the button
            let first_path = paths(&d).into_iter().next().expect("an icon");
            if let Seg::Move(x, y) = first_path.2[0] {
                assert!(x >= r.x - 0.5 && x <= r.right() + 0.5 && y >= r.y - 0.5 && y <= r.bottom() + 0.5, "({x}, {y}) in {r:?}");
            }
        }
    }
}

fn max_stroke(d: &DisplayList) -> f32 {
    paths(d).iter().filter_map(|p| p.1).map(|s| s.1).fold(0.0f32, f32::max)
}

#[test]
fn the_weight_of_a_skin_scales_the_stroke_inside_its_limits_and_one_is_the_usual_stroke() {
    let w = |weight: f32| {
        let mut c = ListCanvas::new(200.0, 200.0);
        c.icon_weighted("chat", Rect::new(0.0, 0.0, 100.0, 100.0), INK, weight);
        max_stroke(&c.finish())
    };
    assert!((w(1.0) - 7.5).abs() < 0.01);
    assert!((w(2.0) - 15.0).abs() < 0.01);
    assert!((w(0.5) - 3.75).abs() < 0.01);
    assert!((w(9.0) - 15.0).abs() < 0.01, "too heavy is held at two");
    assert!((w(0.0) - 3.75).abs() < 0.01, "too light is held at a half");
    assert!((w(f32::NAN) - 7.5).abs() < 0.01, "not a number is the usual stroke");
    let mut c = ListCanvas::new(200.0, 200.0);
    c.icon_weighted("chat", Rect::new(0.0, 0.0, 10.0, 10.0), INK, 0.5);
    assert!(paths(&c.finish()).iter().filter_map(|p| p.1).all(|s| s.1 >= 1.5), "a small light icon keeps a visible stroke");
}

#[test]
fn an_icon_button_and_an_empty_state_draw_with_the_stroke_of_the_skin_at_three_sizes() {
    use crate::size::Metrics;
    use crate::skin::Skin;
    let th = crate::look::Look::default().theme;
    for (w, h) in [(360.0, 740.0), (800.0, 480.0), (1280.0, 720.0)] {
        let with = |weight: f32, f: &dyn Fn(&mut ListCanvas, &Metrics)| {
            let mut skin = Skin::default();
            skin.icon_weight = weight;
            let m = Metrics::new(w, h, 1.0, 1.0, false).with_skin(skin);
            let mut c = ListCanvas::new(w, h);
            f(&mut c, &m);
            max_stroke(&c.finish())
        };
        let button = |c: &mut ListCanvas, m: &Metrics| {
            icon_button(c, &th, m, Rect::new(10.0, 10.0, 48.0, 48.0), "chat", "Chat", 1);
        };
        let empty = |c: &mut ListCanvas, m: &Metrics| {
            crate::cards::empty_state_icon(c, &th, m, Rect::new(0.0, 0.0, w, h), "search", "Nothing", "Try again", None);
        };
        for f in [&button as &dyn Fn(&mut ListCanvas, &Metrics), &empty] {
            assert!(with(2.0, f) > with(1.0, f) * 1.5, "{w}x{h}: heavier");
            assert!(with(0.5, f) <= with(1.0, f), "{w}x{h}: lighter or held at the thinnest visible stroke");
        }
    }
}

/// Lane stocksnews: the newspaper glyph of the News icon, in the style of the others (line drawing in a unit box, a filled block), inks pixels at
/// 24 and 48 and is not the same picture as the chat or the clipboard icon.
#[test]
fn the_newspaper_glyph_is_a_line_drawing_in_the_unit_box_and_differs_from_its_neighbours() {
    assert!(NAMES.contains(&"newspaper"));
    let list = shapes("newspaper").expect("shapes");
    assert!(list.len() >= 4 && list.iter().any(|s| s.fill) && list.iter().any(|s| !s.fill));
    for sh in &list {
        for (x, y) in points(sh) {
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y), "inside the unit box: {x},{y}");
        }
    }
    for side in [24u32, 48] {
        let a = inked("newspaper", side);
        let n = a.iter().filter(|b| **b).count();
        assert!(n > (side * side / 25) as usize && n < (side * side / 2) as usize, "{side}: {n} pixels");
        assert_ne!(a, inked("chat", side));
        assert_ne!(a, inked("clipboard", side));
    }
}
