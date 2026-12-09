//! Switching between mini PCs over real loopback sockets (F-FLEET-19, 20, 21): a host hub and a master hub in one process, each with its own
//! folder, key and listener, paired through the real code exchange. What is real: the TCP exchange, signatures, sealing, the files, the
//! role, the approval, the tiles and the input. What is not: a second machine, a real screen (`FakeScreen`), a LAN, different clocks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::super::tests::{hub, pair, up};
use super::*;
use crate::fleet::{fingerprint, FixedSource};
use crate::fleet_display::{FakeScreen, InputEvent, LinkState, Rect, IDLE_SECS};

struct Rig {
    host: Arc<Hub>,
    master: Arc<Hub>,
    screen: Arc<FakeScreen>,
    fid: String,
    host_addr: String,
    lines: Arc<Mutex<Vec<String>>>,
    clock: Arc<AtomicU64>,
}

fn watch(h: &Arc<Hub>, lines: &Arc<Mutex<Vec<String>>>) {
    let l = lines.clone();
    h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
}

fn rig(tag: &str) -> Rig {
    rig_sized(tag, 160, 96)
}

fn rig_sized(tag: &str, sw: u32, sh: u32) -> Rig {
    let (host, master) = (hub(&format!("{tag}h")), hub(&format!("{tag}m")));
    let host_addr = up(&host, 1);
    up(&master, 2);
    let fid = pair(&host, &master, &host_addr, "master");
    for _ in 0..2 {
        host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
        master.heartbeat_tick(&FixedSource(super::super::tests::hb(2)));
    }
    let clock = Arc::new(AtomicU64::new(now_secs()));
    for h in [&host, &master] {
        let c = clock.clone();
        h.set_clock(Arc::new(move || c.load(Ordering::SeqCst)));
    }
    let lines = Arc::new(Mutex::new(vec![]));
    watch(&host, &lines);
    watch(&master, &lines);
    let screen = Arc::new(FakeScreen::new(sw, sh));
    host.display_attach(screen.clone(), screen.clone());
    Rig { host, master, screen, fid, host_addr, lines, clock }
}

fn said(r: &Rig, what: &str) -> bool {
    r.lines.lock().unwrap().iter().any(|l| l.contains(what))
}

/// Pull until the batch queue is empty (a full 160 x 96 frame is several batches).
fn settle_picture(r: &Rig) -> LinkState {
    let mut s = LinkState::Connecting;
    for _ in 0..8 {
        s = r.master.display_poll();
    }
    s
}

fn live(r: &Rig) {
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
}

#[test]
fn a_viewer_is_approved_once_on_the_host_before_it_sees_anything() {
    let r = rig("ap");
    let e = r.master.display_show(&r.fid, "alpha").unwrap_err();
    assert!(e.contains("does not share its screen"), "{e}");
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting, "a member that is not approved waits");
    let reqs = r.host.display_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!((reqs[0].name.as_str(), reqs[0].fingerprint.clone()), ("master", fingerprint(&r.master.my_id())));
    r.master.display_show(&r.fid, "alpha").unwrap();
    assert_eq!(r.host.display_requests().len(), 1, "asking again does not pile up cards");
    assert!(r.master.display_picture().is_none_or(|p| p.rgba.iter().all(|b| *b == 0)), "nothing of the screen before the approval");
    assert_eq!(settle_picture(&r), LinkState::Waiting);
    assert!(r.host.display_active().is_none());
    assert_eq!(r.host.display_approve(&reqs[0].id).unwrap(), "master");
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    assert_eq!(r.host.display_active().as_deref(), Some("master"));
    for w in ["display.view.request", "display.view.approved", "display.view.start"] {
        assert!(said(&r, w), "audit has {w}: {:?}", r.lines.lock().unwrap());
    }
    // once: after going back, showing again needs no new approval
    r.master.display_back_wait();
    assert!(r.host.display_active().is_none());
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    assert!(r.host.display_requests().is_empty());
    assert!(said(&r, "display.view.stop"));
}

