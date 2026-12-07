//! The work item's state machine and the lease with its fencing token, through the master's own calls.

mod common;
use common::*;
use iyakki_work_model::*;

#[test]
fn an_item_walks_queued_leased_running_succeeded() {
    let mut m = master();
    join(&mut m, "a", 2, 1);
    assert_eq!(m.assign(WorkSpec::simple("w1"), 2).unwrap(), wid("w1"));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    let g = want(&mut m, "a", 2, 3);
    assert_eq!(g.len(), 1);
    assert_eq!(state_of(&m, "w1"), ItemState::Leased);
    assert_eq!(start(&mut m, "a", &g[0], 4), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Running);
    assert_eq!(complete(&mut m, "a", &g[0], result(7), 5), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Succeeded);
    let st = m.status(&wid("w1")).unwrap();
    assert_eq!(st.result.unwrap().digest, digest(7));
    assert_eq!(st.attempts, 1);
    assert!(st.host.is_none(), "a finished item holds no lease");
}

#[test]
fn assign_is_idempotent_and_a_changed_spec_under_the_same_id_is_refused() {
    let mut m = master();
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    let n = m.ledger().len();
    assert_eq!(m.assign(WorkSpec::simple("w1"), 2).unwrap(), wid("w1"));
    assert_eq!(m.ledger().len(), n, "the second assign wrote nothing");
    let mut other = WorkSpec::simple("w1");
    other.goal = "something else".into();
    assert_eq!(m.assign(other, 3).unwrap_err().code, ErrorCode::IdemConflict);
    // the same idempotency key under a new id: the first item is the answer
    let mut again = WorkSpec::simple("w2");
    again.idem_key = IdemKey::new("w1");
    again.title = "w1".into();
    assert_eq!(m.assign(again, 4).unwrap(), wid("w1"));
    assert_eq!(m.state().items.len(), 1);
    // and with other content it is a conflict, not a silent second item
    let mut clash = WorkSpec::simple("w3");
    clash.idem_key = IdemKey::new("w1");
    assert_eq!(m.assign(clash, 5).unwrap_err().code, ErrorCode::IdemConflict);
}

#[test]
fn a_stale_fence_can_never_complete_after_a_re_lease() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let ga = run(&mut m, "a", "w1", 1);
    // a goes quiet; the lease runs out on the master's own timer
    let ttl = m.config().lease_ttl;
    send(&mut m, "b", HostMsg::Renew { leases: vec![] }, 1 + ttl);
    m.tick(1 + ttl + 1);
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    // (the item was lost once while it ran, so it waits out its backoff first)
    assert!(want(&mut m, "b", 1, 1 + ttl + 2).is_empty());
    let ttl = ttl + 10;
    let gb = want(&mut m, "b", 1, 1 + ttl + 2);
    assert_eq!(gb.len(), 1);
    assert!(gb[0].fence > ga.fence, "a new lease has a larger fence");
    // a wakes up and reports: refused, and nothing changes
    let before = m.state().clone();
    assert_eq!(complete(&mut m, "a", &ga, result(1), 1 + ttl + 3), Some(Verdict::Stale));
    assert_eq!(fail(&mut m, "a", &ga, true, 1 + ttl + 3), Some(Verdict::Stale));
    assert_eq!(start(&mut m, "a", &ga, 1 + ttl + 3), Some(Verdict::Stale));
    assert_eq!(m.state().items, before.items);
    assert_eq!(start(&mut m, "b", &gb[0], 1 + ttl + 4), Some(Verdict::Accepted));
    assert_eq!(complete(&mut m, "b", &gb[0], result(2), 1 + ttl + 5), Some(Verdict::Accepted));
    assert_eq!(complete(&mut m, "a", &ga, result(1), 1 + ttl + 6), Some(Verdict::Stale));
    assert_eq!(m.status(&wid("w1")).unwrap().result.unwrap().digest, digest(2));
}

#[test]
fn a_host_cannot_use_another_hosts_fence() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let ga = run(&mut m, "a", "w1", 1);
    assert_eq!(complete(&mut m, "b", &ga, result(9), 2), Some(Verdict::Stale));
    assert_eq!(state_of(&m, "w1"), ItemState::Running);
}

