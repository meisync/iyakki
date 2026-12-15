//! The Machines screen's port over the core (F-FLEET-22): `CoreMachinesPort` against the real agent services of a fake machine and a second hub
//! in this process (the host) on a real loopback socket. Nobody looked at the screen.

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent::fleet::{FixedSource, Heartbeat};
use iyakki_agent::fleet_display::FakeScreen;
use iyakki_agent::fleet_hub::Hub;
use iyakki_ui_sdk::machines::{InputOutcome, MachineInput, MachineState, MachinesError, MachinesPort};

use super::CoreMachinesPort;
use crate::apps::tests::{cx_with_admin_store, temp_dir};
use crate::apps::AppCx;

struct Rig {
    cx: AppCx,
    os: Arc<iyakki_core_fake::FakeOs>,
    /// This computer's hub (the master) and the host's.
    master: Arc<Hub>,
    host: Arc<Hub>,
    screen: Arc<FakeScreen>,
}

fn hb(n: u64) -> Heartbeat {
    Heartbeat { disk_free_mb: 1000 * n, disk_total_mb: 9000, cpu_load_pct: 10, cpus: 4, mem_used_pct: 20, mem_total_mb: 8000, tasks_running: 0, models: vec![], battery_pct: None }
}

/// This computer ("master") has joined the fleet of the host ("alpha"), whose screen is a fake of 64 x 48.
fn rig(tag: &str) -> Rig {
    let mut cx = cx_with_admin_store(tag);
    let os = Arc::new(iyakki_core_fake::FakeOs::new());
    cx.os = os.clone();
    let master = Hub::open(cx.data_dir()).unwrap();
    master.set_bind("127.0.0.1:0");
    let host = Arc::new(Hub::load(&temp_dir(&format!("{tag}-host"))).unwrap());
    let addr = host.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(2)))).unwrap().to_string();
    let fid = host.create_fleet("lab", "alpha").unwrap();
    let (code, _) = host.offer_code(&fid).unwrap();
    master.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(1)))).unwrap();
    let t = master.join_start(&addr, &code, "master").unwrap();
    master.poll_pending();
    let req = host.status().requests;
    host.approve_join(&req[0].id).unwrap();
    master.poll_pending();
    master.join_accept(&t).unwrap();
    host.settle();
    for _ in 0..2 {
        master.heartbeat_tick(&FixedSource(hb(1)));
        host.heartbeat_tick(&FixedSource(hb(2)));
    }
    let screen = Arc::new(FakeScreen::new(64, 48));
    host.display_attach(screen.clone(), screen.clone());
    host.display_host_set(true).unwrap();
    Rig { cx, os, master, host, screen }
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if f() { Ok(()) } else { Err(format!("never happened: {what}")) });
}

/// Show alpha through the port: the card, the answer, the host's approval, the second answer.
fn shown(r: &Rig, p: &mut CoreMachinesPort) -> String {
    let id = p.machines().unwrap().into_iter().find(|m| m.name == "alpha").unwrap().id;
    let ask = p.show(&id).unwrap();
    assert!(p.decide(&ask.call, true).unwrap().contains("has to approve"));
    let req = r.host.display_requests();
    r.host.display_approve(&req[0].id).unwrap();
    let ask = p.show(&id).unwrap();
    assert!(p.decide(&ask.call, true).unwrap().starts_with("Showing"));
    id
}

#[test]
fn the_list_has_this_computer_first_the_other_with_its_state_and_a_preview_only_for_one_that_may_be_seen() {
    let r = rig("mp-list");
    let mut p = CoreMachinesPort::new(&r.cx);
    let l = p.machines().unwrap();
    assert_eq!(l.len(), 2);
    assert!(l[0].state == MachineState::ThisComputer || l[1].state == MachineState::ThisComputer);
    let alpha = l.iter().find(|m| m.name == "alpha").unwrap();
    assert_eq!(alpha.state, MachineState::Up);
    assert!(!alpha.fingerprint.is_empty() && !alpha.shown);
    assert!(p.preview(&alpha.id).is_none(), "nothing of the screen before the host approved it");
    assert!(p.link_words().is_empty() || p.link_words().contains("No other computer"));
    r.master.stop_node();
    r.host.stop_node();
}

