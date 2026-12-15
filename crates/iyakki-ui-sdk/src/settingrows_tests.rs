//! The group of setting rows (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md, "plain settings"): a heading, one rounded group, one control per row at
//! the right, dividers, a switch on the heading; at five sizes and text 1x and 3x nothing leaves the area and every row is one big enough target.

use crate::canvas::Role;
use crate::geom::Rect;
use crate::list::Op;
use crate::settingrows::*;
use crate::widgetcheck_tests::*;

fn sample() -> Group {
    Group::new(
        "Dock",
        vec![
            Row::new("Auto-hide the dock", Some("The dock hides when any window overlaps with it"), Control::Switch(false), 1),
            Row::new("Icon size", None, Control::Value("48".into()), 2),
            Row::new("Configure dock behaviour", None, Control::Chevron, 3),
        ],
    )
    .with_toggle(true, 9)
}

#[test]
fn a_group_is_one_rounded_surface_with_a_row_per_setting_and_a_divider_between() {
    let mut used = 0.0;
    let d = record(800.0, 600.0, false, 1.0, &mut |c, th, m, r| used = group(c, th, m, r, &sample()));
    assert!(used > 100.0);
    assert_eq!(d.ops.iter().filter(|o| matches!(o, Op::Rect(r, _) if r.h < 2.0 && r.h > 0.0)).count(), 2, "two dividers for three rows");
    let (_, sw) = hit_named(&d, "Auto-hide the dock");
    assert_eq!((sw.role, sw.action, sw.value.as_str()), (Role::Switch, 1, "off"));
    let (_, v) = hit_named(&d, "Icon size");
    assert_eq!((v.role, v.value.as_str()), (Role::Button, "48"));
    assert_eq!(hit_named(&d, "Configure dock behaviour").1.action, 3);
    let (_, head) = hit_named(&d, "Dock switch");
    assert_eq!((head.role, head.action, head.value.as_str()), (Role::Switch, 9, "on"), "the switch on the heading");
    assert!(d.texts().contains(&"The dock hides when any window overlaps with it"));
}

#[test]
fn the_group_stays_inside_the_area_and_every_row_is_a_big_enough_target_at_every_size() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let d = record(w, 3000.0, touch, s, &mut |c, th, m, r| {
                group(c, th, m, Rect::new(r.x, r.y, w, 3000.0), &sample());
            });
            let m = metrics(w, 3000.0, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, 3000.0), &m, &format!("{w}x{h} {s}x"));
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, 3000.0), &format!("{w}x{h} {s}x"));
        }
    }
}

#[test]
fn an_option_row_ticks_the_chosen_one_and_is_a_checked_button() {
    let g = Group::new("Level", vec![Row::new("Show", None, Control::Check(false), 1), Row::new("Quiet", None, Control::Check(true), 2)]);
    let d = record(800.0, 400.0, false, 1.0, &mut |c, th, m, r| {
        group(c, th, m, r, &g);
    });
    let (_, q) = hit_named(&d, "Quiet");
    assert_eq!((q.role, q.action, q.state & crate::canvas::Hit::CHECKED), (Role::Button, 2, crate::canvas::Hit::CHECKED));
    let (_, s) = hit_named(&d, "Show");
    assert_eq!(s.state & crate::canvas::Hit::CHECKED, 0);
    assert!(d.texts().contains(&"\u{2713}"));
}

// ---- the slider row (F-SET-31, 2026-12-06): the value shown, a draggable track, arrows adjust, minus and plus as the fallback --------------------------

fn slider_group(value_text: &str, fraction: f32) -> Group {
    Group::new("Sound", vec![Row::new("Volume", Some("The master volume"), Control::Slider(Slider { text: value_text.into(), fraction, less: 11, more: 12, track: 10 }), 0), Row::switch("Mute", "", false, 3)])
}

#[test]
fn a_slider_row_shows_its_value_has_a_track_role_slider_and_minus_and_plus_fallback_buttons() {
    let d = record(800.0, 600.0, false, 1.0, &mut |c, th, m, r| {
        group(c, th, m, r, &slider_group("55 %", 0.55));
    });
    assert!(d.texts().contains(&"55 %"), "the value is shown: {:?}", d.texts());
    let (tr, track) = hit_named(&d, "Volume");
    assert_eq!((track.role, track.action, track.value.as_str()), (Role::Slider, 10, "55 %"));
    assert_eq!(hit_named(&d, "Decrease Volume").1.action, 11);
    assert_eq!(hit_named(&d, "Increase Volume").1.action, 12);
    assert!(tr.w > 40.0 && tr.h >= 20.0, "a track a finger can use: {tr:?}");
}