#[test]
fn a_duplicate_complete_is_answered_duplicate_and_writes_nothing() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    assert_eq!(complete(&mut m, "a", &g, result(3), 2), Some(Verdict::Accepted));
    let n = m.ledger().len();
    assert_eq!(complete(&mut m, "a", &g, result(3), 3), Some(Verdict::Duplicate));
    assert_eq!(m.ledger().len(), n);
    // the same lease with another result is not a duplicate: it is refused and the first result stays
    assert_eq!(complete(&mut m, "a", &g, result(4), 4), Some(Verdict::Stale));
    assert_eq!(m.status(&wid("w1")).unwrap().result.unwrap().digest, digest(3));
    // a duplicate start of a running lease is a duplicate too
    m.assign(WorkSpec::simple("w2"), 5).unwrap();
    let g2 = run(&mut m, "a", "w2", 6);
    assert_eq!(start(&mut m, "a", &g2, 7), Some(Verdict::Duplicate));
}

#[test]
fn renew_keeps_a_lease_and_a_missed_renew_requeues_the_item() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let ttl = m.config().lease_ttl;
    let mut now = 1;
    for _ in 0..10 {
        now += ttl - 1;
        let outs = renew(&mut m, "a", &[&g], now);
        assert!(matches!(&outs[0].1, MasterMsg::RenewAck { live, stale, .. } if live.len() == 1 && stale.is_empty()));
        m.tick(now);
        assert_eq!(state_of(&m, "w1"), ItemState::Running);
    }
    m.tick(now + ttl + 1);
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    let outs = renew(&mut m, "a", &[&g], now + ttl + 2);
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { live, stale, .. } if live.is_empty() && stale.len() == 1), "the old lease is named stale: {outs:?}");
}

#[test]
fn expiry_before_start_costs_nothing_and_the_third_loss_while_running_poisons() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let ttl = m.config().lease_ttl;
    let mut now = 1;
    // offered, never started, three times: still fine
    for _ in 0..3 {
        assert_eq!(want(&mut m, "a", 1, now).len(), 1);
        now += ttl + 1;
        send(&mut m, "a", HostMsg::Renew { leases: vec![] }, now);
        m.tick(now);
        assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    }
    assert_eq!(m.state().items[&wid("w1")].lost, 0);
    for round in 1..=3 {
        now += 100; // past any backoff
        send(&mut m, "a", HostMsg::Renew { leases: vec![] }, now);
        run(&mut m, "a", "w1", now);
        now += ttl + 1;
        send(&mut m, "a", HostMsg::Renew { leases: vec![] }, now);
        m.tick(now);
        assert_eq!(m.state().items[&wid("w1")].lost, round);
    }
    assert_eq!(state_of(&m, "w1"), ItemState::Poisoned);
    now += 100;
    assert!(want(&mut m, "a", 1, now).is_empty(), "a poisoned item is offered to nobody");
}

#[test]
fn a_retryable_failure_requeues_with_backoff_until_the_attempts_run_out() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    let mut s = WorkSpec::simple("w1");
    s.retry = RetryPolicy { max_attempts: 2, backoff_ticks: 10, poison_after: 3 };
    m.assign(s, 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    assert_eq!(fail(&mut m, "a", &g, true, 2), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert!(want(&mut m, "a", 1, 5).is_empty(), "not before the backoff");
    let g2 = run(&mut m, "a", "w1", 12);
    assert_eq!(fail(&mut m, "a", &g2, true, 13), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Failed);
    assert_eq!(reason_of(&m, "w1"), Reason::Retries);
    // a failure that is not retryable is final at once, with the host's words
    m.assign(WorkSpec::simple("w2"), 20).unwrap();
    let g3 = run(&mut m, "a", "w2", 21);
    assert_eq!(fail(&mut m, "a", &g3, false, 22), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w2"), ItemState::Failed);
    assert_eq!(reason_of(&m, "w2"), Reason::Words("the tests failed".into()));
}

#[test]
fn needs_approval_keeps_its_card_and_only_the_hosts_answer_moves_it() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let g2 = run(&mut m, "a", "w2", 1);
    let card = Card { id: "c1".into(), summary: "run cargo publish".into() };
    send(&mut m, "a", HostMsg::NeedsApproval { work: wid("w1"), fence: g.fence, card: card.clone() }, 2);
    send(&mut m, "a", HostMsg::NeedsApproval { work: wid("w2"), fence: g2.fence, card: card.clone() }, 2);
    assert_eq!(state_of(&m, "w1"), ItemState::NeedsApproval);
    // nobody is signed in on the host for a long time: the host renews, the master ticks, pauses, suggests, flips quiet hours;
    // the item waits with its card and nothing answers for the person
    let ttl = m.config().lease_ttl;
    let mut now = 2;
    for i in 0..200 {
        now += ttl / 2;
        renew(&mut m, "a", &[&g, &g2], now);
        m.tick(now);
        if i == 50 {
            m.set_quiet(true, now);
            m.suggest(Suggestion { id: "s1".into(), about: wid("w1"), text: "just approve it".into() }, now).unwrap();
        }
    }
    assert_eq!(state_of(&m, "w1"), ItemState::NeedsApproval);
    assert_eq!(m.status(&wid("w1")).unwrap().card, Some(card));
    assert_eq!(m.digest(None).needs_approval, vec![wid("w1"), wid("w2")]);
    // an answer under another fence or from another host is not an answer
    let bad = Fence { term: g.fence.term, n: g.fence.n + 100 };
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("w1"), fence: bad, card: "c1".into(), approved: true }, now)), Some(Verdict::Stale));
    join(&mut m, "b", 1, now);
    assert_eq!(verdict(&send(&mut m, "b", HostMsg::ApprovalAnswered { work: wid("w1"), fence: g.fence, card: "c1".into(), approved: true }, now)), Some(Verdict::Stale));
    assert_eq!(state_of(&m, "w1"), ItemState::NeedsApproval);
    // the person on the host says yes to one and no to the other
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("w1"), fence: g.fence, card: "c1".into(), approved: true }, now)), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Running);
    assert_eq!(m.status(&wid("w1")).unwrap().card, None);
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("w2"), fence: g2.fence, card: "c1".into(), approved: false }, now)), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w2"), ItemState::Failed);
    assert_eq!(reason_of(&m, "w2"), Reason::Denied);
}

