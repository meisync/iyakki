//! F-SDK-7908 (lane S3, 2026-12-03): a drag held past the edge of the open job log (or of the record) scrolls it, and the selection runs on with the lines that come
//! into view; the copy has every line that passed through. Written before the code. To remove: delete this file, its `mod` line, `edge_scroll` and the three
//! lines in `view_runs`, `draw_log` and `event` that call it, and `SelectableText::begin_window`/`edge`/`follow_edge` in the SDK.

use iyakki_ui_sdk::event::Mods;
use iyakki_ui_sdk::runlog::MemRunLog;

use super::*;

/// The numbers of the lines of the log that are on screen now.
fn shown_numbers(l: &DisplayList) -> Vec<u32> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { text.trim().parse::<u32>().ok() } else { None }).collect()
}

fn position_of(l: &DisplayList, n: u32) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Text { x, y, size, text, .. } = o { (text.trim() == n.to_string()).then_some((*x, *y + *size / 2.0)) } else { None }).unwrap_or_else(|| panic!("no line {n}"))
}

fn long_log() -> (MemRunLog, Host<RunLogApp>) {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![running("j1", "noisy")]);
    mem.set_job_log(&(1..=300).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"));
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    tap(&mut h, "Log");
    (mem, h)
}

#[test]
fn a_drag_held_above_the_open_log_scrolls_it_to_older_lines_and_the_copy_has_every_line_that_passed() {
    let (mem, mut h) = long_log();
    let l = h.record();
    let shown = shown_numbers(&l);
    let (first, last) = (*shown.iter().min().expect("lines are shown"), *shown.iter().max().unwrap());
    assert_eq!(last, 300, "it starts at the end");
    let (x, y) = position_of(&l, last - 3);
    h.mouse(x + 1.0, y, Phase::Down, 0);
    h.mouse(x + 10.0, y - 4.0, Phase::Move, 30);
    // far above the log: held there
    h.mouse(x + 10.0, 2.0, Phase::Move, 60);
    let scroll0 = h.app.log_scroll();
    for _ in 0..40 {
        h.event(&UiEvent::Tick);
        h.record();
    }
    assert!(h.app.log_scroll() > scroll0 + 5, "the log scrolled to older lines while the drag was held: {} -> {}", scroll0, h.app.log_scroll());
    assert!(!h.app.log_following(), "no longer following the end");
    h.mouse(x + 10.0, 2.0, Phase::Up, 90);
    h.record();
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    let copied = mem.clipboard().expect("Ctrl+C copied the selection");
    let nums: Vec<u32> = copied.lines().filter_map(|t| t.trim().parse().ok()).collect();
    assert!(nums.iter().any(|n| *n < first), "a line that was above the window is in the copy: first on screen was {first}, the copy has {:?}..{:?}", nums.first(), nums.last());
    assert!(nums.windows(2).all(|w| w[1] == w[0] + 1), "no line twice, none missing: {nums:?}");
    assert!(nums.contains(&(last - 4)) && nums.len() > 6, "the lines from just above where the drag began up to the edge: {nums:?}");
}

#[test]
fn a_drag_inside_the_window_scrolls_nothing_and_a_drag_held_below_the_end_stays_at_the_end() {
    let (_mem, mut h) = long_log();
    let l = h.record();
    let shown = shown_numbers(&l);
    let mid = shown[shown.len() / 2];
    let (x, y) = position_of(&l, mid);
    h.mouse(x + 1.0, y, Phase::Down, 0);
    h.mouse(x + 10.0, y + 2.0, Phase::Move, 30);
    for _ in 0..20 {
        h.event(&UiEvent::Tick);
        h.record();
    }
    assert_eq!(h.app.log_scroll(), 0, "a drag that stays in the window scrolls nothing");
    // below the end of the log: nothing newer to show, the log stays at its end
    h.mouse(x + 10.0, 715.0, Phase::Move, 60);
    for _ in 0..20 {
        h.event(&UiEvent::Tick);
        h.record();
    }
    assert!(h.app.log_following() && h.app.log_scroll() == 0, "already at the end");
    h.mouse(x + 10.0, 715.0, Phase::Up, 90);
}