#[test]
fn a_refused_request_and_a_revoked_approval_both_end_the_matter_in_words() {
    let r = rig("rv");
    r.host.display_host_set(true).unwrap();
    r.master.display_show(&r.fid, "alpha").unwrap();
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_refuse(&id).unwrap();
    assert!(r.host.display_requests().is_empty());
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting, "a refusal is not a permanent ban: it asks again");
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    r.host.display_revoke("master").unwrap();
    assert!(r.host.display_active().is_none() && r.host.display_approved().is_empty());
    assert!(matches!(settle_picture(&r), LinkState::Lost(_)));
    assert!(r.master.display_link_words().contains("alpha"), "{}", r.master.display_link_words());
}

#[test]
fn a_host_that_switches_the_role_off_serves_nothing_even_to_an_approved_viewer() {
    let r = rig("off");
    live(&r);
    r.host.display_host_set(false).unwrap();
    assert!(r.host.display_active().is_none());
    assert!(said(&r, "display.view.stop"));
    assert!(r.master.display_show(&r.fid, "alpha").unwrap_err().contains("does not share its screen"));
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live, "the approval was kept");
}

#[test]
fn unpairing_ends_the_role_the_view_and_the_approval_at_once() {
    let r = rig("un");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    r.host.remove_member(&r.fid, "master").unwrap();
    assert!(r.host.display_active().is_none(), "the running view ended");
    assert!(r.host.display_approved().is_empty(), "the approval is gone");
    assert!(said(&r, "unpaired"), "{:?}", r.lines.lock().unwrap());
    r.host.settle();
    // the removed master is told, and what it asks the host now is refused
    let e = r.master.display_show(&r.fid, "alpha").unwrap_err();
    assert!(!e.is_empty(), "{e}");
}

#[test]
fn frames_cross_a_real_socket_and_the_master_holds_the_hosts_picture() {
    let r = rig("fr");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    let fb = r.master.display_picture().unwrap();
    assert_eq!((fb.w, fb.h), (160, 96));
    assert_eq!(fb.rgba, r.screen.picture(), "the whole picture, tile by tile");
    // only the damaged rectangle travels afterwards
    let before = r.master.display_tiles_received();
    assert_eq!(before, 6, "160 x 96 is six tiles");
    r.screen.paint(Rect { x: 20, y: 30, w: 24, h: 10 }, [250, 0, 0, 255]);
    assert_eq!(settle_picture(&r), LinkState::Live);
    assert_eq!(r.master.display_picture().unwrap().rgba, r.screen.picture());
    assert_eq!(r.master.display_tiles_received() - before, 1, "a small change is one tile, not a whole frame again");
}

#[test]
fn a_dropped_link_is_reported_in_words_never_frozen_and_comes_back_by_itself() {
    let r = rig("dr");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    r.host.stop_node();
    r.clock.fetch_add(7, Ordering::SeqCst);
    let s = r.master.display_poll();
    assert!(matches!(s, LinkState::Lost(_)), "{s:?}");
    let w = r.master.display_link_words();
    assert!(w.contains("alpha") && w.contains("try again"), "{w}");
    assert!(r.master.display_picture().is_some(), "the last picture stays, marked old by the words");
    // the host comes back on another port and says so in its next heartbeat
    up(&r.host, 1);
    r.host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
    assert_eq!(settle_picture(&r), LinkState::Live);
    let _ = &r.host_addr;
}