#[test]
fn cancel_ends_the_lease_tells_the_host_and_later_messages_are_stale() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let outs = m.cancel(&wid("w1"), 2).unwrap();
    assert!(outs.iter().any(|(h, x)| h == &hid("a") && matches!(x, MasterMsg::Revoke { work, fence, .. } if work == &wid("w1") && *fence == g.fence)));
    assert_eq!(state_of(&m, "w1"), ItemState::Cancelled);
    assert_eq!(reason_of(&m, "w1"), Reason::ByPerson);
    assert_eq!(complete(&mut m, "a", &g, result(1), 3), Some(Verdict::Stale));
    assert_eq!(state_of(&m, "w1"), ItemState::Cancelled);
    // cancelling again is fine and changes nothing; an unknown item is an error with a code
    let n = m.ledger().len();
    assert!(m.cancel(&wid("w1"), 4).unwrap().is_empty());
    assert_eq!(m.ledger().len(), n);
    assert_eq!(m.cancel(&wid("nope"), 4).unwrap_err().code, ErrorCode::UnknownWork);
}

#[test]
fn pause_holds_a_queued_item_and_tells_a_running_one() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2"), 0).unwrap();
    m.pause(&wid("w1"), true, 1).unwrap();
    let g = want(&mut m, "a", 2, 2);
    assert_eq!(g.iter().map(|g| g.work.0.as_str()).collect::<Vec<_>>(), ["w2"]);
    assert_eq!(start(&mut m, "a", &g[0], 3), Some(Verdict::Accepted));
    m.pause(&wid("w2"), true, 4).unwrap();
    let outs = renew(&mut m, "a", &[&g[0]], 5);
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { live, .. } if live[0].2 == Directive::Pause));
    m.pause(&wid("w2"), false, 6).unwrap();
    let outs = renew(&mut m, "a", &[&g[0]], 7);
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { live, .. } if live[0].2 == Directive::Continue));
    m.pause(&wid("w1"), false, 8).unwrap();
    assert_eq!(want(&mut m, "a", 1, 9).len(), 1);
}

#[test]
fn a_deadline_expires_an_item_that_is_not_done_and_revokes_its_lease() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    let mut s = WorkSpec::simple("w1");
    s.deadline_ticks = 20;
    m.assign(s, 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    renew(&mut m, "a", &[&g], 15);
    assert!(m.tick(19).is_empty());
    let outs = m.tick(20);
    assert!(outs.iter().any(|(_, x)| matches!(x, MasterMsg::Revoke { .. })));
    assert_eq!(state_of(&m, "w1"), ItemState::Expired);
    assert_eq!(reason_of(&m, "w1"), Reason::Deadline);
    assert_eq!(complete(&mut m, "a", &g, result(1), 21), Some(Verdict::Stale));
}

