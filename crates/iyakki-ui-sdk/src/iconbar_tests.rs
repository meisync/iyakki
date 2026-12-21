//! Lane voiceicons (owner, 2026-12-16): buttons with an icon, icon-only buttons and switches in a `button_flow`. The names of the controls stay the
//! screen-reader names; no label is cut or overlapped at any size; a switch shows its state with a switch, not with the words ": on" and ": off".

use crate::canvas::{Hit, Role};
use crate::geom::Rect;
use crate::icons::NAMES;
use crate::list::{DisplayList, Op};
use crate::widgetcheck_tests::*;
use crate::widgets::{self, ButtonSpec};

const NEW_ICONS: [&str; 12] = ["record", "stop", "copy", "trash", "undo", "translate", "send", "play", "pause", "shorten", "formal", "chevron-left"];

fn paths(d: &DisplayList) -> usize {
    d.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
}

fn flow(scale: f32, w: f32, specs: &[ButtonSpec]) -> DisplayList {
    record(w, 600.0, false, scale, &mut |c, th, m, r| {
        widgets::button_flow(c, th, m, Rect::new(0.0, 0.0, r.w, 0.0), specs);
    })
}

#[test]
fn the_icons_for_the_voice_toolbars_exist_and_draw() {
    for n in NEW_ICONS {
        assert!(NAMES.contains(&n), "{n} is not in NAMES");
        let d = record(100.0, 100.0, false, 1.0, &mut |c, th, _m, _r| {
            c.icon(n, Rect::new(10.0, 10.0, 40.0, 40.0), th.text);
        });
        assert!(paths(&d) > 0, "{n} drew nothing");
    }
}

#[test]
fn a_button_with_an_icon_draws_the_icon_and_the_label_and_keeps_its_name() {
    let d = flow(1.0, 800.0, &[ButtonSpec { icon: Some("record"), ..ButtonSpec::new("Record", 1, true) }]);
    assert!(paths(&d) > 0, "the icon is drawn");
    assert!(d.texts().contains(&"Record"), "the label is drawn: {:?}", d.texts());
    assert_eq!(hit_named(&d, "Record").1.role, Role::Button);
}

#[test]
fn a_compact_button_is_the_icon_alone_square_and_named_for_the_screen_reader() {
    let d = flow(1.0, 800.0, &[ButtonSpec { icon: Some("trash"), compact: true, ..ButtonSpec::new("Clear", 2, false) }]);
    assert!(paths(&d) > 0);
    assert!(!d.texts().contains(&"Clear"), "no words drawn: {:?}", d.texts());
    let (r, h) = hit_named(&d, "Clear");
    assert_eq!(h.action, 2);
    assert!((r.w - r.h).abs() < 0.5, "square: {r:?}");
}

#[test]
fn a_switch_shows_its_state_without_the_words_on_and_off_and_keeps_the_older_name() {
    for on in [false, true] {
        let name = if on { "Keep listening: on" } else { "Keep listening: off" };
        let d = flow(1.0, 800.0, &[ButtonSpec { toggle: Some(on), name: Some(name), ..ButtonSpec::new("Keep listening", 3, false) }]);
        assert!(d.texts().contains(&"Keep listening"), "{:?}", d.texts());
        assert!(!d.texts().iter().any(|t| t.contains(": on") || t.contains(": off")), "{:?}", d.texts());
        let h: Hit = hit_named(&d, name).1;
        assert_eq!(h.state & Hit::CHECKED != 0, on);
    }
    let off = flow(1.0, 800.0, &[ButtonSpec { toggle: Some(false), ..ButtonSpec::new("Keep listening", 3, false) }]);
    let on = flow(1.0, 800.0, &[ButtonSpec { toggle: Some(true), ..ButtonSpec::new("Keep listening", 3, false) }]);
    assert_ne!(format!("{:?}", off.ops), format!("{:?}", on.ops), "the picture differs between on and off");
}

#[test]
fn a_flow_of_icon_buttons_never_cuts_or_overlaps_a_label_at_any_size() {
    let labels = ["Record", "Cancel recording", "Microphone", "Copy and clear", "Translate to English", "Say an instruction"];
    for (w, _h, _t) in SIZES {
        for scale in SCALES {
            let specs: Vec<ButtonSpec> = labels.iter().enumerate().map(|(i, l)| ButtonSpec { icon: Some("mic"), compact: i % 2 == 1, ..ButtonSpec::new(l, i as u32 + 1, false) }).chain([ButtonSpec { toggle: Some(true), ..ButtonSpec::new("Correct my wording", 9, false) }]).collect();
            let d = flow(scale, w, &specs);
            let hs = hits(&d);
            for (r, h) in &hs {
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{} leaves the row at {w} x{scale}: {r:?}", h.name);
            }
            for (i, (a, ha)) in hs.iter().enumerate() {
                for (b, hb) in hs.iter().skip(i + 1) {
                    let inter = a.x < b.right() - 0.5 && b.x < a.right() - 0.5 && a.y < b.bottom() - 0.5 && b.y < a.bottom() - 0.5;
                    assert!(!inter, "{} and {} overlap at {w} x{scale}", ha.name, hb.name);
                }
            }
            // every drawn label is whole (the fitting never added an ellipsis)
            for t in d.texts() {
                assert!(!t.contains('…'), "`{t}` is cut at {w} x{scale}");
            }
        }
    }
}

#[test]
fn a_switch_too_wide_for_its_row_keeps_every_word_on_more_lines_in_a_taller_row() {
    let d = flow(3.0, 320.0, &[ButtonSpec { toggle: Some(true), name: Some("Correct my wording: on"), ..ButtonSpec::new("Correct my wording", 9, false) }]);
    let said = d.texts().join(" ");
    assert_eq!(said, "Correct my wording".split(' ').filter(|w| said.contains(w)).collect::<Vec<_>>().join(" "), "{said}");
    for w in ["Correct", "my", "wording"] {
        assert!(d.texts().iter().any(|t| t.contains(w)), "{w} is missing: {:?}", d.texts());
    }
    assert!(d.texts().len() >= 2, "more than one line: {:?}", d.texts());
    let (r, _) = hit_named(&d, "Correct my wording: on");
    assert!(r.h > metrics(320.0, 600.0, false, 3.0).control_h() + 1.0, "taller than a one-line row: {r:?}");
    assert!(r.right() <= 320.5);
}