#[test]
fn input_reaches_the_shown_machine_only_and_only_from_the_approved_viewer() {
    let r = rig("in");
    live(&r);
    let ev = vec![InputEvent::Key { code: "KeyA".into(), down: true }, InputEvent::Text("hi".into()), InputEvent::Pointer { x: 5, y: 6, buttons: 1 }];
    r.master.display_send(ev.clone()).unwrap();
    assert_eq!(r.screen.applied(), ev);
    // too much in one message is refused, not applied
    let big = vec![InputEvent::Key { code: "KeyA".into(), down: true }; crate::fleet_display::MAX_EVENTS + 1];
    assert!(r.master.display_send(big).is_err());
    assert_eq!(r.screen.applied().len(), 3);
    // a view that was never opened takes no input
    r.master.display_back_wait();
    let e = r.master.display_send(ev.clone()).unwrap_err();
    assert!(e.contains("no view"), "{e}");
    let raw = r.master.send_member(&r.fid, "alpha", "display_input", &json!({"events": [{"text": "x"}]}));
    assert!(raw.is_err(), "{raw:?}");
    assert_eq!(r.screen.applied().len(), 3);
}

#[test]
fn only_one_viewer_at_a_time_and_a_member_that_is_not_approved_gets_no_input_through() {
    let r = rig("one");
    let c = hub("onec");
    up(&c, 3);
    pair(&r.host, &c, &r.host_addr, "third");
    r.host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
    c.heartbeat_tick(&FixedSource(super::super::tests::hb(3)));
    live(&r);
    let raw = c.send_member(&r.fid, "alpha", "display_input", &json!({"events": [{"text": "x"}]}));
    assert!(raw.unwrap_err().contains("approved"), "an unapproved member cannot type");
    assert!(r.screen.applied().is_empty());
    assert_eq!(c.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    let id = r.host.display_requests()[0].id.clone();
    // while the master is shown this screen (and types on it) nobody else is approved: a computer that watches cannot widen who watches
    let e = r.host.display_approve(&id).unwrap_err();
    assert!(e.contains("shown to master") && e.contains("end that view first"), "{e}");
    assert!(r.host.display_approved().iter().all(|v| v.name != "third"));
    assert_eq!(r.host.display_requests().len(), 1, "the request waits; it is not lost");
    r.master.display_back_wait();
    r.host.display_approve(&id).unwrap();
    assert_eq!(c.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    // one viewer at a time: the master, still approved, is told who is shown the screen
    let e = r.master.display_show(&r.fid, "alpha").unwrap_err();
    assert!(e.contains("already shown to third"), "{e}");
}

#[test]
fn typed_secrets_never_reach_the_audit_log_or_a_preview() {
    let r = rig("sc");
    live(&r);
    let secret = Rect { x: 10, y: 10, w: 60, h: 12 };
    r.screen.set_secret(vec![secret], true);
    let canary = "hunter2-canary-xyzzy";
    r.master.display_send(vec![InputEvent::Text(canary.into())]).unwrap();
    assert!(r.screen.applied().contains(&InputEvent::Text(canary.into())), "it is typed on the shown machine");
    settle_picture(&r);
    assert!(r.master.display_secret_focus(), "the master knows a protected field has the focus");
    for l in r.lines.lock().unwrap().iter() {
        assert!(!l.contains(canary) && !l.contains("xyzzy"), "audit line: {l}");
    }
    // the preview of the machine blanks the protected rectangle and shows the rest
    let p = r.master.display_peek(&r.fid, "alpha", 160, 96).unwrap();
    assert_eq!((p.w, p.h), (160, 96));
    assert_eq!(p.pixel(20, 12), [0, 0, 0, 255]);
    assert_eq!(p.pixel(100, 50), r.master.display_picture().unwrap().pixel(100, 50));
    assert_ne!(r.master.display_picture().unwrap().pixel(20, 12), [0, 0, 0, 255], "the live view shows the field the person is typing in");
    // a preview of a machine nobody approved is refused
    r.host.display_revoke("master").unwrap();
    assert!(r.master.display_peek(&r.fid, "alpha", 80, 48).is_err());
}

#[test]
fn a_view_nobody_looks_at_stops_after_the_idle_time_and_says_so() {
    let r = rig("id");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    r.clock.fetch_add(IDLE_SECS + 1, Ordering::SeqCst);
    assert!(r.host.display_active().is_none(), "no pull for {IDLE_SECS} seconds");
    assert!(said(&r, "idle"), "{:?}", r.lines.lock().unwrap());
    // the person looks again: the view the host dropped is opened again by itself (the approval still stands), with no new card
    let s = r.master.display_poll();
    assert_eq!(s, LinkState::Live, "{}", r.master.display_link_words());
    assert_eq!(r.host.display_active().as_deref(), Some("master"));
    assert!(r.host.display_requests().is_empty(), "no new approval is asked");
    assert_eq!(settle_picture(&r), LinkState::Live);
    assert_eq!(r.master.display_picture().unwrap().rgba, r.screen.picture());
}

#[test]
fn the_role_and_the_approvals_survive_a_restart_but_a_running_view_does_not() {
    let dir = crate::testdir::outside_project("fleet", "rs");
    let host = Arc::new(Hub::load(&dir).unwrap());
    let screen = Arc::new(FakeScreen::new(32, 32));
    host.display_attach(screen.clone(), screen.clone());
    host.display_host_set(true).unwrap();
    let m = hub("rsm");
    let a = up(&host, 1);
    up(&m, 2);
    pair(&host, &m, &a, "master");
    m.heartbeat_tick(&FixedSource(super::super::tests::hb(2)));
    host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
    let fid = host.status().fleets[0].id.clone();
    assert_eq!(m.display_show(&fid, "alpha").unwrap(), LinkState::Waiting);
    let id = host.display_requests()[0].id.clone();
    host.display_approve(&id).unwrap();
    assert_eq!(m.display_show(&fid, "alpha").unwrap(), LinkState::Live);
    host.stop_node();
    let again = Hub::load(&dir).unwrap();
    assert!(again.display_host_on());
    assert_eq!(again.display_approved().len(), 1);
    assert!(again.display_active().is_none());
}

/// Wait (bounded) for a condition that a background thread brings about.
fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if f() { Ok(()) } else { Err(format!("never happened: {what}")) });
}