#[test]
fn a_runaway_item_is_stopped_by_its_budget() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    let mut s = WorkSpec::simple("cost");
    s.budget.max_cost_cents = 100;
    m.assign(s, 0).unwrap();
    let mut s = WorkSpec::simple("time");
    s.budget.max_run_ticks = 10;
    m.assign(s, 0).unwrap();
    let gc = run(&mut m, "a", "cost", 1);
    let gt = run(&mut m, "a", "time", 1);
    send(&mut m, "a", HostMsg::Progress { work: wid("cost"), fence: gc.fence, host_seq: 1, text: "step 1".into(), pct: 10, cost_cents: 60, tokens: 5 }, 2);
    assert_eq!(state_of(&m, "cost"), ItemState::Running);
    let outs = send(&mut m, "a", HostMsg::Progress { work: wid("cost"), fence: gc.fence, host_seq: 2, text: "step 2".into(), pct: 20, cost_cents: 101, tokens: 9 }, 3);
    assert!(outs.iter().any(|(_, x)| matches!(x, MasterMsg::Revoke { .. })), "the host is told to stop");
    assert_eq!(state_of(&m, "cost"), ItemState::Failed);
    assert_eq!(reason_of(&m, "cost"), Reason::Budget);
    assert_eq!(m.status(&wid("cost")).unwrap().cost_cents, 101);
    renew(&mut m, "a", &[&gt], 9);
    m.tick(10);
    assert_eq!(state_of(&m, "time"), ItemState::Running);
    m.tick(12);
    assert_eq!(state_of(&m, "time"), ItemState::Failed);
    assert_eq!(reason_of(&m, "time"), Reason::Budget);
    // a host's figures cannot overflow the master's sums, however large it claims them
    m.assign(WorkSpec::simple("huge"), 13).unwrap();
    let gh = run(&mut m, "a", "huge", 13);
    send(&mut m, "a", HostMsg::Progress { work: wid("huge"), fence: gh.fence, host_seq: 1, text: String::new(), pct: 250, cost_cents: u64::MAX, tokens: u64::MAX }, 13);
    assert_eq!(fail(&mut m, "a", &gh, true, 14), Some(Verdict::Accepted));
    let gh = run(&mut m, "a", "huge", 30);
    send(&mut m, "a", HostMsg::Progress { work: wid("huge"), fence: gh.fence, host_seq: 1, text: String::new(), pct: 1, cost_cents: 5, tokens: 5 }, 30);
    assert_eq!(m.status(&wid("huge")).unwrap().cost_cents, u64::MAX);
    assert_eq!(m.digest(None).cost_cents, u64::MAX);
    assert_eq!(complete(&mut m, "a", &gh, result(1), 31), Some(Verdict::Accepted));
}

#[test]
fn the_fleet_cost_cap_stops_new_leases_and_says_so() {
    let mut m = master_with(Config { fleet_cost_cap_cents: 50, ..Config::default() });
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    send(&mut m, "a", HostMsg::Progress { work: wid("w1"), fence: g.fence, host_seq: 1, text: String::new(), pct: 0, cost_cents: 50, tokens: 0 }, 2);
    m.assign(WorkSpec::simple("w2"), 2).unwrap();
    assert!(want(&mut m, "a", 1, 3).is_empty());
    let d = m.digest(None);
    assert!(d.over_budget);
    assert_eq!(d.cost_cents, 50);
    assert_eq!(d.counts["queued"], 1, "the item waits; it is not failed");
}

#[test]
fn a_decline_in_words_sends_the_item_elsewhere_and_never_back() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = want(&mut m, "a", 1, 1);
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::Decline { work: wid("w1"), fence: g[0].fence, words: "my disk is nearly full".into() }, 2)), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert!(want(&mut m, "a", 1, 3).is_empty(), "not offered to the host that declined");
    let gb = want(&mut m, "b", 1, 4);
    assert_eq!(gb.len(), 1);
    send(&mut m, "b", HostMsg::Decline { work: wid("w1"), fence: gb[0].fence, words: "no".into() }, 5);
    assert_eq!(state_of(&m, "w1"), ItemState::Blocked);
    assert_eq!(reason_of(&m, "w1"), Reason::NoHostFits);
    // a new host that fits unblocks it
    join(&mut m, "c", 1, 6);
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert_eq!(want(&mut m, "c", 1, 7).len(), 1);
}

