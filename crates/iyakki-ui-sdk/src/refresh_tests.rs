//! F-SDK-343: the host owns the refresh of an app's ports (the plan, the interval, the pause, a push), tested on the pure `Refresher` and through
//! `Host` and the wire, and with proof that an app with no plan sees nothing new.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::UiEvent;
use crate::host::Host;
use crate::look::Look;
use crate::refresh::{Refresh, Refresher, MAX_PORTS, MIN_REFRESH_MS};
use crate::wire::{to_line, Input, Session};

#[test]
fn the_first_heartbeat_refreshes_every_port_and_then_each_one_when_its_time_has_passed() {
    let plan = [Refresh::every("runs", 1000), Refresh::every("scan", 500)];
    let mut r = Refresher::new();
    assert_eq!(r.due(0, &plan, true), vec!["runs", "scan"], "the screen has its data at once");
    assert_eq!(r.due(33, &plan, true), Vec::<&str>::new());
    assert_eq!(r.due(499, &plan, true), Vec::<&str>::new());
    assert_eq!(r.due(500, &plan, true), vec!["scan"]);
    assert_eq!(r.due(1000, &plan, true), vec!["runs", "scan"]);
    assert_eq!(r.due(1250, &plan, true), Vec::<&str>::new());
    assert_eq!(r.due(1500, &plan, true), vec!["scan"]);
}

#[test]
fn a_port_is_never_asked_more_often_than_the_floor_whatever_the_app_wrote() {
    assert_eq!(Refresh::every("p", 0).interval(), u64::from(MIN_REFRESH_MS));
    assert_eq!(Refresh::every("p", 10).interval(), u64::from(MIN_REFRESH_MS));
    assert_eq!(Refresh::every("p", 5000).interval(), 5000);
    let plan = [Refresh::every("p", 1)];
    let mut r = Refresher::new();
    let mut n = 0;
    for t in (0..=2000u64).step_by(33) {
        n += r.due(t, &plan, true).len();
    }
    assert!(n <= 2000 / MIN_REFRESH_MS as usize + 1, "{n} refreshes in two seconds");
    assert!(n >= 7, "{n}");
}

#[test]
fn a_heartbeat_that_comes_late_makes_one_refresh_and_not_a_burst() {
    let plan = [Refresh::every("p", 1000)];
    let mut r = Refresher::new();
    r.due(0, &plan, true);
    assert_eq!(r.due(3_600_000, &plan, true), vec!["p"], "an hour later: once");
    assert_eq!(r.due(3_600_033, &plan, true), Vec::<&str>::new());
}

#[test]
fn nothing_is_due_while_the_pane_is_hidden_and_a_port_overdue_is_refreshed_when_it_is_shown_again() {
    let plan = [Refresh::every("p", 1000)];
    let mut r = Refresher::new();
    assert_eq!(r.due(0, &plan, true), vec!["p"]);
    assert!(r.due(5000, &plan, false).is_empty());
    assert!(r.due(9000, &plan, false).is_empty());
    assert_eq!(r.due(9033, &plan, true), vec!["p"], "shown again: refreshed at once");
    assert_eq!(r.due(9066, &plan, true), Vec::<&str>::new());
    // hidden from the very start: it is still refreshed when first shown
    let mut fresh = Refresher::new();
    assert!(fresh.due(0, &plan, false).is_empty());
    assert_eq!(fresh.due(100, &plan, true), vec!["p"]);
}

#[test]
fn a_port_that_leaves_the_plan_is_forgotten_and_is_refreshed_at_once_when_it_comes_back() {
    let both = [Refresh::every("a", 1000), Refresh::every("b", 1000)];
    let only_a = [Refresh::every("a", 1000)];
    let mut r = Refresher::new();
    r.due(0, &both, true);
    assert_eq!(r.len(), 2);
    assert_eq!(r.due(100, &only_a, true), Vec::<&str>::new());
    assert_eq!(r.len(), 1, "b is forgotten");
    assert_eq!(r.due(200, &both, true), vec!["b"], "back: at once, a keeps its time");
    // an empty plan forgets everything
    assert!(r.due(300, &[], true).is_empty());
    assert!(r.is_empty());
}

#[test]
fn a_port_named_twice_is_refreshed_once_and_the_plan_is_cut_at_the_cap() {
    let mut r = Refresher::new();
    assert_eq!(r.due(0, &[Refresh::every("a", 1000), Refresh::every("a", 250)], true), vec!["a"]);
    let names: Vec<&'static str> = vec!["p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8", "p9", "p10", "p11", "p12", "p13", "p14", "p15", "p16", "p17"];
    let plan: Vec<Refresh> = names.iter().map(|&n| Refresh::every(n, 1000)).collect();
    let mut r = Refresher::new();
    assert_eq!(r.due(0, &plan, true).len(), MAX_PORTS);
}