#[test]
fn the_poll_thread_runs_while_the_lease_lasts_pulls_changes_by_itself_and_stops_when_it_ends() {
    let r = rig("lease");
    live(&r);
    assert!(!r.master.display_poller_running(), "nothing polls until somebody looks");
    r.master.display_lease(3, std::time::Duration::from_millis(5));
    assert!(r.master.display_poller_running());
    eventually("the first picture arrives without anybody calling display_poll", || r.master.display_picture().is_some_and(|p| p.rgba == r.screen.picture()));
    let before = r.master.display_tiles_received();
    r.screen.paint(Rect { x: 4, y: 4, w: 8, h: 8 }, [1, 2, 3, 255]);
    eventually("a change is pulled by the thread", || r.master.display_tiles_received() > before);
    // somebody keeps looking: the lease is renewed, the thread stays
    r.clock.fetch_add(2, Ordering::SeqCst);
    r.master.display_lease(3, std::time::Duration::from_millis(5));
    assert!(r.master.display_poller_running());
    // nobody renews it: past the lease the thread ends and pulls nothing more
    r.clock.fetch_add(4, Ordering::SeqCst);
    eventually("the thread stops when the lease ran out", || !r.master.display_poller_running());
    let seen = r.master.display_tiles_received();
    r.screen.paint(Rect { x: 40, y: 40, w: 8, h: 8 }, [9, 9, 9, 255]);
    std::thread::sleep(std::time::Duration::from_millis(60)); // flaky-ok: a negative check ("nothing is pulled") needs a quiet window, not a wait
    assert_eq!(r.master.display_tiles_received(), seen, "a closed switcher costs the network nothing");
    // looking again starts it again
    r.master.display_lease(3, std::time::Duration::from_millis(5));
    eventually("it starts again", || r.master.display_tiles_received() > seen);
    r.master.display_lease(0, std::time::Duration::from_millis(5));
    eventually("a lease of zero seconds ends it at once (the view was closed)", || !r.master.display_poller_running());
}

