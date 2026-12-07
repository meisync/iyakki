//! F-SDK-327: the spinner, the sliding bar and the pace of frames are functions of the host's clock; nothing moves when the skin or the theme says so.

use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::{Look, Motion};
use crate::motion::*;
use crate::size::Metrics;

fn look(reduced: bool) -> Look {
    let mut l = Look::default();
    if reduced {
        l.motion = Motion::Reduced;
    }
    l
}

fn metrics(l: &Look) -> Metrics {
    Metrics::new(400.0, 300.0, 1.0, 1.0, false).with_tokens(crate::tokens::Tokens::of(l))
}

fn spin(l: &Look, now: u64, turning: bool) -> DisplayList {
    let m = metrics(l);
    let mut c = ListCanvas::new(400.0, 300.0);
    spinner(&mut c, &l.theme, &m, (100.0, 100.0), 12.0, now, turning, l.theme.cyan);
    c.finish()
}

fn bar(l: &Look, now: u64, moving: bool) -> DisplayList {
    let m = metrics(l);
    let mut c = ListCanvas::new(400.0, 300.0);
    sliding_bar(&mut c, &l.theme, &m, Rect::new(10.0, 10.0, 200.0, 8.0), now, moving, l.theme.cyan);
    c.finish()
}

#[test]
fn the_spinner_turns_with_the_hosts_clock_and_a_quiet_one_stands_still() {
    let l = look(false);
    let (a, b, a_again) = (spin(&l, 0, true), spin(&l, 450, true), spin(&l, 0, true));
    assert_ne!(a.ops, b.ops, "a quarter of a turn later it is drawn somewhere else");
    assert_eq!(a.ops, a_again.ops, "the same clock, the same picture");
    // one whole turn (1.8 s) is back where it began
    let turn = spin(&l, 1800, true);
    assert_eq!(a.ops.len(), turn.ops.len());
    // quiet: the same arc whatever the clock says
    assert_eq!(spin(&l, 0, false).ops, spin(&l, 777, false).ops);
    // the arc fades: the pieces get more opaque towards its head
    let alphas: Vec<u8> = a.ops.iter().filter_map(|o| if let Op::Line(_, _, c) = o { Some(c[3]) } else { None }).collect();
    assert!(alphas.len() >= 5 && alphas.windows(2).all(|w| w[0] <= w[1]), "{alphas:?}");
}

#[test]
fn reduced_motion_and_the_high_contrast_theme_draw_the_spinner_and_the_bar_still() {
    let calm = look(true);
    assert_eq!(spin(&calm, 0, true).ops, spin(&calm, 900, true).ops);
    assert_eq!(bar(&calm, 0, true).ops, bar(&calm, 500, true).ops);
    let mut hc = look(false);
    hc.theme = *iyakki_uikit::theme::ThemeId::HighContrast.theme();
    assert_eq!(spin(&hc, 0, true).ops, spin(&hc, 900, true).ops);
    assert!(!moves(&hc.theme, &metrics(&hc)) && !moves(&calm.theme, &metrics(&calm)) && moves(&look(false).theme, &metrics(&look(false))));
}

#[test]
fn the_sliding_segment_enters_crosses_and_leaves_and_a_waiting_bar_keeps_a_short_still_one() {
    let track = Rect::new(10.0, 10.0, 200.0, 8.0);
    let at = |t: u64| slide(track, t, true);
    assert!(at(0).right() <= track.x + 0.01, "it starts outside, at the left");
    assert!(at(800).x > track.x && at(800).right() < track.right() + 61.0, "half way it is on the bar");
    assert!(at(1599).x >= track.right() - 70.0, "it ends at the right");
    assert_eq!(at(0), at(1600), "then starts again");
    assert!((at(0).w - 60.0).abs() < 0.01 && (at(800).w - 60.0).abs() < 0.01, "its width is a share of the bar");
    let still = slide(track, 800, false);
    assert_eq!((still.x, still.w), (track.x, 24.0), "a waiting bar: a short segment at the left, whatever the clock");
    // drawn: the segment is clipped to the track and there is one track
    let l = look(false);
    let d = bar(&l, 800, true);
    assert!(d.ops.iter().any(|o| matches!(o, Op::PushClip(..))), "{:?}", d.ops);
    assert_ne!(bar(&l, 0, true).ops, bar(&l, 800, true).ops);
    assert_eq!(bar(&l, 0, false).ops, bar(&l, 800, false).ops);
}

#[test]
fn the_pacer_asks_ten_times_a_second_while_active_and_never_while_idle() {
    let mut p = Pacer::new();
    assert!(!p.due(0, false) && !p.due(5000, false), "idle: never");
    assert!(p.due(1000, true), "the first frame is at once");
    assert!(!p.due(1050, true) && !p.due(1099, true));
    assert!(p.due(1100, true), "a tenth of a second later");
    assert!(!p.due(1100, true), "once for each frame");
    let frames = (1100..2100).filter(|&t| p.due(t, true)).count();
    assert!((9..=10).contains(&frames), "ten a second, not thirty: {frames}");
    // going idle and active again starts over at once
    assert!(!p.due(2200, false));
    assert!(p.due(2210, true));
    assert_eq!(FRAME_MS, 100);
}
