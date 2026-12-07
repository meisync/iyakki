//! The chat tools of the Machines switcher (F-FLEET-22): `machines_list` is a free read, `machine_show` and `machine_host` always ask the core
//! (a refusal changes nothing), `machine_back` only returns. Two assistants on two computers pair by the tools alone; the picture and the
//! input between them are the real loopback exchange of `fleet_hub/display.rs`.

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use iyakki_core_api::Os as _;
use crate::agent::{hard_ask, Risk, Tools};
use crate::fleet::{FixedSource, Heartbeat};
use crate::fleet_display::{FakeScreen, LinkState};
use crate::fleet_hub::Hub;
use crate::fleettools::*;

struct NoInner;
impl Tools for NoInner {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, n: &str, _: &Value) -> Result<String, String> {
        Err(format!("inner: {n}"))
    }
    fn describe(&self, _: &str, _: &Value) -> String {
        String::new()
    }
}

pub(crate) struct Side {
    pub(crate) api: FleetApi,
    pub(crate) fake: Arc<iyakki_core_fake::FakeOs>,
    pub(crate) lines: Arc<Mutex<Vec<String>>>,
    pub(crate) tools: FleetTools,
}

fn hb() -> Heartbeat {
    Heartbeat { disk_free_mb: 1, disk_total_mb: 2, cpu_load_pct: 3, cpus: 4, mem_used_pct: 5, mem_total_mb: 6, tasks_running: 0, models: vec![], battery_pct: None }
}

fn side(tag: &str) -> Side {
    let hub = Arc::new(Hub::load(&crate::testdir::outside_project("fleetmach", tag)).unwrap());
    hub.set_bind("127.0.0.1:0");
    let fake = Arc::new(iyakki_core_fake::FakeOs::new());
    let lines = Arc::new(Mutex::new(vec![]));
    let l2 = lines.clone();
    let api = FleetApi::new(hub, fake.fleet(), Arc::new(FixedSource(hb())), Arc::new(move |w, d| l2.lock().unwrap().push(format!("{w} {d}"))));
    let tools = FleetTools::new(Arc::new(NoInner), api.clone());
    Side { api, fake, lines, tools }
}

pub(crate) fn call(s: &Side, name: &str, a: Value) -> Result<String, String> {
    s.tools.call(name, &a)
}

/// `a` (alpha, the mini PC) and `b` (bravo, the master) are paired by the tools and know each other's address.
pub(crate) fn paired(tag: &str) -> (Side, Side, Arc<FakeScreen>) {
    let (a, b) = (side(&format!("{tag}a")), side(&format!("{tag}b")));
    call(&a, PAIR, json!({"action": "create", "name": "lab", "my_name": "alpha"})).unwrap();
    let offer = call(&a, PAIR, json!({"action": "offer"})).unwrap();
    let code: String = offer.split("Join code ").nth(1).unwrap().chars().take(11).collect();
    let addr = a.api.hub.listening().unwrap().to_string();
    call(&b, PAIR, json!({"action": "join", "address": addr, "code": code, "my_name": "bravo"})).unwrap();
    call(&a, PAIR, json!({"action": "approve"})).unwrap();
    call(&b, PAIR, json!({"action": "accept"})).unwrap();
    a.api.hub.settle();
    for _ in 0..2 {
        a.api.hub.heartbeat_tick(&FixedSource(hb()));
        b.api.hub.heartbeat_tick(&FixedSource(hb()));
    }
    let screen = Arc::new(FakeScreen::new(64, 48));
    a.api.hub.display_attach(screen.clone(), screen.clone());
    (a, b, screen)
}

#[test]
fn machines_list_is_a_free_read_with_a_state_in_words_for_each_computer() {
    let (a, b, _) = paired("ls");
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, MACHINES_LIST, json!({})).unwrap_err().contains("refused"), "the core may refuse even a read, and then nothing is listed");
    b.fake.fleet_fake().refuse(false);
    let t = call(&b, MACHINES_LIST, json!({})).unwrap();
    assert!(t.contains("alpha") && t.contains(": up"), "{t}");
    assert!(t.contains("bravo") && t.contains("this computer"), "the master itself is listed too: {t}");
    assert!(t.contains("No other computer is shown"), "{t}");
    let calls = b.fake.fleet_fake().calls().join(" ");
    assert!(calls.contains("read(") && !calls.contains("manage("), "{calls}");
    let rows = b.api.machines().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.me && r.name == "bravo") && rows.iter().any(|r| !r.me && r.name == "alpha" && !r.shown));
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}