#[test]
fn a_retry_of_a_waiting_view_that_began_before_back_does_not_open_the_view_again() {
    let r = rig("stale");
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    // the poll thread read the waiting view (and the epoch) ...
    let epoch = r.master.display_back_epoch();
    // ... then the person went back, ... and only then did the retry get its answer
    r.master.display_back_wait();
    assert_eq!(r.master.display_show_at(&r.fid, "alpha", Some(epoch)).unwrap(), LinkState::Closed, "the retry is dropped");
    assert!(r.master.display_state().is_none(), "Back stays undone by nobody");
    assert!(r.host.display_active().is_none(), "the host's half-open view is closed again");
    // a person who asks again is another matter
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
}

#[test]
fn a_lease_with_no_machine_shown_starts_no_thread() {
    let r = rig("lease0");
    r.master.display_lease(3, std::time::Duration::from_millis(5));
    assert!(!r.master.display_poller_running(), "nothing is shown, so there is nothing to pull");
}

#[test]
fn a_host_screen_that_has_no_picture_is_said_in_words_and_never_served_as_an_empty_or_frozen_one() {
    let r = rig("nopic");
    let empty = Arc::new(FakeScreen::new(0, 0));
    r.host.display_attach(empty.clone(), empty);
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    let e = r.master.display_show(&r.fid, "alpha").unwrap_err();
    assert!(e.contains("no picture"), "the person is told why there is nothing to see: {e}");
    assert!(r.host.display_active().is_none(), "no view was opened on nothing");
    // the screen program comes back: the same request works
    r.host.display_attach(r.screen.clone(), r.screen.clone());
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    // and goes away while the view is open: the next pull says so, the link is lost in words
    let empty = Arc::new(FakeScreen::new(0, 0));
    r.host.display_attach(empty.clone(), empty);
    let s = settle_picture(&r);
    assert!(matches!(s, LinkState::Lost(_)), "{s:?}");
    assert!(r.master.display_link_words().contains("no picture"), "{}", r.master.display_link_words());
}

// ---- F-FLEET-19/21/32 (lane machines-host, 2026-12-06)

#[test]
fn a_trusted_dev_computer_still_waits_for_the_person_at_the_host_before_the_first_view_of_a_master() {
    let r = rig("trust");
    // the host is a "Trusted dev computer": work may be taken without a card there, but who sees its screen is never decided by that switch
    r.host.set_dev_trusted(Arc::new(|| true));
    assert!(r.host.dev_trusted());
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting, "the first view of a master waits for the person");
    for _ in 0..3 {
        assert_eq!(r.master.display_poll(), LinkState::Waiting);
    }
    assert_eq!(r.host.display_requests().len(), 1, "the card is there to be answered");
    assert!(r.host.display_approved().is_empty() && r.host.display_active().is_none(), "nothing approved itself");
    assert!(r.master.display_picture().is_none_or(|p| p.rgba.iter().all(|b| *b == 0)), "and nothing of the screen left the host");
    assert!(!said(&r, "display.view.approved") && !said(&r, "display.view.start"));
}

