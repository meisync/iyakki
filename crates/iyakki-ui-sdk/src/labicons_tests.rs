//! Lane labcam (owner, 2026-12-16; KI-25100): the icons the Lab toolbar needs (a picture, an eye, a film, a screen, two pictures side by side) and
//! the icons on the tabs of a [`TabStrip`]. Written before the code (TDD-RULE). The names of the tabs stay the names of their hit regions.

use crate::canvas::Role;
use crate::geom::Rect;
use crate::icons::NAMES;
use crate::list::{DisplayList, Op};
use crate::tabs::TabStrip;
use crate::widgetcheck_tests::*;

const LAB_ICONS: [&str; 5] = ["picture", "eye", "video", "screen", "compare"];

fn paths(d: &DisplayList) -> usize {
    d.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
}

/// The paths the three tab icons draw (an icon is a few shapes).
fn icon_paths() -> usize {
    ["picture", "eye", "video"].iter().map(|n| crate::icons::shapes(n).expect("an icon").len()).sum()
}

fn strip(w: f32, scale: f32, icons: bool) -> DisplayList {
    let mut t = TabStrip::tabs(100, &["Picture", "Vision", "Video"]);
    if icons {
        t = t.with_icons(&["picture", "eye", "video"]);
    }
    record(w, 400.0, false, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

#[test]
fn the_icons_for_the_lab_exist_and_draw() {
    for n in LAB_ICONS {
        assert!(NAMES.contains(&n), "{n} is not in NAMES");
        let d = record(100.0, 100.0, false, 1.0, &mut |c, th, _m, _r| {
            c.icon(n, Rect::new(10.0, 10.0, 40.0, 40.0), th.text);
        });
        assert!(paths(&d) > 0, "{n} drew nothing");
    }
}

#[test]
fn tabs_with_icons_draw_a_picture_each_and_keep_their_names() {
    let plain = strip(800.0, 1.0, false);
    let with = strip(800.0, 1.0, true);
    assert_eq!(paths(&with), paths(&plain) + icon_paths(), "one picture per tab");
    for n in ["Picture", "Vision", "Video"] {
        let (_, h) = hit_named(&with, n);
        assert_eq!(h.role, Role::Tab);
        assert!(with.texts().contains(&n), "{n} is drawn: {:?}", with.texts());
    }
}

#[test]
fn tabs_with_icons_fit_every_width_and_text_size_and_fall_back_to_the_icon_alone() {
    for (w, _h, _t) in SIZES {
        for scale in [1.0f32, 2.0, 3.0] {
            let d = strip(w, scale, true);
            let hs = hits(&d);
            assert_eq!(hs.len(), 3);
            for (r, h) in &hs {
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{} leaves the strip at {w} x{scale}: {r:?}", h.name);
            }
            for (i, (a, ha)) in hs.iter().enumerate() {
                for (b, hb) in hs.iter().skip(i + 1) {
                    let inter = a.x < b.right() - 0.5 && b.x < a.right() - 0.5 && a.y < b.bottom() - 0.5 && b.y < a.bottom() - 0.5;
                    assert!(!inter, "{} and {} overlap at {w} x{scale}", ha.name, hb.name);
                }
            }
            // never a cut word: a label is drawn whole or not at all
            for t in d.texts() {
                assert!(!t.contains('…'), "`{t}` is cut at {w} x{scale}");
            }
            assert_eq!(paths(&d), icon_paths(), "an icon on every tab at {w} x{scale}");
        }
    }
}