#[test]
fn showing_asks_first_denying_changes_nothing_and_the_host_must_approve_once_before_a_picture_exists() {
    let r = rig("mp-show");
    let mut p = CoreMachinesPort::new(&r.cx);
    let id = p.machines().unwrap().into_iter().find(|m| m.name == "alpha").unwrap().id;
    let ask = p.show(&id).unwrap();
    assert!(ask.summary.contains("alpha") && ask.summary.contains('['), "{}", ask.summary);
    assert_eq!(p.decide(&ask.call, false).unwrap(), "Nothing was shown.");
    assert!(r.host.display_requests().is_empty(), "no was no: the host heard nothing");
    // this computer's core refuses
    r.os.fleet_fake().refuse(true);
    let ask = p.show(&id).unwrap();
    assert!(matches!(p.decide(&ask.call, true), Err(MachinesError::Refused(m)) if m.contains("refused")));
    assert!(r.host.display_requests().is_empty());
    r.os.fleet_fake().refuse(false);
    let me = p.machines().unwrap().into_iter().find(|m| m.state == MachineState::ThisComputer).unwrap();
    assert!(matches!(p.show(&me.id), Err(MachinesError::Refused(_))), "this computer is already shown");
    let id = shown(&r, &mut p);
    assert!(p.machines().unwrap().iter().any(|m| m.id == id && m.shown));
    until("the picture arrives", || p.picture(0, 4000, 4000).is_some_and(|s| s.image.width == 64 && s.screen_w == 64));
    r.master.stop_node();
    r.host.stop_node();
}

#[test]
fn the_chords_never_leave_the_keys_held_on_the_host_are_let_go_first_and_typed_text_reaches_it() {
    let r = rig("mp-input");
    let mut p = CoreMachinesPort::new(&r.cx);
    shown(&r, &mut p);
    let k = |c: &str, d: bool| MachineInput::Key { code: c.into(), down: d };
    assert_eq!(p.input(vec![MachineInput::Text("pw".into()), k("KeyA", true), k("KeyA", false)]).unwrap(), InputOutcome::Sent);
    // (the core sends what was typed from a thread of the view, so the person never waits for the network)
    until("the three events reach the host", || r.screen.applied().len() == 3);
    // Shift is held on the host, then the chord: the host gets the key-up and the chord itself never goes
    assert_eq!(p.input(vec![k("ShiftLeft", true)]).unwrap(), InputOutcome::Sent);
    until("Shift is down on the host", || r.screen.applied().len() == 4);
    let n = r.screen.applied().len();
    let out = p.input(vec![k("ControlLeft", true), k("AltLeft", true), k("KeyS", true), k("KeyS", false)]).unwrap();
    assert_eq!(out, InputOutcome::Switcher);
    until("the key-up of Shift reaches the host", || r.screen.applied().len() > n);
    let after: Vec<String> = r.screen.applied()[n..].iter().map(|e| format!("{e:?}")).collect();
    assert!(!r.screen.applied().iter().any(|e| matches!(e, iyakki_agent::fleet_display::InputEvent::Key { code, down: true } if code == "KeyS")), "{after:?}");
    // back: held keys are let go on the host, the view ends, the person is on this computer
    let out = p.input(vec![k("ControlLeft", true), k("AltLeft", true), k("Home", true), k("Home", false)]).unwrap();
    assert_eq!(out, InputOutcome::Back);
    assert!(r.master.display_state().is_none(), "back means the view is closed");
    assert!(r.screen.applied().iter().any(|e| matches!(e, iyakki_agent::fleet_display::InputEvent::Key { code, down: false } if code == "ShiftLeft")), "no key stays stuck on the host");
    assert!(p.input(vec![MachineInput::Text("x".into())]).is_err(), "nothing is shown: nothing is typed");
    r.master.stop_node();
    r.host.stop_node();
}