#[test]
fn the_audit_holds_that_input_started_and_stopped_with_names_and_a_count_and_never_what_was_typed() {
    let r = rig("inaud");
    live(&r);
    let canary = "Tr0ub4dor-canary";
    r.master.display_send_queued(vec![InputEvent::Key { code: "KeyQ".into(), down: true }, InputEvent::Key { code: "KeyQ".into(), down: false }]).unwrap();
    r.master.display_send_queued(vec![InputEvent::Text(canary.into()), InputEvent::Pointer { x: 3, y: 4, buttons: 1 }]).unwrap();
    eventually("the four events reach the host in order", || r.screen.applied().len() == 4);
    assert_eq!(r.screen.applied()[2], InputEvent::Text(canary.into()));
    assert_eq!(r.master.display_outbox_len(), 0, "nothing typed is kept on the master after it was delivered");
    r.master.display_back_wait();
    let lines = r.lines.lock().unwrap().clone();
    let has = |w: &str| lines.iter().any(|l| l == w);
    assert!(has("display.input.start viewer=master"), "{lines:?}");
    assert!(has("display.input.start host=alpha"), "{lines:?}");
    assert!(has("display.input.stop viewer=master events=4"), "{lines:?}");
    assert!(has("display.input.stop host=alpha events=4"), "{lines:?}");
    assert_eq!(lines.iter().filter(|l| l.starts_with("display.input.")).count(), 4, "one start and one stop on each side, not a line per key: {lines:?}");
    for l in &lines {
        assert!(!l.contains(canary) && !l.contains("Tr0ub") && !l.contains("KeyQ"), "an audit line holds what was typed: {l}");
    }
    // a view with no input says nothing about input
    live_again(&r);
    r.master.display_back_wait();
    assert_eq!(r.lines.lock().unwrap().iter().filter(|l| l.starts_with("display.input.")).count(), 4);
}

/// Show the host again after a back (the approval stands).
fn live_again(r: &Rig) {
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
}

/// A listener that takes connections and never answers: what a pulled cable or a frozen computer looks like to the sender (the worst case: the
/// connection opens, the answer never comes).
fn black_hole() -> (std::net::TcpListener, String) {
    let l = iyakki_testkit::ports::port().into_listener();
    let addr = format!("127.0.0.1:{}", l.local_addr().unwrap().port());
    (l, addr)
}

#[test]
fn a_link_that_dies_mid_session_never_holds_the_keyboard_and_back_returns_at_once() {
    let r = rig("dead");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    let before = r.master.display_picture().unwrap();
    // the cable is pulled: the host's address now swallows everything
    let (_hole, addr) = black_hole();
    r.host.stop_node();
    r.master.set_member_address(&r.fid, &fingerprint(&r.host.my_id()), &addr).unwrap();
    let t = std::time::Instant::now();
    // the person keeps typing: each call returns at once (the events wait for a thread, not the person for the network)
    for _ in 0..5 {
        r.master.display_send_queued(vec![InputEvent::Key { code: "KeyA".into(), down: true }, InputEvent::Key { code: "KeyA".into(), down: false }]).unwrap();
    }
    // Control + Alt + Home: back on this computer
    r.master.display_back();
    let took = t.elapsed();
    assert!(r.master.display_state().is_none(), "the master has its own screen and keyboard back");
    // flaky-ok: this IS the requirement (input returns within a second); the calls above do no network at all, so the bound is generous
    assert!(took < std::time::Duration::from_secs(1), "typing and coming back took {took:?} on a dead link");
    assert!(r.master.display_send_queued(vec![InputEvent::Text("x".into())]).unwrap_err().contains("no view"), "nothing is typed anywhere after back");
    assert_eq!(r.master.display_outbox_len(), 0, "what could not be sent is not kept");
    let _ = before;
}

