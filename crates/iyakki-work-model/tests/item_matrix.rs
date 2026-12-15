//! The work item's state machine as a matrix: every state x every event, checked against the transition table of
//! docs/development/FLEET-WORK-DESIGN.md section 4.1, which is written out below as data. A cell that the table does not name must change
//! nothing: the event is refused, or it has no effect on that item. The dependency edges (`required`, `optional`, `on_failure`) get the
//! same treatment for a new dependent and for a dependent that wakes up when its upstream ends.

mod common;

use common::*;
use iyakki_work_model::sim::Checker;
use iyakki_work_model::*;

const STATES: &[&str] = &["queued", "blocked_waiting", "blocked_no_host", "leased", "running", "needs_approval", "succeeded", "failed", "cancelled", "expired", "poisoned"];

const EVENTS: &[&str] = &[
    "lease",
    "start",
    "progress",
    "card",
    "approval_yes",
    "approval_no",
    "complete",
    "fail_retry",
    "fail_final",
    "decline",
    "lease_expiry",
    "host_gone",
    "kill",
    "cancel",
    "deadline",
    "budget",
    "retry",
    "host_fits",
    "host_loses_fit",
];

const NOT_FINAL: &[&str] = &["queued", "blocked_waiting", "blocked_no_host", "leased", "running", "needs_approval"];
const LEASED: &[&str] = &["leased", "running", "needs_approval"];

/// The table of design section 4.1: (states it starts from, event, state it ends in, reason word when the table names one).
/// A cell not in the table must leave the item as it was.
const TABLE: &[(&[&str], &str, &str, Option<&str>)] = &[
    (&["queued"], "lease", "leased", None),
    (&["blocked_no_host"], "host_fits", "queued", None),
    (&["queued"], "host_loses_fit", "blocked_no_host", Some("no_host_fits")),
    (&["leased"], "start", "running", None),
    (&["leased"], "decline", "queued", None),
    (&["leased"], "lease_expiry", "queued", None),
    (&["running", "needs_approval"], "lease_expiry", "queued", None),
    (LEASED, "host_gone", "queued", None),
    (LEASED, "kill", "queued", None),
    (&["running"], "progress", "running", None),
    (&["running"], "card", "needs_approval", None),
    (&["needs_approval"], "approval_yes", "running", None),
    (&["running", "needs_approval"], "approval_no", "failed", Some("denied")),
    (&["running"], "complete", "succeeded", None),
    (LEASED, "fail_retry", "queued", None),
    (LEASED, "fail_final", "failed", Some("words")),
    (NOT_FINAL, "cancel", "cancelled", Some("by_person")),
    (NOT_FINAL, "deadline", "expired", Some("deadline")),
    (NOT_FINAL, "budget", "failed", Some("budget")),
    (&["failed", "expired", "poisoned"], "retry", "queued", None),
];

/// The dependency rows of design section 4.1: (edge, the upstream's final state, what the dependent becomes).
const DEP_TABLE: &[(&str, &str, &str)] = &[
    ("required", "succeeded", "queued"),
    ("required", "failed", "blocked:upstream_failed"),
    ("required", "expired", "blocked:upstream_failed"),
    ("required", "poisoned", "blocked:upstream_failed"),
    ("required", "cancelled", "cancelled:upstream_cancelled"),
    ("optional", "succeeded", "queued"),
    ("optional", "failed", "queued"),
    ("optional", "expired", "queued"),
    ("optional", "poisoned", "queued"),
    ("optional", "cancelled", "queued"),
    ("on_failure", "succeeded", "cancelled:not_needed"),
    ("on_failure", "cancelled", "cancelled:not_needed"),
    ("on_failure", "failed", "queued"),
    ("on_failure", "expired", "queued"),
    ("on_failure", "poisoned", "queued"),
];

fn table_row(state: &str, event: &str) -> Option<(&'static str, Option<&'static str>)> {
    let rows: Vec<_> = TABLE.iter().filter(|(from, ev, _, _)| *ev == event && from.contains(&state)).collect();
    assert!(rows.len() <= 1, "the table names {state} x {event} more than once");
    rows.first().map(|(_, _, to, r)| (*to, *r))
}

fn label_of(st: &State, w: &WorkId) -> String {
    let i = &st.items[w];
    match (i.state, &i.reason) {
        (ItemState::Blocked, Reason::WaitingDeps) => "blocked_waiting".into(),
        (ItemState::Blocked, Reason::NoHostFits) => "blocked_no_host".into(),
        (ItemState::Blocked, _) => "blocked_upstream".into(),
        (s, _) => s.word().into(),
    }
}