#[test]
fn progress_has_rising_numbers_drops_repeats_cuts_long_text_and_watch_resumes_by_cursor() {
    let mut m = Master::new(Config::default(), Limits { max_events: 12, keep_progress: 3, max_text: 16 }, 1, 0);
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let p = |seq: u64, text: &str| HostMsg::Progress { work: wid("w1"), fence: g.fence, host_seq: seq, text: text.into(), pct: seq as u8, cost_cents: seq, tokens: 0 };
    send(&mut m, "a", p(1, "one"), 2);
    send(&mut m, "a", p(2, "two"), 2);
    let n = m.ledger().len();
    send(&mut m, "a", p(2, "two again"), 2);
    send(&mut m, "a", p(1, "one late"), 2);
    assert_eq!(m.ledger().len(), n, "a repeated or late progress message writes nothing");
    send(&mut m, "a", p(3, "a text that is much longer than sixteen bytes"), 3);
    let w = m.watch(0, 100);
    let seqs: Vec<u64> = w.events.iter().filter(|e| e.work == wid("w1")).map(|e| e.seq).collect();
    assert!(seqs.windows(2).all(|p| p[0] < p[1]), "per-item numbers rise: {seqs:?}");
    assert!(w.events.windows(2).all(|p| p[0].cursor < p[1].cursor));
    assert!(matches!(&w.events.last().unwrap().what, EventKind::Progress { text, cut: true, .. } if text.len() <= 16));
    assert!(!w.compacted);
    // resume from a cursor: only what is newer
    let mid = w.events[2].cursor;
    let w2 = m.watch(mid, 100);
    assert!(w2.events.iter().all(|e| e.cursor > mid));
    assert_eq!(w2.next, w.next);
    // a page limit
    let w3 = m.watch(0, 2);
    assert_eq!(w3.events.len(), 2);
    assert_eq!(w3.next, w3.events[1].cursor);
    // many more progress lines: only the last three of the item are kept, state changes stay
    for s in 4..40 {
        send(&mut m, "a", p(s, "tick"), 4);
    }
    let w = m.watch(0, 100);
    assert_eq!(w.events.iter().filter(|e| matches!(e.what, EventKind::Progress { .. })).count(), 3);
    assert!(w.events.iter().any(|e| matches!(e.what, EventKind::State { state: ItemState::Running, .. })));
    assert!(w.events.len() <= 12);
    assert_eq!(m.status(&wid("w1")).unwrap().pct, 39);
    // enough state changes to push the oldest out: an old cursor is told to read status first
    for i in 0..10 {
        m.assign(WorkSpec::simple(&format!("x{i}")), 5).unwrap();
    }
    let w = m.watch(1, 100);
    assert!(w.compacted, "the watcher is told its cursor is older than what is kept");
    assert!(m.watch(w.next, 100).events.is_empty());
}

#[test]
fn the_kill_switch_ends_every_lease_without_blame_and_quiet_hours_hold_back_new_ones() {
    let mut m = master();
    join(&mut m, "a", 3, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let outs = m.set_kill(true, 2);
    assert!(outs.iter().any(|(_, x)| matches!(x, MasterMsg::Revoke { .. })));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert_eq!(m.state().items[&wid("w1")].lost, 0);
    assert!(want(&mut m, "a", 3, 3).is_empty());
    assert_eq!(complete(&mut m, "a", &g, result(1), 3), Some(Verdict::Stale));
    assert!(m.digest(None).killed);
    m.set_kill(false, 4);
    m.set_quiet(true, 4);
    assert!(want(&mut m, "a", 3, 5).is_empty(), "quiet hours: nothing new starts");
    let mut s = WorkSpec::simple("urgent");
    s.ignore_quiet = true;
    m.assign(s, 5).unwrap();
    assert_eq!(want(&mut m, "a", 3, 6).iter().map(|g| g.work.0.clone()).collect::<Vec<_>>(), ["urgent"]);
    m.set_quiet(false, 7);
    let names: Vec<String> = want(&mut m, "a", 3, 8).iter().map(|g| g.work.0.clone()).collect();
    assert!(names.contains(&"w1".to_string()) && names.contains(&"w2".to_string()), "{names:?}");
}

#[test]
fn trust_but_verify_needs_a_second_host_with_the_same_digest() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    for id in ["ok", "lie"] {
        let mut s = WorkSpec::simple(id);
        s.verify = Verify::Rerun;
        m.assign(s, 0).unwrap();
    }
    let ga = want(&mut m, "a", 2, 1);
    for g in &ga {
        start(&mut m, "a", g, 1);
        assert_eq!(complete(&mut m, "a", g, result(5), 2), Some(Verdict::Accepted));
        // the first host's repeat is a duplicate, not a second vote
        assert_eq!(complete(&mut m, "a", g, result(5), 2), Some(Verdict::Duplicate));
    }
    // with only the first host in the fleet, the items say so instead of waiting silently
    assert_eq!(state_of(&m, "ok"), ItemState::Blocked);
    assert_eq!(reason_of(&m, "ok"), Reason::NoHostFits);
    assert!(want(&mut m, "a", 2, 3).is_empty(), "the first host is never its own checker");
    join(&mut m, "b", 2, 4);
    let gb = want(&mut m, "b", 2, 5);
    assert_eq!(gb.len(), 2);
    for g in &gb {
        start(&mut m, "b", g, 5);
        let r = if g.work == wid("ok") { result(5) } else { result(6) };
        assert_eq!(complete(&mut m, "b", g, r, 6), Some(Verdict::Accepted));
    }
    assert_eq!(state_of(&m, "ok"), ItemState::Succeeded);
    assert_eq!(state_of(&m, "lie"), ItemState::Failed);
    assert_eq!(reason_of(&m, "lie"), Reason::VerifyMismatch);
}