#[test]
fn machine_show_asks_first_waits_for_the_host_person_and_shows_the_screen_once_approved() {
    let (a, b, screen) = paired("sh");
    // a refusal at the core shows nothing and asks nothing of the host
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap_err().contains("refused"));
    assert!(b.api.hub.display_state().is_none() && a.api.hub.display_requests().is_empty());
    b.fake.fleet_fake().refuse(false);
    // the host does not share yet: said plainly
    let e = call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap_err();
    assert!(e.contains("does not share its screen"), "{e}");
    // the host's person takes the role (asks), the master asks again and waits
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, MACHINE_HOST, json!({"action": "on"})).unwrap_err().contains("refused"));
    assert!(!a.api.hub.display_host_on());
    a.fake.fleet_fake().refuse(false);
    call(&a, MACHINE_HOST, json!({"action": "on"})).unwrap();
    let w = call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap();
    assert!(w.contains("has to approve"), "{w}");
    let list = call(&a, MACHINE_HOST, json!({"action": "list"})).unwrap();
    assert!(list.contains("Waiting for your approval: bravo"), "{list}");
    // the card on the host shows the name and the fingerprint
    let card = a.tools.preview(MACHINE_HOST, &json!({"action": "approve", "request": "bravo"})).unwrap();
    assert!(card.contains("bravo") && card.contains(&crate::fleet::fingerprint(&b.api.hub.my_id())), "{card}");
    call(&a, MACHINE_HOST, json!({"action": "approve", "request": "bravo"})).unwrap();
    assert!(a.fake.fleet_fake().calls().iter().any(|c| c.starts_with("manage(let bravo [")), "{:?}", a.fake.fleet_fake().calls());
    let ok = call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap();
    assert!(ok.contains("Showing alpha") && ok.contains("Control + Alt + Home"), "{ok}");
    for _ in 0..6 {
        b.api.hub.display_poll();
    }
    assert_eq!(b.api.hub.display_picture().unwrap().rgba, screen.picture());
    let list = call(&b, MACHINES_LIST, json!({})).unwrap();
    assert!(list.contains("shown on this computer now") && list.contains("Showing alpha"), "{list}");
    // back never asks
    let asks = |s: &Side| s.fake.fleet_fake().calls().iter().filter(|c| !c.starts_with("record")).count();
    let before = asks(&b);
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, MACHINE_BACK, json!({})).unwrap().contains("own screen"));
    assert_eq!(b.api.hub.display_state(), None);
    assert_eq!(asks(&b), before, "returning asks nothing (it only writes an access-log line)");
    b.fake.fleet_fake().refuse(false);
    // withdrawing the approval asks, and ends it
    call(&a, MACHINE_HOST, json!({"action": "revoke", "request": "bravo"})).unwrap();
    assert!(a.api.hub.display_approved().is_empty());
    let all = format!("{:?}{:?}", a.lines.lock().unwrap(), b.lines.lock().unwrap());
    assert!(all.contains("display.view.request") && all.contains("display.view.approved") && all.contains("display.view.start") && all.contains("display.view.stop"), "{all}");
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}

#[test]
fn an_unknown_or_own_computer_is_said_plainly_and_nothing_is_asked() {
    let (a, b, _) = paired("nm");
    let before = b.fake.fleet_fake().calls().len();
    assert!(call(&b, MACHINE_SHOW, json!({"who": "nobody"})).unwrap_err().contains("no other computer"));
    assert!(call(&b, MACHINE_SHOW, json!({"who": "bravo"})).unwrap_err().contains("no other computer"), "this computer is not an option");
    assert_eq!(b.fake.fleet_fake().calls().len(), before + 2, "only the two reads of the lookups");
    assert!(call(&a, MACHINE_HOST, json!({"action": "dance"})).unwrap_err().contains("action is one of"));
    assert!(call(&a, MACHINE_HOST, json!({"action": "approve", "request": "ghost"})).unwrap_err().contains("nobody waits"));
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}