fn reason_word(r: &Reason) -> &'static str {
    match r {
        Reason::None => "none",
        Reason::WaitingDeps => "waiting_deps",
        Reason::UpstreamFailed(_) => "upstream_failed",
        Reason::UpstreamCancelled(_) => "upstream_cancelled",
        Reason::NotNeeded => "not_needed",
        Reason::NoHostFits => "no_host_fits",
        Reason::Budget => "budget",
        Reason::Denied => "denied",
        Reason::Retries => "retries",
        Reason::VerifyMismatch => "verify_mismatch",
        Reason::ByPerson => "by_person",
        Reason::Deadline => "deadline",
        Reason::HostLost => "host_lost",
        Reason::Words(_) => "words",
    }
}

fn gpu_caps(gpu: bool) -> HostCaps {
    HostCaps { slots: 2, cpus: 8, mem_mb: 16_000, gpu, ..Default::default() }
}

fn spec(id: &str, deadline: u64, poison_after: u32) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    s.requires.gpu = true;
    s.deadline_ticks = deadline;
    s.retry.poison_after = poison_after;
    s
}

fn cfg_for(event: &str) -> Config {
    if event == "deadline" {
        Config { lease_ttl: 100_000, silent_after: 200_000, gone_after: 300_000, ..Config::default() }
    } else {
        Config::default()
    }
}

fn cur(m: &Master, w: &WorkId) -> (String, Fence) {
    let st = m.status(w).unwrap();
    (st.host.map(|h| h.0).unwrap_or_else(|| "a".into()), st.fence.unwrap_or(Fence { term: 1, n: 999_999 }))
}

/// A master in which `w` (id given) is in `state`. Hosts a and b (with a GPU unless `state` is blocked_no_host) join at tick 0.
fn witness(state: &str, id: &str, cfg: Config, deadline: u64, poison_after: u32) -> Master {
    let gpu = state != "blocked_no_host";
    let mut m = Master::new(cfg, Limits::default(), 1, 0);
    join_caps(&mut m, "a", gpu_caps(gpu), 0);
    join_caps(&mut m, "b", gpu_caps(gpu), 0);
    if state == "blocked_waiting" {
        m.assign(spec("up", 0, 3), 0).unwrap();
        m.assign(spec(id, deadline, poison_after).after("up", EdgeKind::Required), 0).unwrap();
    } else {
        m.assign(spec(id, deadline, poison_after), 0).unwrap();
    }
    let w = WorkId::new(id);
    let answer = |m: &mut Master, msg: HostMsg| {
        send(m, "a", msg, 1);
    };
    match state {
        "leased" => {
            want(&mut m, "a", 2, 1);
        }
        "running" | "needs_approval" | "succeeded" | "failed" => {
            want(&mut m, "a", 2, 1);
            let f = m.status(&w).unwrap().fence.unwrap();
            answer(&mut m, HostMsg::Start { work: w.clone(), fence: f });
            if state == "needs_approval" {
                answer(&mut m, HostMsg::NeedsApproval { work: w.clone(), fence: f, card: Card { id: "c1".into(), summary: "may I".into() } });
            }
            if state == "succeeded" {
                answer(&mut m, HostMsg::Complete { work: w.clone(), fence: f, result: result(1) });
            }
            if state == "failed" {
                answer(&mut m, HostMsg::Fail { work: w.clone(), fence: f, words: "the tests failed".into(), retryable: false });
            }
        }
        "cancelled" => {
            m.cancel(&w, 1).unwrap();
        }
        "expired" => {
            m.tick(deadline + 1);
        }
        "poisoned" => {
            want(&mut m, "a", 2, 1);
            let f = m.status(&w).unwrap().fence.unwrap();
            answer(&mut m, HostMsg::Start { work: w.clone(), fence: f });
            m.host_remove(&hid("a"), 2).unwrap();
        }
        _ => {}
    }
    m
}