#[test]
fn a_lost_link_refuses_input_in_words_at_once_keeps_the_last_picture_and_comes_back_by_itself() {
    let r = rig("lostin");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    let pic = r.master.display_picture().unwrap();
    r.host.stop_node();
    let s = r.master.display_poll();
    assert!(matches!(s, LinkState::Lost(_)), "{s:?}");
    // the link is known to be lost: a key is refused with a sentence that says how to come back, with no network call
    let e = r.master.display_send_queued(vec![InputEvent::Text("x".into())]).unwrap_err();
    assert!(e.contains("alpha") && e.contains("nothing was sent") && e.contains("Control + Alt + Home"), "{e}");
    assert_eq!(r.master.display_picture().unwrap(), pic, "the last picture stays (the words mark it old)");
    assert!(r.master.display_state().is_some(), "the master's view is not thrown away by a drop: it waits for the host");
    // the drop lasted long enough for the host to end the view nobody pulled (the approval is kept): when the host is back the master opens
    // the view again by itself, with no new card
    r.clock.fetch_add(IDLE_SECS + 1, Ordering::SeqCst);
    assert!(r.host.display_active().is_none());
    up(&r.host, 1);
    r.host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
    r.screen.paint(Rect { x: 8, y: 8, w: 16, h: 16 }, [200, 10, 10, 255]);
    assert_eq!(settle_picture(&r), LinkState::Live);
    assert!(r.host.display_requests().is_empty(), "no new approval is asked");
    assert_eq!(r.master.display_picture().unwrap().rgba, r.screen.picture(), "the picture is current again");
    r.master.display_send_queued(vec![InputEvent::Text("y".into())]).unwrap();
    eventually("typing works again", || r.screen.applied().contains(&InputEvent::Text("y".into())));
}