#[test]
fn the_machine_tools_are_listed_two_ask_and_are_hard_asks_so_auto_mode_asks_too() {
    let a = side("defs");
    let defs = a.tools.defs();
    let ours: Vec<_> = defs.iter().filter(|d| is_machine_tool(&d.spec.name)).collect();
    assert_eq!(ours.len(), 4);
    for d in &ours {
        let asks = matches!(d.spec.name.as_str(), MACHINE_SHOW | MACHINE_HOST);
        assert_eq!(d.risk == Risk::Ask, asks, "{}", d.spec.name);
        assert_eq!(hard_ask(&d.spec.name, &json!({"action": "on"})).is_some(), asks, "{} hard ask", d.spec.name);
    }
    assert_eq!(crate::toolblock::group_of("machines_list"), crate::toolblock::Group::Machine);
    assert!(a.tools.describe(MACHINE_SHOW, &json!({"who": "alpha"})).contains("alpha"));
    let _ = LinkState::Live;
}

// ------------------------------------------------------------------------------------------------ what the Machines screen is handed (F-FLEET-22, slice 4b)

use crate::fleet_display::{InputEvent, Rect};
use iyakki_shared::fleetdisplay::MachineAct;

/// The host takes the role, the master asks, the host approves: `b` shows `a` (live).
fn live_pair(tag: &str) -> (Side, Side, Arc<FakeScreen>) {
    let (a, b, screen) = paired(tag);
    call(&a, MACHINE_HOST, json!({"action": "on"})).unwrap();
    assert!(call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap().contains("has to approve"));
    call(&a, MACHINE_HOST, json!({"action": "approve", "request": "bravo"})).unwrap();
    assert!(call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap().starts_with("Showing"));
    (a, b, screen)
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if f() { Ok(()) } else { Err(format!("never happened: {what}")) });
}

#[test]
fn the_screen_reads_the_computers_the_waiting_requests_and_the_link_in_one_free_call() {
    let (a, b, _) = paired("md");
    let before = b.fake.fleet_fake().calls().len();
    let d = b.api.machines_data().unwrap();
    // a free read: it asks the core to read, never to manage
    let calls = b.fake.fleet_fake().calls()[before..].join(" ");
    assert!(calls.contains("read(") && !calls.contains("manage("), "{calls}");
    assert_eq!(d.machines.len(), 2);
    assert!(d.machines.iter().any(|m| m.me && m.name == "bravo") && d.machines.iter().any(|m| !m.me && m.state == "up"));
    assert!(!d.host_on && d.requests.is_empty() && d.link_words.contains("No other computer"), "{d:?}");
    call(&a, MACHINE_HOST, json!({"action": "on"})).unwrap();
    call(&b, MACHINE_SHOW, json!({"who": "alpha"})).unwrap();
    let h = a.api.machines_data().unwrap();
    assert!(h.host_on);
    assert_eq!(h.requests.len(), 1, "the card on the host's own screen has something to show");
    assert_eq!((h.requests[0].name.as_str(), h.requests[0].fingerprint.len() > 4), ("bravo", true));
    b.fake.fleet_fake().refuse(true);
    assert!(b.api.machines_data().unwrap_err().contains("refused"));
}

#[test]
fn every_state_change_of_the_screen_asks_the_core_first_and_a_refusal_changes_nothing_and_back_never_asks() {
    let (a, b, _) = paired("act");
    // the host's person: role, approval
    a.fake.fleet_fake().refuse(true);
    assert!(a.api.machines_act(MachineAct::HostOn(true)).unwrap_err().contains("refused"));
    assert!(!a.api.hub.display_host_on());
    a.fake.fleet_fake().refuse(false);
    assert!(a.api.machines_act(MachineAct::HostOn(true)).unwrap().contains("shares its screen"));
    // the master's person
    b.fake.fleet_fake().refuse(true);
    assert!(b.api.machines_act(MachineAct::Show("alpha".into())).unwrap_err().contains("refused"));
    assert!(a.api.hub.display_requests().is_empty(), "a refused ask sends nothing to the host");
    b.fake.fleet_fake().refuse(false);
    assert!(b.api.machines_act(MachineAct::Show("alpha".into())).unwrap().contains("has to approve"));
    a.fake.fleet_fake().refuse(true);
    assert!(a.api.machines_act(MachineAct::Approve("bravo".into())).unwrap_err().contains("refused"));
    assert!(a.api.hub.display_approved().is_empty());
    a.fake.fleet_fake().refuse(false);
    assert!(a.api.machines_act(MachineAct::Approve("bravo".into())).unwrap().contains("may now view"));
    assert!(b.api.machines_act(MachineAct::Show("alpha".into())).unwrap().starts_with("Showing"));
    // back never asks: even a refusing core lets the person return
    b.fake.fleet_fake().refuse(true);
    assert!(b.api.machines_act(MachineAct::Back).unwrap().contains("Back on"));
    assert!(b.api.hub.display_state().is_none());
    b.fake.fleet_fake().refuse(false);
    a.fake.fleet_fake().refuse(true);
    assert!(a.api.machines_act(MachineAct::Revoke("bravo".into())).unwrap_err().contains("refused"));
    a.fake.fleet_fake().refuse(false);
    assert!(a.api.machines_act(MachineAct::Revoke("bravo".into())).unwrap().contains("may no longer"));
}