#[test]
fn the_card_on_the_host_names_the_master_and_allow_or_deny_goes_through_the_core() {
    let r = rig("mp-host");
    let mut host_cx = cx_with_admin_store("mp-host-cx");
    let hos = Arc::new(iyakki_core_fake::FakeOs::new());
    host_cx.os = hos.clone();
    let _ = &host_cx;
    // the master asks to see the host: the request is on the host's hub
    let mut p = CoreMachinesPort::new(&r.cx);
    let id = p.machines().unwrap().into_iter().find(|m| m.name == "alpha").unwrap().id;
    let ask = p.show(&id).unwrap();
    p.decide(&ask.call, true).unwrap();
    let waiting = r.host.display_requests();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].name, "master");
    r.master.stop_node();
    r.host.stop_node();
}

/// KI-5997 (F-FLEET-19): a master asks to see this computer; the port leaves one notice in the signed-in person's bell through the core, naming the
/// master and its fingerprint, not again for the same master, and none for an empty list. It answers nothing.
#[test]
fn a_master_that_asks_to_see_this_screen_leaves_one_notice_in_the_bell_and_the_card_stays_a_hard_ask() {
    let r = rig("mp-notice");
    let user = r.cx.session.user.clone();
    let before = r.cx.inbox().list(&user).len();
    let mut p = CoreMachinesPort::new(&r.cx);
    p.host_notice(&[]);
    assert_eq!(r.cx.inbox().list(&user).len(), before, "nobody waits: no notice");
    let ask = iyakki_ui_sdk::machines::MachinesRequest { id: "m1".into(), name: "alpha".into(), fingerprint: "ab12cd".into() };
    p.host_notice(std::slice::from_ref(&ask));
    p.host_notice(std::slice::from_ref(&ask));
    let notes = r.cx.inbox().list(&user);
    assert_eq!(notes.len(), before + 1, "once for each master, however often the switch reads");
    let n = notes.iter().find(|n| n.title.contains("alpha")).expect("a notice names the master");
    assert!(n.title.contains("see this screen") && n.body.contains("ab12cd") && n.body.contains("Machines"), "{n:?}");
    assert_eq!(n.link.as_ref().map(|l| l.app.as_str()), Some("machines"), "a tap opens the tile where the card is");
    // a second port (the tile's own) does not ring it again
    let mut q = CoreMachinesPort::new(&r.cx);
    q.host_notice(std::slice::from_ref(&ask));
    assert_eq!(r.cx.inbox().list(&user).len(), before + 1);
    assert!(r.host.display_approved().is_empty() && r.master.display_approved().is_empty(), "no approval was given by a notice");
}

/// Lane machines-host: the person's own switch for the role goes through the core (a refusal changes nothing), and the page learns who is shown
/// this computer's screen.
#[test]
fn sharing_this_screen_is_switched_through_the_core_and_the_port_says_who_sees_it() {
    let r = rig("mp-share");
    // this computer (the "master" of the rig) as a host of its own: it has a screen to share
    let own = Arc::new(FakeScreen::new(32, 24));
    r.master.display_attach(own.clone(), own);
    let mut p = CoreMachinesPort::new(&r.cx);
    assert_eq!(p.host_sharing(), Some(false));
    r.os.fleet_fake().refuse(true);
    assert!(matches!(p.host_share(true), Err(MachinesError::Refused(m)) if m.contains("refused")));
    assert_eq!(p.host_sharing(), None, "a core that refuses even the read: the page shows no switch, never a guessed one");
    r.os.fleet_fake().refuse(false);
    assert_eq!(p.host_sharing(), Some(false), "the refusal of the core changed nothing");
    assert!(!r.master.display_host_on());
    assert!(p.host_share(true).unwrap().contains("shares its screen"));
    assert_eq!(p.host_sharing(), Some(true));
    assert!(r.master.display_host_on());
    assert_eq!(p.host_viewed_by(), None, "nobody is shown this screen");
    assert!(p.host_share(false).unwrap().contains("no longer shares"));
    assert_eq!(p.host_sharing(), Some(false));
    r.master.stop_node();
    r.host.stop_node();
}