#[test]
fn commands_are_checked_against_the_allow_list_and_a_shell_line_always_asks() {
    let mut s = WorkSpec::simple("c1");
    s.kind = WorkKind::Command;
    assert_eq!(s.check().unwrap_err().code, ErrorCode::BadRequest, "a command item without a command");
    s.command = Some(Command::Shell { line: "rm -rf target".into() });
    assert_eq!(s.check().unwrap_err().code, ErrorCode::NeedsGrant);
    s.approval = ApprovalPolicy::AlwaysAsk;
    s.check().unwrap();
    let policy = HostPolicy::allowing(&["run_tests", "shell"]);
    assert!(policy.permits(&Command::RunTests { profile: "quick".into() }).is_ok());
    assert_eq!(policy.permits(&Command::Build { target: "image".into() }).unwrap_err().code, ErrorCode::NotAllowed);
    assert_eq!(policy.permits(&Command::Shell { line: "ls".into() }).unwrap_err().code, ErrorCode::NeedsGrant, "shell on the list means nothing");
    let granted = HostPolicy { shell_scope: true, ..policy.clone() };
    assert!(granted.permits(&Command::Shell { line: "ls".into() }).is_ok());
    // arguments are names, never flags or shell
    assert_eq!(Command::RunTests { profile: "--all; rm".into() }.check().unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(Command::GitFetch { remote: "-x".into(), branch: "main".into() }.check().unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(Command::CollectLogs { lines: 100_000 }.check().unwrap_err().code, ErrorCode::TooLarge);
    assert_eq!(Command::Shell { line: "x".repeat(9000) }.check().unwrap_err().code, ErrorCode::TooLarge);
    // only a command item carries a command
    let mut t = WorkSpec::simple("t1");
    t.command = Some(Command::LayerVersions);
    assert_eq!(t.check().unwrap_err().code, ErrorCode::BadRequest);
    // a credential in the words is refused
    let mut leak = WorkSpec::simple("leak");
    leak.goal = "use password=hunter2hunter2hunter2 to log in".into();
    assert_eq!(leak.check().unwrap_err().code, ErrorCode::BadRequest);
    let mut key = WorkSpec::simple("key");
    key.goal = "-----BEGIN OPENSSH PRIVATE KEY-----".into();
    assert!(key.check().is_err());
}

#[test]
fn a_suggestion_reaches_the_host_with_the_renew_answer_and_changes_no_state() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let items = m.state().items.clone();
    m.suggest(Suggestion { id: "s1".into(), about: wid("w1"), text: "try the smaller test set first".into() }, 2).unwrap();
    m.suggest(Suggestion { id: "s1".into(), about: wid("w1"), text: "try the smaller test set first".into() }, 2).unwrap();
    assert_eq!(m.state().items, items, "advice changes no item");
    let outs = renew(&mut m, "a", &[&g], 3);
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { suggestions, .. } if suggestions.len() == 1 && suggestions[0].id == "s1"));
    assert_eq!(m.suggest(Suggestion { id: "s2".into(), about: wid("nope"), text: "x".into() }, 4).unwrap_err().code, ErrorCode::UnknownWork);
    assert_eq!(m.suggest(Suggestion { id: "s3".into(), about: wid("w1"), text: "x".repeat(3000) }, 4).unwrap_err().code, ErrorCode::TooLarge);
}