#[test]
fn a_picture_comes_only_when_it_changed_is_cut_to_the_size_asked_and_a_lease_keeps_the_pull_thread_alive() {
    let (_a, b, screen) = live_pair("pic");
    until("the picture arrives by itself while the screen reads", || b.api.machines_picture(0, 4000, 4000).unwrap().is_some_and(|p| p.w == 64 && p.h == 48));
    assert!(b.api.hub.display_poller_running(), "reading the picture is looking: the thread runs");
    let p = b.api.machines_picture(0, 4000, 4000).unwrap().unwrap();
    assert_eq!(iyakki_shared::b64::b64_decode(&p.rgba_b64).unwrap(), screen.picture());
    assert!(b.api.machines_picture(p.seq, 4000, 4000).unwrap().is_none(), "nothing new: nothing sent");
    let small = b.api.machines_picture(0, 32, 24).unwrap().unwrap();
    assert_eq!((small.w, small.h), (32, 24));
    assert_eq!((small.src_w, small.src_h), (64, 48), "the pointer is mapped through the real size");
    assert_eq!(iyakki_shared::b64::b64_decode(&small.rgba_b64).unwrap().len(), 32 * 24 * 4);
    screen.paint(Rect { x: 0, y: 0, w: 8, h: 8 }, [9, 9, 9, 255]);
    until("a change arrives with a new number", || b.api.machines_picture(p.seq, 4000, 4000).unwrap().is_some_and(|q| q.seq > p.seq));
    // the view is closed: the thread ends at once
    b.api.machines_act(MachineAct::Lease(0)).unwrap();
    until("the thread ended", || !b.api.hub.display_poller_running());
}

#[test]
fn input_goes_through_one_door_to_the_shown_computer_and_what_is_typed_is_in_no_audit_line() {
    let (a, b, screen) = live_pair("snd");
    let canary = "hunter2-canary";
    b.api.machines_send(vec![InputEvent::Text(canary.into()), InputEvent::Key { code: "Enter".into(), down: true }]).unwrap();
    // the screen's door never waits for the network: a thread of the view delivers what was typed, in order
    until("both events reach the shown computer", || screen.applied().len() == 2);
    for s in [&a, &b] {
        assert!(!s.lines.lock().unwrap().join("\n").contains(canary));
    }
    b.api.machines_act(MachineAct::Back).unwrap();
    assert!(b.api.machines_send(vec![InputEvent::Text("x".into())]).unwrap_err().contains("no view"));
    assert_eq!(screen.applied().len(), 2, "nothing is typed on a computer that is not shown");
}

#[test]
fn a_small_preview_of_a_computer_comes_through_the_switcher_call_and_is_cut_to_the_limit() {
    let (_a, b, screen) = live_pair("prv");
    screen.set_secret(vec![Rect { x: 0, y: 0, w: 64, h: 48 }], false);
    // the first ask returns at once (the picture is fetched in the background) and says so in words
    until("the small picture arrives", || b.api.machines_preview("alpha", 80, 50).is_ok());
    let p = b.api.machines_preview("alpha", 80, 50).unwrap();
    assert!(p.w <= 64 && p.h <= 48 && p.w > 0);
    let px = iyakki_shared::b64::b64_decode(&p.rgba_b64).unwrap();
    assert!(px.chunks(4).all(|c| c == [0, 0, 0, 255]), "a protected field is black in the preview");
    assert!(b.api.machines_preview("nobody", 80, 50).is_err());
}