/// Apply one event to `w`. The budget event is a record (a run budget spent), so it is applied to a copy of the ledger and the copy is
/// returned; every other event goes through the master's own calls and messages.
fn event(m: &mut Master, w: &WorkId, ev: &str) -> Option<State> {
    let (host, fence) = cur(m, w);
    let msg = |s: &mut Master, body: HostMsg| {
        send(s, &host, body, 2);
    };
    match ev {
        "lease" => {
            want(m, "a", 2, 2);
        }
        "start" => msg(m, HostMsg::Start { work: w.clone(), fence }),
        "progress" => msg(m, HostMsg::Progress { work: w.clone(), fence, host_seq: 1, text: "half".into(), pct: 50, cost_cents: 0, tokens: 0 }),
        "card" => msg(m, HostMsg::NeedsApproval { work: w.clone(), fence, card: Card { id: "c1".into(), summary: "may I".into() } }),
        "approval_yes" | "approval_no" => msg(m, HostMsg::ApprovalAnswered { work: w.clone(), fence, card: "c1".into(), approved: ev == "approval_yes" }),
        "complete" => msg(m, HostMsg::Complete { work: w.clone(), fence, result: result(1) }),
        "fail_retry" => msg(m, HostMsg::Fail { work: w.clone(), fence, words: "try again".into(), retryable: true }),
        "fail_final" => msg(m, HostMsg::Fail { work: w.clone(), fence, words: "the tests failed".into(), retryable: false }),
        "decline" => msg(m, HostMsg::Decline { work: w.clone(), fence, words: "not mine".into() }),
        "lease_expiry" => {
            m.tick(40);
        }
        "host_gone" => {
            m.host_remove(&hid(&host), 2).unwrap();
        }
        "kill" => {
            m.set_kill(true, 2);
        }
        "cancel" => {
            m.cancel(w, 2).unwrap();
        }
        "deadline" => {
            m.tick(51);
        }
        "budget" => {
            let mut recs = m.ledger().to_vec();
            recs.push(Record::BudgetPassed { work: w.clone(), at: 2 });
            return Some(State::replay(&recs).unwrap());
        }
        "retry" => {
            let _ = m.retry(w, 2);
        }
        "host_fits" => join_caps(m, "c", gpu_caps(true), 2),
        "host_loses_fit" => {
            join_caps(m, "a", gpu_caps(false), 2);
            join_caps(m, "b", gpu_caps(false), 2);
        }
        other => panic!("no such event {other}"),
    }
    None
}

#[test]
fn the_table_names_each_cell_once_and_only_states_and_events_the_machine_has() {
    for (from, ev, to, _) in TABLE {
        assert!(EVENTS.contains(ev), "{ev} is not an event of the matrix");
        assert!(STATES.contains(to), "{to} is not a state");
        for f in from.iter() {
            assert!(STATES.contains(f), "{f} is not a state");
        }
    }
    for state in STATES {
        for ev in EVENTS {
            let n = TABLE.iter().filter(|(from, e, _, _)| e == ev && from.contains(state)).count();
            assert!(n <= 1, "{state} x {ev} is named {n} times");
        }
    }
}

#[test]
fn every_state_and_event_pair_does_what_the_table_says_and_nothing_else() {
    let mut cells = 0;
    let mut moved = 0;
    for state in STATES {
        for ev in EVENTS {
            let cfg = cfg_for(ev);
            let deadline = if *ev == "deadline" || *state == "expired" { 50 } else { 0 };
            let poison = if *state == "poisoned" { 1 } else { 3 };
            let mut m = witness(state, "w1", cfg, deadline, poison);
            let w = WorkId::new("w1");
            let before = label_of(m.state(), &w);
            let before_reason = reason_word(&m.state().items[&w].reason);
            assert_eq!(before.as_str(), *state, "the witness for {state} is in {before}");
            let budget_state = event(&mut m, &w, ev);
            let after_state = budget_state.clone().unwrap_or_else(|| m.state().clone());
            let after = label_of(&after_state, &w);
            let after_reason = reason_word(&after_state.items[&w].reason);
            let mut checker = Checker::new();
            for r in m.ledger() {
                checker.observe(r).unwrap_or_else(|e| panic!("{state} x {ev}: the ledger broke an invariant: {e}"));
            }
            if budget_state.is_none() {
                checker.agree(m.state()).unwrap_or_else(|e| panic!("{state} x {ev}: {e}"));
            }
            cells += 1;
            match table_row(state, ev) {
                Some((to, reason)) => {
                    assert_eq!(after, to, "{state} x {ev}: the table says {to}, the item is {after}");
                    if let Some(r) = reason {
                        assert_eq!(after_reason, r, "{state} x {ev}: the table says the reason is {r}");
                    }
                    if after != before {
                        moved += 1;
                    }
                }
                None => {
                    assert_eq!(after, before, "{state} x {ev}: the table names no change, the item moved to {after}");
                    assert_eq!(after_reason, before_reason, "{state} x {ev}: the table names no change of reason");
                }
            }
        }
    }
    assert_eq!(cells, STATES.len() * EVENTS.len());
    assert!(moved >= 25, "only {moved} cells moved: the matrix has to exercise real transitions");
    println!("item matrix: {cells} cells, {moved} of them real transitions");
}