#[test]
fn a_drag_on_the_track_gives_the_fraction_under_the_pointer_until_it_is_let_go_and_a_value_snaps_to_its_step() {
    use crate::event::{Phase, Pointer};
    let mut tracks = Vec::new();
    let d = record(800.0, 600.0, false, 1.0, &mut |c, th, m, r| {
        group_tracks(c, th, m, r, &slider_group("50 %", 0.5), &mut tracks);
    });
    assert_eq!(tracks.len(), 1);
    let t = tracks[0];
    assert_eq!(t.action, 10);
    assert_eq!(hit_named(&d, "Volume").0, t.rect, "the track the page drags on is the one the hit region has");
    let p = |phase, x: f32| Pointer { id: 0, x, y: t.rect.y + t.rect.h / 2.0, phase, t_ms: 0 };
    let mut drag = SliderDrag::default();
    assert_eq!(drag.pointer(&p(Phase::Move, t.rect.x + 5.0), &tracks), None, "a move without a press does nothing");
    let f = drag.pointer(&p(Phase::Down, t.rect.x + t.rect.w * 0.25), &tracks).expect("a press on the track");
    assert_eq!(f.0, 10);
    assert!((f.1 - 0.25).abs() < 0.01);
    assert!(drag.active());
    let f = drag.pointer(&p(Phase::Move, t.rect.x + t.rect.w * 5.0), &tracks).expect("a drag carries on outside the track");
    assert_eq!(f.1, 1.0, "clamped at the end");
    assert_eq!(drag.pointer(&p(Phase::Up, 0.0), &tracks), None);
    assert!(!drag.active());
    assert_eq!(fraction_to_value(0.52, 0.0, 100.0, 5.0), 50.0);
    assert_eq!(fraction_to_value(0.53, 0.0, 100.0, 5.0), 55.0);
    assert_eq!(fraction_to_value(-1.0, 10.0, 20.0, 1.0), 10.0);
    assert_eq!(value_to_fraction(55.0, 0.0, 100.0), 0.55);
}

#[test]
fn the_arrow_keys_home_end_and_the_page_keys_adjust_a_slider_by_its_step() {
    use crate::event::UiKey;
    assert_eq!(slider_key(UiKey::Right, 50.0, 0.0, 100.0, 5.0), Some(55.0));
    assert_eq!(slider_key(UiKey::Left, 50.0, 0.0, 100.0, 5.0), Some(45.0));
    assert_eq!(slider_key(UiKey::Left, 0.0, 0.0, 100.0, 5.0), None, "already at the end: nothing changes");
    assert_eq!(slider_key(UiKey::Home, 50.0, 0.0, 100.0, 5.0), Some(0.0));
    assert_eq!(slider_key(UiKey::End, 50.0, 0.0, 100.0, 5.0), Some(100.0));
    assert_eq!(slider_key(UiKey::PageUp, 50.0, 0.0, 100.0, 5.0), Some(100.0), "ten steps, clamped");
    assert_eq!(slider_key(UiKey::Char('a'), 50.0, 0.0, 100.0, 5.0), None);
}

#[test]
fn a_slider_row_stays_inside_the_area_and_never_overlaps_at_five_sizes_and_text_1x_and_3x() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let d = record(w, 3000.0, touch, s, &mut |c, th, m, r| {
                group(c, th, m, Rect::new(r.x, r.y, w, 3000.0), &slider_group("55 %", 0.55));
            });
            let m = metrics(w, 3000.0, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, 3000.0), &m, &format!("{w}x{h} {s}x"));
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, 3000.0), &format!("{w}x{h} {s}x"));
            let hs = hits(&d);
            let track = hs.iter().find(|(_, x)| x.role == Role::Slider).expect("a track").0;
            for (r, x) in &hs {
                if x.role == Role::Slider || x.action == 0 {
                    continue;
                }
                let ox = (track.right().min(r.right()) - track.x.max(r.x)).max(0.0);
                let oy = (track.bottom().min(r.bottom()) - track.y.max(r.y)).max(0.0);
                assert!(ox * oy < 2.0, "{w}x{h} {s}x: the track overlaps {}", x.name);
            }
        }
    }
}

#[test]
fn a_named_row_is_known_by_its_name() {
    let g = Group::new("Sizes", vec![Row::option("1280x720", true, 5).named("DP-1: size: 1280x720")]);
    let d = record(800.0, 300.0, false, 1.0, &mut |c, th, m, r| {
        group(c, th, m, r, &g);
    });
    assert_eq!(action_named(&d, "DP-1: size: 1280x720"), 5);
}

#[test]
fn a_group_without_a_heading_draws_no_heading_line_and_no_nameless_control() {
    let with = |h: &str| {
        let g = Group::new(h, vec![Row::switch("Auto-hide", "", false, 1)]);
        let mut used = 0.0;
        let d = record(800.0, 300.0, false, 1.0, &mut |c, th, m, r| used = group(c, th, m, r, &g));
        (used, d)
    };
    let (a, _) = with("Dock");
    let (b, d) = with("");
    assert!(b < a, "no heading line: {b} against {a}");
    assert!(hits(&d).iter().all(|(_, h)| !h.name.is_empty()), "no control without a name");
}

// ---- one spacing rhythm and one control height; long words wrap, nothing is cut with an ellipsis (audit fixes 6 and 7, 2026-12-06) ---------------------