#[test]
fn a_view_that_ends_lets_go_of_what_the_viewer_held_and_lets_the_source_rest() {
    use std::sync::atomic::AtomicUsize;
    struct Sink(AtomicUsize);
    impl crate::fleet_display::InputSink for Sink {
        fn apply(&self, _: &InputEvent) -> Result<(), String> {
            Ok(())
        }
        fn release_all(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let r = rig("rel");
    let sink = Arc::new(Sink(AtomicUsize::new(0)));
    r.host.display_attach(r.screen.clone(), sink.clone());
    live(&r);
    r.master.display_send(vec![InputEvent::Key { code: "ShiftLeft".into(), down: true }]).unwrap();
    // the master vanishes without a word (no close, no key-up): the idle time ends the view and the host lets go by itself
    r.clock.fetch_add(IDLE_SECS + 1, Ordering::SeqCst);
    assert!(r.host.display_active().is_none());
    assert_eq!(sink.0.load(Ordering::SeqCst), 1, "what the viewer held is released when its view ends");
}

#[test]
fn the_small_preview_is_fetched_in_the_background_at_a_low_rate_and_a_refusal_is_no_picture() {
    let r = rig("peekc");
    live(&r);
    assert!(r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().is_none(), "the first look returns at once with nothing yet");
    eventually("the preview arrives without the caller waiting for the network", || r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().is_some());
    let first = r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().unwrap();
    assert_eq!((first.w, first.h), (80, 48));
    // the screen changes: within the time a preview is good for, the held one is handed out (a low rate, not a video)
    r.screen.paint(Rect { x: 0, y: 0, w: 160, h: 96 }, [250, 250, 250, 255]);
    assert_eq!(r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().unwrap(), first);
    r.clock.fetch_add(PEEK_TTL_SECS + 1, Ordering::SeqCst);
    eventually("a new preview after its time", || r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().is_some_and(|p| p.pixel(10, 10) == [250, 250, 250, 255]));
    // the approval is withdrawn: the next fetch is refused and the old preview is not kept as if it were current
    r.host.display_revoke("master").unwrap();
    r.clock.fetch_add(PEEK_TTL_SECS + 1, Ordering::SeqCst);
    let _ = r.master.display_peek_cached(&r.fid, "alpha", 80, 48);
    eventually("the preview of a computer that refuses goes", || r.master.display_peek_cached(&r.fid, "alpha", 80, 48).unwrap().is_none());
    assert!(r.master.display_peek_cached(&r.fid, "nobody", 80, 48).is_err());
}

#[test]
fn a_sign_out_on_the_master_ends_the_view_so_the_next_person_never_finds_it() {
    let r = rig("signout");
    live(&r);
    assert_eq!(settle_picture(&r), LinkState::Live);
    r.master.display_lease(3, std::time::Duration::from_millis(5));
    assert!(r.master.display_end_for_session(), "a view was open: it ended with the session");
    assert!(r.master.display_state().is_none() && r.master.display_picture().is_none(), "nothing of the other computer is left on this one");
    eventually("the pull thread stops", || !r.master.display_poller_running());
    eventually("the host is told and ends its side", || r.host.display_active().is_none());
    assert!(said(&r, "display.view.stop host=alpha reason=back"));
    assert!(!r.master.display_end_for_session(), "nothing to end the second time");
}

/// KI-5994 (F-FLEET-20): the real flow. The master shows, waits while the person at the host reads the card (longer than the link timeout), the host
/// approves, and only the poll thread of the lease (what the Machines tile starts) goes on: no second `display_show` by hand. The whole picture of a
/// full-size screen must reach the master.
#[test]
fn the_picture_of_a_full_size_screen_arrives_by_the_lease_thread_after_a_slow_approval() {
    let r = rig_sized("ki5994", 1280, 800);
    r.host.display_host_set(true).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    r.master.display_lease(30, std::time::Duration::from_millis(5));
    // the person reads the card for longer than the link timeout, then allows
    r.clock.fetch_add(20, Ordering::SeqCst);
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    eventually("the whole full-size picture is on the master", || r.master.display_picture().is_some_and(|p| p.rgba == r.screen.picture()));
    assert_eq!(r.master.display_state(), Some(LinkState::Live));
}

/// KI-5996 (F-FLEET-22): the master showed the first host, then the second, and asks for the first again. The first one approved it once and keeps the
/// approval, so it opens at once (no second card), the pane shows it, and the second one's view is ended on its own screen.
#[test]
fn showing_the_first_host_again_after_the_second_opens_it_at_once_and_ends_the_second_view() {
    let r = rig("ki5996");
    let third = hub("ki5996c");
    up(&third, 3);
    let c_fid = pair(&r.host, &third, &r.host_addr, "charlie");
    assert_eq!(c_fid, r.fid, "the same pair group");
    // the master pairs with the second host through the first one's group: it learns the second one's address by the heartbeat
    for _ in 0..3 {
        r.host.heartbeat_tick(&FixedSource(super::super::tests::hb(1)));
        third.heartbeat_tick(&FixedSource(super::super::tests::hb(3)));
        r.master.heartbeat_tick(&FixedSource(super::super::tests::hb(2)));
    }
    third.set_clock({
        let c = r.clock.clone();
        Arc::new(move || c.load(Ordering::SeqCst))
    });
    let screen_c = Arc::new(FakeScreen::new(160, 96));
    third.display_attach(screen_c.clone(), screen_c.clone());
    third.display_host_set(true).unwrap();
    r.host.display_host_set(true).unwrap();
    // alpha: asks, is approved on its own screen, opens
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Waiting);
    let id = r.host.display_requests()[0].id.clone();
    r.host.display_approve(&id).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live);
    // charlie next: the first view is left, the second asks
    assert_eq!(r.master.display_show(&r.fid, "charlie").unwrap(), LinkState::Waiting);
    let id = third.display_requests()[0].id.clone();
    third.display_approve(&id).unwrap();
    assert_eq!(r.master.display_show(&r.fid, "charlie").unwrap(), LinkState::Live);
    assert_eq!(r.master.display_shown_member().map(|m| m == third.my_id()), Some(true));
    // alpha again
    assert_eq!(r.master.display_show(&r.fid, "alpha").unwrap(), LinkState::Live, "alpha keeps its approval: no second card");
    assert_eq!(r.master.display_shown_member(), Some(r.host.my_id()));
    assert!(r.host.display_requests().is_empty(), "no second card on alpha");
    settle_picture(&r);
    assert_eq!(r.master.display_picture().unwrap().rgba, r.screen.picture(), "alpha's screen, not charlie's");
    eventually("charlie's view ended on charlie's screen", || third.display_active().is_none());
}
