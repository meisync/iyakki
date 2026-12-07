//! F-SDK-9601 (lane A5, 2026-12-02): the run page draws the live picture of the browser session a run has open, beside the steps, while the run goes on. The port gives it as
//! the one picture of the reserved step `LIVE_STEP` (its label is the address the session is on); a finished run draws none and is not asked. Written first and seen to fail
//! before the code existed (TDD-RULE.md). To remove: delete this file, its `mod` line, the `live` field and the code marked F-SDK-9601 in lib.rs.

use std::sync::Arc;

use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::flows::{FlowsPort, MemFlows, StepPicture, LIVE_STEP};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;

use super::slice_tests::{calls_of, has_text, host, tap};
use super::FlowsApp;

fn frame(seq: u64, url: &str) -> StepPicture {
    StepPicture { label: url.into(), image: Image { format: ImageFormat::Rgba, width: 16, height: 9, seq, data: Arc::new(vec![(seq * 40) as u8; 16 * 9 * 4]) } }
}

fn images(h: &mut Host<FlowsApp>) -> usize {
    h.record().ops.iter().filter(|o| matches!(o, Op::Image(..))).count()
}

/// The demo account with run2 going on again (retried), its page open.
fn running_run(mem: &MemFlows) -> Host<FlowsApp> {
    let mut p = mem.clone();
    p.retry("run2", "b").unwrap();
    let mut h = host(mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "run2 · Morning report");
    h
}

#[test]
fn a_run_that_goes_on_draws_the_live_picture_of_its_browser_session_with_the_address_it_is_on() {
    let mem = MemFlows::demo();
    mem.set_pictures("run2", LIVE_STEP, vec![frame(1, "https://shop.example/cart")]);
    let mut h = running_run(&mem);
    let l = h.record();
    assert_eq!(images(&mut h), 1, "the live picture is drawn: {:?}", l.texts());
    assert!(has_text(&l, "Browser session \u{b7} live \u{b7} https://shop.example/cart"), "{:?}", l.texts());
    assert!(calls_of(&mem, "pictures").contains(&format!("run2 {LIVE_STEP}")), "{:?}", calls_of(&mem, "pictures"));
    // at a narrow size it shrinks to the page and stays inside it
    h.resize(360.0, 740.0);
    let ops = h.record().ops;
    for o in &ops {
        if let Op::Image(r, _) = o {
            assert!(r.x >= 0.0 && r.right() <= 360.0 && r.w > 0.0 && r.h > 0.0, "{r:?}");
        }
    }
}

#[test]
fn the_picture_is_asked_for_again_at_every_read_so_a_newer_frame_replaces_it() {
    let mem = MemFlows::demo();
    mem.set_pictures("run2", LIVE_STEP, vec![frame(1, "https://shop.example/cart")]);
    let mut h = running_run(&mem);
    let before = calls_of(&mem, "pictures").len();
    mem.set_pictures("run2", LIVE_STEP, vec![frame(2, "https://shop.example/pay")]);
    for n in 1..=3u64 {
        h.tick(n * 2500);
    }
    assert!(calls_of(&mem, "pictures").len() > before, "asked again: {:?}", calls_of(&mem, "pictures"));
    assert!(has_text(&h.record(), "https://shop.example/pay"), "the new frame is the one on the page: {:?}", h.record().texts());
}

#[test]
fn a_finished_run_draws_no_live_picture_and_is_not_asked_for_one_and_a_run_with_no_session_draws_nothing_extra() {
    let mem = MemFlows::demo();
    mem.set_pictures("run3", LIVE_STEP, vec![frame(1, "https://shop.example/cart")]);
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "run3 · Backup the notes");
    assert_eq!(images(&mut h), 0, "run3 is over");
    assert!(!calls_of(&mem, "pictures").iter().any(|c| c.contains(LIVE_STEP)), "a finished run is not asked: {:?}", calls_of(&mem, "pictures"));
    // a running run whose port has no session
    let mem = MemFlows::demo();
    let mut h = running_run(&mem);
    assert_eq!(images(&mut h), 0);
    assert!(!has_text(&h.record(), "Browser session"));
}
