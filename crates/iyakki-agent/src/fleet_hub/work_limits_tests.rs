//! Fleet work, slices 4 and 6 over the real loopback channel (F-FLEET-27, F-FLEET-29): plans that wait for a person, the kill switch, the
//! limits in words, and a host that drains before an update. The rig is the one of `work_wire_tests`.

use iyakki_work_model::*;

use super::work_wire_tests::{rig, running, said, state, FakeExec, Rig};
use super::*;

fn step(title: &str, deps: &[usize]) -> PlanStep {
    PlanStep { title: title.into(), goal: format!("do {title}"), depends_on: deps.to_vec(), ..Default::default() }
}

fn pump(r: &Rig) {
    for _ in 0..4 {
        r.h1.work_host_tick().unwrap();
        r.master.settle();
        r.h1.settle();
    }
}

fn ran(e: &FakeExec) -> Vec<String> {
    e.runs().into_iter().map(|r| r.0).collect()
}

#[test]
fn a_plan_waits_for_a_person_then_runs_in_order_and_a_failure_stops_only_what_needs_it() {
    let r = rig("plan");
    let words = r.master.work_plan_propose("p", "ship it", &[step("build", &[]), step("test", &[0]), step("publish", &[1]), step("docs", &[0])]).unwrap();
    assert!(words.contains("waits for a person"), "{words}");
    assert!(said(&r, "work.plan.propose id=p items=4"));
    pump(&r);
    assert!(ran(&r.e1).is_empty(), "nothing in a proposed plan runs");
    assert!(r.master.work_status("p-1").is_err(), "and no item exists yet");
    // the master's person accepts: the first item runs on the host that asks for work
    r.master.work_plan_accept("p").unwrap();
    assert!(said(&r, "work.plan.accept id=p"));
    pump(&r);
    assert_eq!(ran(&r.e1), ["p-1"]);
    r.e1.say(ExecEvent::Done { work: WorkId::new("p-1"), result: super::work_wire_tests::result(1) });
    pump(&r);
    assert!(ran(&r.e1).contains(&"p-2".to_string()), "{:?}", ran(&r.e1));
    r.e1.say(ExecEvent::Failed { work: WorkId::new("p-2"), words: "3 tests failed".into(), retryable: false });
    pump(&r);
    let shown = r.master.work_plan_show("p").unwrap();
    assert!(shown.contains("p-3") && shown.contains("failed") && shown.contains("blocked"), "{shown}");
    assert_eq!(state(&r, "p-3"), ItemState::Blocked);
    assert!(ran(&r.e1).contains(&"p-4".to_string()), "the sibling branch still runs");
    assert!(r.master.work_plan_show("").unwrap().contains("p"), "the list of plans");
}

#[test]
fn a_plan_with_a_cycle_is_refused_with_a_sentence_and_a_rejected_plan_never_runs() {
    let r = rig("plancycle");
    let e = r.master.work_plan_propose("c", "loop", &[step("a", &[1]), step("b", &[0])]).unwrap_err();
    assert!(e.contains("cycle"), "{e}");
    r.master.work_plan_propose("q", "no", &[step("x", &[])]).unwrap();
    r.master.work_plan_reject("q").unwrap();
    pump(&r);
    assert!(ran(&r.e1).is_empty());
    assert!(r.master.work_plan_accept("q").unwrap_err().contains("rejected"));
    assert!(r.h1.work_plan_propose("z", "t", &[step("x", &[])]).unwrap_err().contains("not the master"));
}

#[test]
fn the_kill_switch_ends_every_lease_at_once_is_audited_and_needs_nothing_to_switch_on() {
    let r = rig("kill");
    running(&r, "w1");
    let said_on = r.master.work_kill(true).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(said_on.contains("1 lease"), "{said_on}");
    assert!(said(&r, "work.kill on=true leases=1"));
    assert!(r.e1.halts.lock().unwrap().contains(&"w1".to_string()), "the host was told to stop");
    assert_eq!(state(&r, "w1"), ItemState::Queued, "no blame on the item");
    assert!(r.master.work_limits_text().unwrap().contains("kill switch is ON"));
    // nothing is handed out while it is on, not even to a host that asks
    pump(&r);
    assert_eq!(r.e1.runs().len(), 1, "no second run began");
    assert!(r.master.work_kill(true).unwrap().contains("already"), "switching on twice is harmless");
    let off = r.master.work_kill(false).unwrap();
    assert!(off.contains("off"), "{off}");
    assert!(said(&r, "work.kill on=false"));
    pump(&r);
    assert_eq!(r.e1.runs().len(), 2, "after switching off the item is handed out again");
}

#[test]
fn limits_are_set_shown_in_words_and_audited() {
    let r = rig("limits");
    let t = r.master.work_limits_set(Some(QuietRule::PauseRunning), Some(Some(250))).unwrap();
    assert!(t.contains("250 cents") && t.contains("Quiet hours are ON") && t.contains("paused"), "{t}");
    assert!(said(&r, "work.limits quiet=on rule=pause_running"));
    assert!(said(&r, "work.limits fleet_cap=250"));
    let shown = r.master.work_limits_text().unwrap();
    assert_eq!(shown, t);
    let t = r.master.work_limits_set(None, Some(None)).unwrap();
    assert!(t.contains("no cap"), "{t}");
    r.master.work_quiet_off().unwrap();
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are off"));
    assert!(said(&r, "work.limits quiet=off"));
}

#[test]
fn a_host_drains_before_an_update_and_is_ready_only_when_it_holds_nothing() {
    let r = rig("drain");
    running(&r, "w1");
    let d = r.h1.work_drain_for_update().unwrap();
    assert!(!d.ready() && d.holding == 1, "{d:?}");
    assert!(said(&r, "work.drain on=true reason=update holding=1"));
    r.h1.settle();
    r.master.settle();
    // the master sees it draining and hands it nothing new
    r.master.work_assign(WorkSpec::simple("w2")).unwrap();
    pump(&r);
    assert_eq!(ran(&r.e1), ["w1"], "a draining host takes no new item");
    // the work finishes: ready for the update
    r.e1.say(ExecEvent::Done { work: WorkId::new("w1"), result: super::work_wire_tests::result(2) });
    pump(&r);
    let d = r.h1.work_drain_state().unwrap();
    assert!(d.ready(), "{d:?}");
    assert!(r.h1.work_drain_state().unwrap().words().contains("an update may start"));
    // after the update the host takes work again
    r.h1.work_drain_release().unwrap();
    assert!(said(&r, "work.drain on=false reason=update"));
    pump(&r);
    assert_eq!(ran(&r.e1), ["w1", "w2"]);
}

#[test]
fn a_computer_that_is_not_a_work_host_is_always_ready_for_an_update() {
    let r = rig("drainnone");
    let d = r.h2.work_drain_for_update().unwrap();
    assert!(d.ready(), "no work role here: nothing to drain: {d:?}");
    r.h2.work_drain_release().unwrap();
}
