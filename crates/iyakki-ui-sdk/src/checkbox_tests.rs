//! Lane CT1 (owner, on the Lenovo, 2026-12-03): the checkbox widget `widgets::check`. On/off switches are drawn as a box with a mark and their label, and the
//! whole thing is ONE hit target of the given action, with the checked state read by a screen reader. Tests: one target with its name and state, a finger-sized
//! target inside the pane at every size and text size, a disabled one, the mark only when checked, and the Material skin.
//! HOW TO REMOVE: delete this file and its `mod` line in `lib.rs`, and `check`/`check_with`/`CheckSpec` in `widgets.rs`.

use crate::canvas::Hit;
use crate::geom::Rect;
use crate::list::ListCanvas;
use crate::look::Look;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::tokens::Tokens;
use crate::widgetcheck_tests::{hit_named, hits, metrics, record, SCALES, SIZES};
use crate::list::Op;
use crate::widgets::{check_width, check_with, CheckSpec};

#[test]
fn a_check_is_one_target_named_by_its_label_that_says_whether_it_is_checked() {
    let on = record(800.0, 480.0, false, 1.0, &mut |c, th, m, _r| {
        check_with(c, th, m, Rect::new(10.0, 10.0, 200.0, 48.0), &CheckSpec::new("Read aloud", 42, true));
    });
    let hs = hits(&on);
    assert_eq!(hs.len(), 1, "the box is not a second target: {:?}", hs.iter().map(|(_, h)| h.name.clone()).collect::<Vec<_>>());
    let (_, h) = &hs[0];
    assert_eq!((h.action, h.name.as_str()), (42, "Read aloud"));
    assert!(h.state & Hit::CHECKED != 0, "a checked switch says so");
    let off = record(800.0, 480.0, false, 1.0, &mut |c, th, m, _r| {
        check_with(c, th, m, Rect::new(10.0, 10.0, 200.0, 48.0), &CheckSpec::new("Read aloud", 42, false));
    });
    assert!(hit_named(&off, "Read aloud").1.state & Hit::CHECKED == 0, "an unchecked switch does not");
    assert!(on.ops.len() > off.ops.len(), "the mark is drawn only when checked");
}

#[test]
fn a_check_is_a_finger_sized_target_inside_the_pane_at_every_size_and_text_size() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = record(w, h, touch, scale, &mut |c, th, m, r| {
                check_with(c, th, m, Rect::new(r.x, r.y, r.w, m.control_h()), &CheckSpec::new("My documents", 7, false));
            });
            let (r, _) = hit_named(&d, "My documents");
            let m = metrics(w, h, touch, scale);
            assert!(r.h + 0.5 >= m.min_target() && r.w + 0.5 >= m.min_target(), "{}x{} at {w}x{h} x{scale}: {r:?}", r.w, r.h);
            assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "leaves the pane at {w}x{h} x{scale}: {r:?}");
        }
    }
}

#[test]
fn a_disabled_check_says_so_and_still_names_itself() {
    let d = record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
        check_with(c, th, m, r, &CheckSpec { enabled: false, ..CheckSpec::new("Agent", 9, true) });
    });
    let (_, h) = hit_named(&d, "Agent");
    assert!(h.state & Hit::DISABLED != 0, "a disabled switch is marked disabled");
    assert_eq!(h.action, 9);
}

#[test]
fn a_check_follows_the_material_skin_and_is_still_a_target() {
    let look: Look = crate::skins::shipped().into_iter().find(|(k, _)| k == "material-green").expect("material-green is shipped").1.unwrap_or_else(|p| panic!("{p:?}")).look;
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, true).with_tokens(Tokens::of(&look)).with_skin(Skin::of(&look));
    let th = look.theme.clone();
    let mut c = ListCanvas::new(800.0, 480.0);
    check_with(&mut c, &th, &m, Rect::new(10.0, 10.0, 200.0, m.control_h()), &CheckSpec::new("Compress", 3, true));
    let d = c.finish();
    let (r, h) = hit_named(&d, "Compress");
    assert!(h.state & Hit::CHECKED != 0 && r.h + 0.5 >= m.min_target(), "{r:?}");
}

// Seen on the real Lenovo (2560x1600): the Chat header showed "My docume…", "Read alo…", "Compre…" although the screen was wide: a checkbox given the width
// `check_width` reports still cut its label with an ellipsis. The width the widget asks for must be enough for the whole label at every text size.
#[test]
fn a_check_given_the_width_it_asks_for_draws_its_whole_label_at_every_text_size() {
    for scale in SCALES {
        for label in ["My documents", "Read aloud", "Agent", "Compress", "Dictate", "Jobs", "Chats"] {
            let mut asked = 0.0f32;
            let d = record(1200.0, 480.0, false, scale, &mut |c, th, m, _r| {
                asked = check_width(c, m, label);
                check_with(c, th, m, Rect::new(10.0, 10.0, asked, m.control_h()), &CheckSpec::new(label, 7, false));
            });
            let shown: Vec<String> = d.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect();
            assert!(shown.iter().any(|t| t == label), "x{scale}: `{label}` was cut: {shown:?} (asked {asked})");
        }
    }
}

// On the real Lenovo the labels were still cut although the widget asked for exactly the measured width: the measure made while the row is laid out
// is narrower than the glyphs the screen draws (about a fifth), and the screen cuts what does not fit. The width a check asks for carries that slack.
#[test]
fn a_check_asks_for_a_fifth_more_than_the_measured_label_so_the_screen_never_cuts_it() {
    let d = record(1200.0, 480.0, false, 1.0, &mut |c, th, m, _r| {
        let label = "My documents";
        let measured = c.measure(m.size(crate::size::TypeRole::Label), label, crate::canvas::TextStyle::Regular);
        let side = (m.size(crate::size::TypeRole::Label) * 1.25).max(m.line(crate::tokens::Line::Normal));
        let asked = check_width(c, m, label);
        let fixed = side + m.gap(crate::tokens::Space::Xs) + 2.0 * m.gap(crate::tokens::Space::Xxs);
        assert!(asked - fixed >= measured * 1.19, "asked {asked}, the label measures {measured}");
        check_with(c, th, m, Rect::new(0.0, 0.0, asked, m.control_h()), &CheckSpec::new(label, 1, false));
    });
    let _ = d;
}