#[test]
fn a_touched_port_starts_its_time_again() {
    let plan = [Refresh::every("p", 1000)];
    let mut r = Refresher::new();
    r.due(0, &plan, true);
    r.touched("p", 900);
    assert_eq!(r.due(1000, &plan, true), Vec::<&str>::new(), "the push at 900 counts");
    assert_eq!(r.due(1900, &plan, true), vec!["p"]);
    let mut n = Refresher::new();
    n.touched("q", 50);
    assert_eq!(n.len(), 1);
}

type Log = Rc<RefCell<Vec<UiEvent>>>;

/// An app that asks for the ports in `plan` and keeps every event it is given.
struct Poller {
    plan: Rc<RefCell<Vec<Refresh>>>,
    log: Log,
}

impl UiApp for Poller {
    fn id(&self) -> &'static str {
        "poller"
    }
    fn title(&self) -> String {
        "Poller".into()
    }
    fn refresh_plan(&self) -> Vec<Refresh> {
        self.plan.borrow().clone()
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        self.log.borrow_mut().push(ev.clone());
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

fn poller(plan: Vec<Refresh>) -> (Host<Poller>, Rc<RefCell<Vec<Refresh>>>, Log) {
    let log: Log = Rc::default();
    let plan = Rc::new(RefCell::new(plan));
    (Host::new(Poller { plan: plan.clone(), log: log.clone() }, Look::default(), Arrangement::single(300, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default())), plan, log)
}

fn refreshes(log: &Log) -> Vec<&'static str> {
    log.borrow().iter().filter_map(|e| if let UiEvent::Refresh(p) = e { Some(*p) } else { None }).collect()
}

#[test]
fn the_host_tells_the_app_when_a_port_is_due_and_the_app_never_counts_heartbeats() {
    let (mut h, _, log) = poller(vec![Refresh::every("runs", 1000)]);
    // thirty heartbeats a second for three and a bit seconds
    let mut ticks = 0;
    for t in (0..=3100u64).step_by(33) {
        h.tick(t);
        ticks += 1;
    }
    assert_eq!(refreshes(&log).len(), 4, "at 0, then about every second: {:?}", refreshes(&log));
    assert_eq!(log.borrow().iter().filter(|e| matches!(e, UiEvent::Tick)).count(), ticks, "the heartbeat itself is unchanged");
    // the refresh follows the heartbeat that made it due
    let pos = log.borrow().iter().position(|e| matches!(e, UiEvent::Refresh(_))).unwrap();
    assert!(matches!(log.borrow()[pos - 1], UiEvent::Tick));
}

#[test]
fn an_app_with_no_plan_is_sent_no_refresh_and_the_same_events_as_before() {
    let (mut h, _, log) = poller(vec![]);
    for t in (0..=2000u64).step_by(33) {
        h.tick(t);
    }
    assert!(log.borrow().iter().all(|e| matches!(e, UiEvent::Tick)), "only heartbeats: {:?}", log.borrow().iter().take(3).collect::<Vec<_>>());
    assert!(!h.port_ready("runs"), "no plan, no push");
}

#[test]
fn a_hidden_pane_is_not_refreshed_and_a_shown_one_catches_up_with_one_refresh() {
    let (mut h, _, log) = poller(vec![Refresh::every("runs", 500)]);
    h.tick(0);
    assert_eq!(refreshes(&log).len(), 1);
    h.set_active(false);
    assert!(!h.active());
    for t in (33..=5000u64).step_by(33) {
        h.tick(t);
    }
    assert_eq!(refreshes(&log).len(), 1, "nothing while hidden");
    h.set_active(true);
    h.tick(5033);
    assert_eq!(refreshes(&log).len(), 2, "one, not ten");
}

#[test]
fn a_push_tells_the_app_now_restarts_the_timer_and_is_refused_for_an_unknown_port_or_a_hidden_pane() {
    let (mut h, plan, log) = poller(vec![Refresh::every("runs", 1000)]);
    h.tick(0);
    h.tick(900);
    assert!(h.port_ready("runs"));
    assert_eq!(refreshes(&log).len(), 2);
    h.tick(1000);
    assert_eq!(refreshes(&log).len(), 2, "the push at 900 counted as the refresh");
    assert!(!h.port_ready("other"));
    h.set_active(false);
    assert!(!h.port_ready("runs"), "hidden: nothing sent");
    h.set_active(true);
    // the app changes its plan by changing its state
    *plan.borrow_mut() = vec![Refresh::every("scan", 250)];
    h.tick(1033);
    assert_eq!(refreshes(&log).last(), Some(&"scan"));
}

#[test]
fn the_wire_heartbeat_drives_the_refresh_and_a_refresh_is_never_written_to_a_client() {
    let (h, _, log) = poller(vec![Refresh::every("runs", 1000)]);
    let mut s = Session::new(h);
    s.apply("tick 0\ntick 500\ntick 1000\ntick 1100\n").unwrap();
    assert_eq!(refreshes(&log).len(), 2);
    assert_eq!(to_line(&Input::Event(UiEvent::Refresh("runs"))), None, "the host makes it, a client does not send it");
    assert!(crate::wire::parse_line("refresh runs", 1).is_err());
}