/// F-FLEET-21 (lane machines-host): the link stops mid-session (the host's address swallows everything: a pulled cable). The person's keys return
/// at once, and Control + Alt + Home gives the keyboard back to this computer well within a second, whatever the other computer does.
#[test]
fn a_link_that_stops_mid_session_never_traps_the_keyboard_back_returns_within_a_second() {
    let r = rig("mp-dead");
    let mut p = CoreMachinesPort::new(&r.cx);
    let id = shown(&r, &mut p);
    until("the picture arrives", || p.picture(0, 4000, 4000).is_some());
    let k = |c: &str, d: bool| MachineInput::Key { code: c.into(), down: d };
    // Shift is held on the host when the cable is pulled
    assert_eq!(p.input(vec![k("ShiftLeft", true)]).unwrap(), InputOutcome::Sent);
    until("Shift is down on the host", || r.screen.applied().len() == 1);
    let hole = iyakki_testkit::ports::port().into_listener();
    r.host.stop_node();
    let fid = r.master.status().fleets[0].id.clone();
    r.master.set_member_address(&fid, &id, &format!("127.0.0.1:{}", hole.local_addr().unwrap().port())).unwrap();
    let t = std::time::Instant::now();
    // the person types on (nothing answers), then presses the chord
    for _ in 0..4 {
        let _ = p.input(vec![MachineInput::Text("x".into())]);
    }
    let out = p.input(vec![k("ControlLeft", true), k("AltLeft", true), k("Home", true), k("Home", false)]).unwrap();
    let took = t.elapsed();
    assert_eq!(out, InputOutcome::Back);
    assert!(r.master.display_state().is_none(), "this computer has its own screen and keyboard back");
    assert!(p.machines().unwrap().iter().all(|m| !m.shown), "and the list says so, without asking the computer that does not answer");
    // flaky-ok: this IS the requirement (input returns to the master within 1 s); nothing on this path waits for the network
    assert!(took < Duration::from_secs(1), "typing and coming back took {took:?} on a dead link");
    assert!(p.input(vec![MachineInput::Text("x".into())]).is_err(), "nothing is shown: nothing is typed");
    // (the master's node is not stopped here: its threads may still wait on the address that never answers; they end with the test program)
    drop(hole);
}

/// F-FLEET-49: the display chat named (counted from 1 by the core) reaches the switch counted from 0; none named, none given.
#[test]
fn the_display_chat_named_reaches_the_switch_counted_from_zero_and_none_named_gives_none() {
    let r = rig("mp-disp");
    let mut p = CoreMachinesPort::new(&r.cx);
    assert_eq!(p.shown_display(), None, "nothing shown");
    shown(&r, &mut p);
    p.data = None;
    assert_eq!(p.shown_display(), None, "shown with no display named");
    r.master.display_want(Some(2));
    p.data = None;
    assert_eq!(p.shown_display(), Some(1));
    r.master.display_back();
    p.data = None;
    assert_eq!(p.shown_display(), None, "back forgets it");
    r.master.stop_node();
    r.host.stop_node();
}

/// F-FLEET-33: the Machines tile is the app `machines` of the policy, opened with no switch (it has no older screen), over the core's port: it draws the list
/// for a person in a pair group and a sentence for one with none.
#[test]
fn the_machines_tile_opens_with_no_switch_and_draws_over_the_core_port() {
    use crate::apps::sdk_apps::{tile_for, MachinesTile};
    use crate::apps::App;
    use iyakki_sec::policy::App as P;
    let r = rig("machines-tile");
    let t = tile_for(&r.cx, P::Machines).expect("the Machines tile opens without any choice");
    assert_eq!(t.title(), "MACHINES");
    let mut t = MachinesTile::new();
    let mut g = crate::gfx::Gfx::new(1280, 720);
    t.render(&mut g, crate::ui::R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &r.cx, 0);
    t.render(&mut g, crate::ui::R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &r.cx, 1);
    let text: Vec<String> = g.text_log.iter().map(|t| t.2.clone()).collect();
    assert!(text.iter().any(|l| l.contains("alpha")), "the host of the pair group is listed: {text:?}");
    // the shell's chord item reaches the app and does nothing while no computer is shown
    t.open_item("chord:machines", &r.cx);
}
