//! F-SDK-2107 (added 2026-12-02, lane A2): the board's time axis and its tooltips are in the time zone the port gives (a fixed offset in minutes), UTC when it gives none.
//! To remove the feature: delete this file, its `mod` line in lib.rs, `DashPort::zone_offset_min` and the code marked F-SDK-2107. Written first and seen to fail
//! before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::list::{DisplayList, Op};

use super::edit_tests::host;

/// The `HH:MM` texts drawn (the time axis labels), in the order they are drawn.
fn clocks(l: &DisplayList) -> Vec<String> {
    l.texts().into_iter().filter(|t| t.len() == 5 && t.as_bytes()[2] == b':' && t.chars().filter(|c| c.is_ascii_digit()).count() == 4).map(|t| t.to_string()).collect()
}

/// A label moved by `min` minutes, the way the axis must move it.
fn shift(label: &str, min: i32) -> String {
    let (h, m): (i32, i32) = (label[..2].parse().unwrap(), label[3..].parse().unwrap());
    let t = (h * 60 + m + min).rem_euclid(24 * 60);
    format!("{:02}:{:02}", t / 60, t % 60)
}

fn open(mem: &MemDash) -> iyakki_ui_sdk::host::Host<super::DashApp> {
    let mut h = host(mem);
    h.app.open("this-computer");
    h
}

#[test]
fn the_time_axis_is_in_utc_when_the_port_gives_no_zone_and_in_the_zone_it_gives_otherwise() {
    let plain = MemDash::demo();
    let utc = clocks(&open(&plain).record());
    assert!(utc.len() >= 3, "a line chart has three labels on its axis: {utc:?}");
    for min in [120, -300, 330] {
        let mem = MemDash::demo();
        mem.set_zone(min);
        let local = clocks(&open(&mem).record());
        let want: Vec<String> = utc.iter().map(|l| shift(l, min)).collect();
        assert_eq!(local, want, "offset {min}");
    }
}

#[test]
fn the_tooltip_of_a_card_names_the_time_in_the_same_zone() {
    let tip_of = |mem: &MemDash| {
        let mut h = open(mem);
        let l = h.record();
        let card = l.a11y().iter().find(|n| n.name.starts_with("Panel ")).map(|n| n.name.clone()).expect("a card");
        let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == card).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap();
        h.mouse(x, y, Phase::Move, 10);
        h.record().ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name == "Value under the pointer").then(|| hit.value.clone()) } else { None }).unwrap_or_default()
    };
    let utc = tip_of(&MemDash::demo());
    let mem = MemDash::demo();
    mem.set_zone(90);
    let local = tip_of(&mem);
    assert!(utc.len() > 5 && local.len() > 5, "{utc} / {local}");
    assert_eq!(shift(&utc[..5], 90), local[..5], "{utc} against {local}");
    assert_eq!(&utc[5..], &local[5..], "only the time moved");
}
