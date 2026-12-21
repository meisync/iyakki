//! KI-50303 (owner 2026-12-20: nothing a press or a heartbeat starts may hold the mouse): the pending group is shortened on a worker when the desk can
//! (`ChatDeskPort::compress_job`). Written before the code: the heartbeat stays quick while the small model takes 600 ms, the screen says so with the
//! seconds and a Cancel, the shortened text goes when it is there, Cancel sends the group as written, and a group changed meanwhile is not sent
//! with a shortening of the old text. To remove: this file and its `mod` line in tests.rs.

use super::*;
use iyakki_ui_sdk::chatdesk::SWITCH_COMPRESS;
use iyakki_ui_sdk::jobs::{Job, ManualClock, Pool};
use std::time::{Duration, Instant};

fn slow(ms: u64) -> (Host<ChatApp>, MemChatDesk, std::sync::Arc<ManualClock>) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_COMPRESS]);
    d.set_offline(Some("No model is answering."));
    d.compress_takes(ms);
    let clock = ManualClock::new(0);
    let app = ChatApp::new(Box::new(d.clone())).with_shorten_job(Job::with(clock.clone(), Pool::new(1)));
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    tap(&mut h, "Compress");
    (h, d, clock)
}

fn send_text(h: &mut Host<ChatApp>, t: &str) {
    type_in(h, t);
    enter(h);
}

/// Heartbeats like a shell until `until`: the longest and the middle one.
fn beat_until(h: &mut Host<ChatApp>, mut until: impl FnMut(&mut Host<ChatApp>) -> bool) -> (Duration, Duration, usize) {
    let mut took = Vec::new();
    iyakki_testkit::wait::wait_until(Duration::from_secs(30), || {
        let t = Instant::now();
        tick(h);
        took.push(t.elapsed());
        until(h)
    });
    took.sort();
    (*took.last().unwrap(), took[took.len() / 2], took.len())
}

#[test]
fn the_heartbeat_stays_quick_while_the_small_model_takes_600_ms_and_the_shortened_group_goes() {
    let (mut h, d, clock) = slow(600);
    send_text(&mut h, "please fix the very ugly bug");
    d.script(vec![Turn::say("done")]);
    d.set_offline(None);
    let (worst, _, _) = beat_until(&mut h, |h| h.app.is_shortening() || h.app.transcript().iter().any(|l| l.starts_with("You:")));
    assert!(worst < Duration::from_millis(50), "the heartbeat that starts the shortening took {worst:?}");
    assert!(h.app.is_shortening());
    clock.set(4200);
    let l = h.record();
    assert!(l.texts().iter().any(|t| *t == "Shortening your message... 4 s"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n == "In progress: Shortening your message, 4 seconds") && names(&l).iter().any(|n| n == "Cancel"), "{:?}", names(&l));
    let (worst, middle, n) = beat_until(&mut h, |h| !h.app.is_shortening());
    assert!(middle < Duration::from_millis(3) && worst < Duration::from_millis(50), "a heartbeat took {worst:?} (middle {middle:?} of {n}) while the small model took 600 ms");
    assert!(n > 20, "the heartbeat went on: {n}");
    settle(&mut h);
    let t = h.app.transcript();
    assert!(t.iter().any(|l| l == "You: fix the ugly bug"), "the shortened text went: {t:?}");
    assert!(t.iter().any(|l| l == "Note: Before: please fix the very ugly bug") && t.iter().any(|l| l == "Note: After: fix the ugly bug"), "{t:?}");
    assert!(d.calls().iter().any(|c| c == "compress job") && !d.calls().iter().any(|c| c == "compress"), "{:?}", d.calls());
    assert!(!has(&mut h, "Cancel"));
}

#[test]
fn cancel_sends_the_group_as_written_and_says_so() {
    let (mut h, d, _clock) = slow(5000);
    send_text(&mut h, "please fix it");
    d.script(vec![Turn::say("ok")]);
    d.set_offline(None);
    beat_until(&mut h, |h| h.app.is_shortening());
    let t = Instant::now();
    tap(&mut h, "Cancel");
    settle(&mut h);
    assert!(t.elapsed() < Duration::from_secs(2), "Cancel did not wait for the 5 s shortening: {:?}", t.elapsed()); // flaky-ok: a 2 s ceiling against a 5 s wait; a Cancel that waited would miss it by 3 s
    assert!(!h.app.is_shortening());
    let tr = h.app.transcript();
    assert!(tr.iter().any(|l| l == "You: please fix it"), "sent as written: {tr:?}");
    assert!(tr.iter().any(|l| l.contains("Not shortened: Stopped. Sent as written.") || l.contains("Not shortened: stopped. Sent as written.")), "{tr:?}");
}

#[test]
fn a_group_changed_while_it_was_shortened_is_not_sent_with_the_old_shortening() {
    let (mut h, d, _clock) = slow(150);
    send_text(&mut h, "please fix it");
    d.script(vec![Turn::say("ok")]);
    d.set_offline(None);
    beat_until(&mut h, |h| h.app.is_shortening());
    // the person adds one more message while the first is being shortened (the desk cannot take it yet)
    d.set_offline(Some("No model is answering."));
    send_text(&mut h, "really add a test");
    d.set_offline(None);
    beat_until(&mut h, |h| !h.app.is_shortening());
    assert!(h.app.transcript().iter().all(|l| !l.starts_with("You:")), "nothing went with the shortening of the old group: {:?}", h.app.transcript());
    // the next heartbeats shorten the group of two and send it
    beat_until(&mut h, |h| h.app.transcript().iter().any(|l| l.starts_with("You:")));
    settle(&mut h);
    let tr = h.app.transcript();
    assert!(tr.iter().any(|l| l == "You: fix it\n\nadd a test"), "{tr:?}");
}

#[test]
fn a_desk_that_can_only_shorten_inline_is_used_as_before() {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_COMPRESS]);
    d.set_offline(Some("No model is answering."));
    let mut h = host_over(d.clone(), 800, 480);
    tap(&mut h, "Compress");
    send_text(&mut h, "please fix it");
    d.script(vec![Turn::say("ok")]);
    d.set_offline(None);
    settle(&mut h);
    assert!(!h.app.is_shortening());
    assert!(d.calls().iter().any(|c| c == "compress"), "{:?}", d.calls());
    assert!(h.app.transcript().iter().any(|l| l == "You: fix it"));
}