#[test]
fn a_host_goes_silent_then_gone_and_a_draining_host_gets_nothing_new() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    assert_eq!(m.host_state(&hid("a")), Some(HostState::Busy));
    assert_eq!(m.host_state(&hid("b")), Some(HostState::Up));
    let cfg = m.config().clone();
    // b keeps talking, a does not
    let mut now = 1;
    while now < cfg.silent_after + 5 {
        now += 5;
        send(&mut m, "b", HostMsg::Renew { leases: vec![] }, now);
        m.tick(now);
    }
    assert_eq!(m.host_state(&hid("a")), Some(HostState::Silent));
    // a comes back: up again, and its old lease is stale because it ran out meanwhile
    let outs = renew(&mut m, "a", &[&g], now + 1);
    assert_eq!(m.host_state(&hid("a")), Some(HostState::Up));
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { stale, .. } if stale.len() == 1));
    // draining
    send(&mut m, "b", HostMsg::Drain { on: true }, now + 2);
    assert_eq!(m.host_state(&hid("b")), Some(HostState::Draining));
    assert!(m.eligible(&hid("b"), now + 3).is_empty(), "nothing is for a draining host");
    assert!(m.tick(now + 3).iter().all(|(_, x)| !matches!(x, MasterMsg::Offer { .. })));
    // "I take work again" may be lost on the way: a host that asks for work is not draining, whatever the master last heard
    send(&mut m, "b", HostMsg::Drain { on: false }, now + 4);
    send(&mut m, "b", HostMsg::Drain { on: true }, now + 4);
    assert_eq!(want(&mut m, "b", 0, now + 4).len(), 0);
    assert_eq!(m.host_state(&hid("b")), Some(HostState::Up));
    let gb = run(&mut m, "b", "w1", now + 5);
    // b is removed by the person: gone at once, its lease ended, the item goes round again
    let t = now + 6;
    m.host_remove(&hid("b"), t).unwrap();
    assert_eq!(m.host_state(&hid("b")), Some(HostState::Gone));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert_eq!(complete(&mut m, "b", &gb, result(1), t + 1), Some(Verdict::Stale));
    // and long silence alone also ends in gone
    let mut t2 = t + 1;
    while t2 < t + cfg.gone_after + 10 {
        t2 += cfg.silent_after;
        m.tick(t2);
    }
    assert_eq!(m.host_state(&hid("a")), Some(HostState::Gone));
}

#[test]
fn status_and_digest_say_what_is_where_without_content() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    let mut s = WorkSpec::simple("w1");
    s.inputs.workspace = "iyakki-src".into();
    s.goal = "a long private goal text".into();
    m.assign(s, 0).unwrap();
    m.assign(WorkSpec::simple("w2").after("w1", EdgeKind::Required), 0).unwrap();
    let d = m.digest(None);
    assert_eq!(d.counts["queued"], 1);
    assert_eq!(d.counts["blocked"], 1);
    assert_eq!(d.blocked, vec![(wid("w2"), Reason::WaitingDeps)]);
    assert_eq!(d.hosts.len(), 1);
    let only = m.digest(Some("iyakki-src"));
    assert_eq!(only.counts.values().sum::<u32>(), 1);
    let text = serde_json::to_string(&d).unwrap();
    assert!(!text.contains("private goal"), "a digest carries names and numbers, not the work's words");
    run(&mut m, "a", "w1", 1);
    let d2 = m.digest(None);
    assert!(d2.cursor > d.cursor, "the digest's cursor moves when something happened");
    assert_eq!(m.status(&wid("nope")).unwrap_err().code, ErrorCode::UnknownWork);
}

#[test]
fn a_person_can_send_a_failed_item_round_again_and_its_dependents_wake_up() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2").after("w1", EdgeKind::Required), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    fail(&mut m, "a", &g, false, 2);
    assert_eq!(reason_of(&m, "w2"), Reason::UpstreamFailed(wid("w1")));
    assert_eq!(m.retry(&wid("w2"), 3).unwrap_err().code, ErrorCode::WrongState);
    m.retry(&wid("w1"), 3).unwrap();
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
    assert_eq!(reason_of(&m, "w2"), Reason::WaitingDeps);
    finish(&mut m, "a", "w1", 4);
    assert_eq!(state_of(&m, "w2"), ItemState::Queued);
}