// ------------------------------------------------------------------------------------------------ the dependency edges

/// Drive `w1` (queued, with a dependent `d` already waiting on it) to the final state `to` and say what `d` became.
fn wake(edge: EdgeKind, to: &str) -> String {
    let mut m = witness("queued", "w1", Config::default(), 50, 1);
    let w = WorkId::new("w1");
    m.assign(WorkSpec::simple("d").after("w1", edge), 1).unwrap();
    assert_eq!(label_of(m.state(), &WorkId::new("d")), "blocked_waiting");
    match to {
        "succeeded" => finish(&mut m, "a", "w1", 2),
        "failed" => {
            let g = run(&mut m, "a", "w1", 2);
            fail(&mut m, "a", &g, false, 2);
        }
        "cancelled" => {
            m.cancel(&w, 2).unwrap();
        }
        "expired" => {
            m.tick(51);
        }
        "poisoned" => {
            let _ = run(&mut m, "a", "w1", 2);
            m.host_remove(&hid("a"), 3).unwrap();
        }
        other => panic!("{other}"),
    }
    assert_eq!(label_of(m.state(), &w), to, "the upstream got to {to}");
    dependent_word(&m)
}

fn dependent_word(m: &Master) -> String {
    let d = &m.state().items[&WorkId::new("d")];
    match (d.state, &d.reason) {
        (ItemState::Queued, _) => "queued".into(),
        (ItemState::Blocked, Reason::UpstreamFailed(_)) => "blocked:upstream_failed".into(),
        (ItemState::Blocked, Reason::WaitingDeps) => "blocked:waiting_deps".into(),
        (ItemState::Cancelled, Reason::UpstreamCancelled(_)) => "cancelled:upstream_cancelled".into(),
        (ItemState::Cancelled, Reason::NotNeeded) => "cancelled:not_needed".into(),
        (s, r) => format!("{}:{}", s.word(), reason_word(r)),
    }
}

fn edge(word: &str) -> EdgeKind {
    match word {
        "required" => EdgeKind::Required,
        "optional" => EdgeKind::Optional,
        "on_failure" => EdgeKind::OnFailure,
        other => panic!("{other}"),
    }
}

#[test]
fn a_dependent_that_waits_wakes_up_exactly_as_the_edge_table_says() {
    for (edge_word, up, becomes) in DEP_TABLE {
        let got = wake(edge(edge_word), up);
        assert_eq!(got, *becomes, "{edge_word} edge, upstream {up}");
    }
}

#[test]
fn a_new_dependent_is_classified_by_its_upstream_exactly_as_the_edge_table_says() {
    for (edge_word, up, becomes) in DEP_TABLE {
        let mut m = witness(up, "w1", Config::default(), 50, 1);
        // the dependent arrives after its upstream reached the state already (an expired upstream needs its clock to be past 50)
        m.assign(WorkSpec::simple("d").after("w1", edge(edge_word)), 52).unwrap();
        assert_eq!(dependent_word(&m), *becomes, "a new {edge_word} dependent of an upstream that is {up}");
    }
    // an upstream that has not ended: the dependent waits, whatever the edge
    for edge_word in ["required", "optional", "on_failure"] {
        for up in ["queued", "leased", "running", "needs_approval"] {
            let mut m = witness(up, "w1", Config::default(), 0, 3);
            m.assign(WorkSpec::simple("d").after("w1", edge(edge_word)), 2).unwrap();
            assert_eq!(dependent_word(&m), "blocked:waiting_deps", "{edge_word} dependent of a {up} upstream");
        }
    }
}

#[test]
fn a_person_can_only_send_a_final_item_round_again_and_nothing_else_wakes_it() {
    // every final state reached by the table; a retry from a not-final state is refused and changes nothing
    for state in STATES {
        let mut m = witness(state, "w1", Config::default(), 50, if *state == "poisoned" { 1 } else { 3 });
        let w = WorkId::new("w1");
        let before = m.ledger().len();
        let res = m.retry(&w, 3);
        if matches!(*state, "failed" | "expired" | "poisoned") {
            assert!(res.is_ok(), "{state} can be retried");
            assert_eq!(label_of(m.state(), &w), "queued", "a retried {state} item is queued again");
        } else {
            assert!(res.is_err(), "{state} cannot be retried");
            assert_eq!(m.ledger().len(), before, "a refused retry writes nothing");
        }
    }
}