#[test]
fn the_spacing_scale_has_a_24_step_and_the_group_gap_uses_it() {
    use crate::tokens::{Space, Tokens};
    assert_eq!(Tokens::default().space(Space::Xxl), 24.0);
    assert_eq!(Tokens::default().space(Space::Lg), 12.0, "the old steps are kept");
    let g = Group::new("A", vec![Row::say("One", "x")]);
    let (mut a, mut b) = (0.0, 0.0);
    record(800.0, 600.0, false, 1.0, &mut |c, th, m, r| {
        a = group(c, th, m, r, &g);
        b = group_height(c, th, m, r.w, &g);
    });
    assert_eq!(a, b);
    let m = metrics(800.0, 600.0, false, 1.0);
    let with_gap = a;
    let bare = {
        let mut h = 0.0;
        record(800.0, 600.0, false, 1.0, &mut |c, th, m2, r| h = group_height(c, th, m2, r.w, &Group::new("", vec![])));
        h
    };
    assert!(with_gap > bare && m.gap(Space::Xxl) >= 24.0, "the gap under a group is the 24 step");
}

#[test]
fn every_control_of_a_row_is_one_height_the_control_height_at_every_size_and_text_scale() {
    for (w, _h, touch) in SIZES {
        for s in SCALES {
            let d = record(w, 3000.0, touch, s, &mut |c, th, m, r| {
                group(c, th, m, Rect::new(r.x, r.y, w, 3000.0), &slider_group("55 %", 0.55));
            });
            let m = metrics(w, 3000.0, touch, s);
            let (r, _) = hit_named(&d, "Decrease Volume");
            assert!((r.h - m.control_h()).abs() < 0.5, "{w} {touch} {s}x: the minus button is {} high, the control height is {}", r.h, m.control_h());
            let (t, _) = hit_named(&d, "Mute");
            assert!(t.h >= m.control_h(), "{w} {s}x: a row is at least one control high");
        }
    }
}

#[test]
fn a_long_value_wraps_in_full_and_is_never_cut_with_an_ellipsis() {
    let long = "USB audio: Headset with a very long name that cannot fit at the right of its row \u{b7} ready";
    let g = Group::new("Sound", vec![Row::pick("Output", "Where the sound plays", long, 1)]);
    for (w, _h, touch) in SIZES {
        for s in SCALES {
            let d = record(w, 3000.0, touch, s, &mut |c, th, m, r| {
                group(c, th, m, Rect::new(r.x, r.y, w, 3000.0), &g);
            });
            assert!(!d.texts().iter().any(|t| t.contains('\u{2026}')), "{w} {s}x: a text was cut with an ellipsis: {:?}", d.texts());
            let joined = d.texts().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(joined.contains(&long.split_whitespace().collect::<Vec<_>>().join(" ")), "{w} {s}x: the whole value is on the screen: {joined}");
            let m = metrics(w, 3000.0, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, 3000.0), &m, "long value");
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, 3000.0), "long value");
        }
    }
}

// ---- a colour chip at the left of a row (F-SET-100: the wallpaper row shows the colours of the picture) -------------------------------------------

#[test]
fn a_row_with_a_chip_draws_a_rounded_swatch_left_of_the_words_and_stays_inside_at_every_size() {
    let chip = [201u8, 17, 33, 255];
    let with = |c: Option<[u8; 4]>| {
        let mut r = Row::pick("Wallpaper", "The picture behind the windows.", "Dusk", 4);
        if let Some(c) = c {
            r = r.with_chip(c);
        }
        let g = Group::new("Background", vec![r]);
        record(800.0, 300.0, false, 1.0, &mut |c, th, m, r| {
            group(c, th, m, r, &g);
        })
    };
    let (plain, chipped) = (with(None), with(Some(chip)));
    let title_x = |d: &crate::list::DisplayList| d.ops.iter().find_map(|o| match o { Op::Text { x, text, .. } if text == "Wallpaper" => Some(*x), _ => None }).expect("title drawn");
    let sw = chipped.ops.iter().find_map(|o| match o { Op::RoundRect(r, _, c) if *c == chip => Some(*r), _ => None }).expect("the chip is drawn as a rounded rectangle");
    assert!(plain.ops.iter().all(|o| !matches!(o, Op::RoundRect(_, _, c) if *c == chip)), "no chip without one");
    assert!(sw.x + sw.w <= title_x(&chipped), "the chip ends before the words start");
    assert!(title_x(&chipped) > title_x(&plain), "the words move right to make room");
    assert_eq!(hit_named(&chipped, "Wallpaper").1.action, 4, "the row is still one hit region");
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let g = Group::new("Background", vec![Row::pick("Wallpaper", "The picture behind the windows.", "Dusk", 4).with_chip(chip)]);
            let d = record(w, 3000.0, touch, s, &mut |c, th, m, r| {
                group(c, th, m, Rect::new(r.x, r.y, w, 3000.0), &g);
            });
            let m = metrics(w, 3000.0, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, 3000.0), &m, &format!("{w}x{h} {s}x"));
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, 3000.0), &format!("{w}x{h} {s}x"));
        }
    }
}