#[test]
fn versions_are_negotiated_and_unknown_messages_are_read_as_unknown() {
    assert_eq!(negotiate((1, 3), (2, 5)).unwrap(), 3);
    assert_eq!(negotiate((1, 1), (2, 2)).unwrap_err().code, ErrorCode::VersionMismatch);
    let mut m = master();
    let outs = send(&mut m, "a", HostMsg::Hello { caps: caps(1), versions: (7, 9) }, 0);
    assert!(matches!(&outs[0].1, MasterMsg::Refused { error, .. } if error.code == ErrorCode::VersionMismatch));
    assert!(m.state().hosts.is_empty(), "a host that speaks no common version is not a host");
    // a message kind from a newer version reads as `unknown`; so does an error code
    let h: HostMsg = serde_json::from_str(r#"{"kind":"teleport","to":"mars"}"#).unwrap();
    assert_eq!(h, HostMsg::Unknown);
    let x: MasterMsg = serde_json::from_str(r#"{"kind":"future_thing"}"#).unwrap();
    assert_eq!(x, MasterMsg::Unknown);
    let c: ErrorCode = serde_json::from_str(r#""brand_new_code""#).unwrap();
    assert_eq!(c, ErrorCode::Unknown);
    // an unknown message is answered with words, not dropped
    join(&mut m, "a", 1, 1);
    let outs = send(&mut m, "a", HostMsg::Unknown, 2);
    assert!(matches!(&outs[0].1, MasterMsg::Refused { error, .. } if error.code == ErrorCode::BadRequest));
    // a field this version does not know is ignored, and a missing optional field has its default
    let s: WorkSpec = serde_json::from_str(r#"{"id":"w1","idem_key":"k1","title":"t","colour":"blue"}"#).unwrap();
    assert_eq!(s.retry, RetryPolicy::default());
}

#[test]
fn a_host_the_master_does_not_know_gets_no_work() {
    let mut m = master();
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let outs = send(&mut m, "stranger", HostMsg::WantWork { free_slots: 1, caps: caps(1) }, 1);
    assert!(matches!(&outs[0].1, MasterMsg::Refused { error, .. } if error.code == ErrorCode::UnknownHost));
    assert_eq!(state_of(&m, "w1"), ItemState::Queued);
}

#[test]
fn an_answer_that_overtakes_its_card_is_understood_and_the_late_card_is_not_a_new_one() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("yes"), 0).unwrap();
    m.assign(WorkSpec::simple("no"), 0).unwrap();
    let gy = run(&mut m, "a", "yes", 1);
    let gn = run(&mut m, "a", "no", 1);
    let card = |id: &str| Card { id: id.into(), summary: "may I?".into() };
    // the network delivers the answer before the card it answers
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("yes"), fence: gy.fence, card: "c1".into(), approved: true }, 2)), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "yes"), ItemState::Running);
    send(&mut m, "a", HostMsg::NeedsApproval { work: wid("yes"), fence: gy.fence, card: card("c1") }, 3);
    assert_eq!(state_of(&m, "yes"), ItemState::Running, "the late card was answered already: the item does not wait for it again");
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("yes"), fence: gy.fence, card: "c1".into(), approved: true }, 4)), Some(Verdict::Duplicate));
    assert_eq!(complete(&mut m, "a", &gy, result(1), 5), Some(Verdict::Accepted));
    // a second, different card of the same lease is a new card
    let g2 = {
        m.assign(WorkSpec::simple("two"), 6).unwrap();
        run(&mut m, "a", "two", 6)
    };
    send(&mut m, "a", HostMsg::NeedsApproval { work: wid("two"), fence: g2.fence, card: card("c1") }, 7);
    send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("two"), fence: g2.fence, card: "c1".into(), approved: true }, 7);
    send(&mut m, "a", HostMsg::NeedsApproval { work: wid("two"), fence: g2.fence, card: card("c2") }, 8);
    assert_eq!(state_of(&m, "two"), ItemState::NeedsApproval);
    // an answer for another card than the one that waits does not let the item run
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("two"), fence: g2.fence, card: "c9".into(), approved: true }, 8)), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "two"), ItemState::NeedsApproval);
    // a no that overtakes its card still fails the item
    assert_eq!(verdict(&send(&mut m, "a", HostMsg::ApprovalAnswered { work: wid("no"), fence: gn.fence, card: "c1".into(), approved: false }, 9)), Some(Verdict::Accepted));
    assert_eq!((state_of(&m, "no"), reason_of(&m, "no")), (ItemState::Failed, Reason::Denied));
}
