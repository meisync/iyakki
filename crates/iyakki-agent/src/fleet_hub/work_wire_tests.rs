//! Fleet work over real loopback sockets (F-FLEET-25): a master hub and two host hubs in one process, each with its own folder, key and
//! listener, paired through the real code exchange. What is real: the TCP exchange, signatures, sealing with the group key, the ledger FILE
//! (append, fsync, replay, a torn last record), the host's saved state, the fences and the leases. What is not: a second machine, a LAN,
//! different clocks (each side's steady counter is a number the test moves), the task machinery (a fake executor stands in).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_work_model::*;
use iyakki_work_model::{Config, Record};

use super::tests::{hb, hub, pair, up};
use super::*;
use crate::fleet::FixedSource;

#[derive(Default)]
pub(super) struct FakeExec {
    pub(super) runs: Mutex<Vec<(String, u64, bool)>>,
    pub(super) halts: Mutex<Vec<String>>,
    pub(super) forgets: Mutex<Vec<String>>,
    pub(super) advice: Mutex<Vec<String>>,
    pub(super) events: Mutex<Vec<ExecEvent>>,
    pub(super) refuse: Mutex<Option<String>>,
}

impl FakeExec {
    pub(super) fn runs(&self) -> Vec<(String, u64, bool)> {
        self.runs.lock().unwrap().clone()
    }
    pub(super) fn say(&self, e: ExecEvent) {
        self.events.lock().unwrap().push(e);
    }
}

impl WorkExecutor for FakeExec {
    fn run(&self, work: &WorkId, _spec: &WorkSpec, fence: Fence, resume: bool) -> Result<(), String> {
        if let Some(why) = self.refuse.lock().unwrap().clone() {
            return Err(why);
        }
        self.runs.lock().unwrap().push((work.0.clone(), fence.n, resume));
        Ok(())
    }
    fn halt(&self, work: &WorkId, _: Fence) {
        self.halts.lock().unwrap().push(work.0.clone());
    }
    fn forget(&self, work: &WorkId, _: Fence) {
        self.forgets.lock().unwrap().push(work.0.clone());
    }
    fn advice(&self, _: &WorkId, text: &str) {
        self.advice.lock().unwrap().push(text.to_string());
    }
    fn poll(&self) -> Vec<ExecEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

pub(super) struct Rig {
    pub(super) master: Arc<Hub>,
    pub(super) h1: Arc<Hub>,
    pub(super) h2: Arc<Hub>,
    pub(super) fid: String,
    pub(super) ledger: std::path::PathBuf,
    pub(super) mclock: Arc<AtomicU64>,
    pub(super) c1: Arc<AtomicU64>,
    pub(super) c2: Arc<AtomicU64>,
    pub(super) e1: Arc<FakeExec>,
    pub(super) e2: Arc<FakeExec>,
    pub(super) g1: Arc<Mutex<WorkGate>>,
    pub(super) g2: Arc<Mutex<WorkGate>>,
    pub(super) lines: Arc<Mutex<Vec<String>>>,
}

pub(super) fn clock(c: &Arc<AtomicU64>) -> Arc<dyn Fn() -> u64 + Send + Sync> {
    let c = c.clone();
    Arc::new(move || c.load(Ordering::SeqCst))
}

pub(super) fn caps(slots: u32) -> HostCaps {
    HostCaps { slots, cpus: 8, mem_mb: 16_000, ..Default::default() }
}

pub(super) fn start_master(r: &Rig) {
    r.master.work_master_start(&r.fid, &r.ledger, Config::default(), clock(&r.mclock)).unwrap();
}

pub(super) fn start_host(r: &Rig, which: u8) {
    let (h, e, c, g) = if which == 1 { (&r.h1, &r.e1, &r.c1, &r.g1) } else { (&r.h2, &r.e2, &r.c2, &r.g2) };
    let g = g.clone();
    h.work_host_start(&r.fid, "alpha", caps(2), e.clone(), Arc::new(move || *g.lock().unwrap()), clock(c)).unwrap();
}

pub(super) fn rig(tag: &str) -> Rig {
    rig_with(tag, true)
}

/// `start_h1`: host one is started and says hello (the usual); false: no host runs yet.
pub(super) fn rig_with(tag: &str, start_h1: bool) -> Rig {
    let (master, h1, h2) = (hub(&format!("{tag}m")), hub(&format!("{tag}a")), hub(&format!("{tag}b")));
    let maddr = up(&master, 1);
    up(&h1, 2);
    up(&h2, 3);
    let fid = pair(&master, &h1, &maddr, "host-one");
    pair(&master, &h2, &maddr, "host-two");
    for _ in 0..3 {
        master.heartbeat_tick(&FixedSource(hb(1)));
        h1.heartbeat_tick(&FixedSource(hb(2)));
        h2.heartbeat_tick(&FixedSource(hb(3)));
    }
    let lines = Arc::new(Mutex::new(vec![]));
    for h in [&master, &h1, &h2] {
        let l = lines.clone();
        h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
    }
    let ledger = crate::testdir::outside_project("fleet", &format!("{tag}ledger")).join("work.ledger");
    let r = Rig {
        master,
        h1,
        h2,
        fid,
        ledger,
        mclock: Arc::new(AtomicU64::new(0)),
        c1: Arc::new(AtomicU64::new(0)),
        c2: Arc::new(AtomicU64::new(0)),
        e1: Arc::new(FakeExec::default()),
        e2: Arc::new(FakeExec::default()),
        g1: Arc::new(Mutex::new(WorkGate::Direct)),
        g2: Arc::new(Mutex::new(WorkGate::Direct)),
        lines,
    };
    start_master(&r);
    if start_h1 {
        start_host(&r, 1);
        r.h1.work_host_tick().unwrap(); // hello
    }
    r
}

pub(super) fn said(r: &Rig, what: &str) -> bool {
    r.lines.lock().unwrap().iter().any(|l| l.contains(what))
}

pub(super) fn pinned(id: &str, to: &Arc<Hub>) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    s.pin = Some(host_id_of(&to.my_id()));
    s
}

pub(super) fn result(n: u8) -> ResultRef {
    ResultRef { digest: Digest(format!("sha256:{}", format!("{n:02x}").repeat(32))), size: 10, summary: "96 passed".into() }
}

pub(super) fn state(r: &Rig, id: &str) -> ItemState {
    r.master.work_status(id).unwrap().state
}

/// Assign an item pinned to host one and let the offer, the start and the acknowledgement travel.
pub(super) fn running(r: &Rig, id: &str) -> Fence {
    r.master.work_assign(pinned(id, &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    let f = r.master.work_status(id).unwrap().fence.expect("a lease");
    assert_eq!(state(r, id), ItemState::Running, "offer, start and ack went through");
    f
}

// ---------------------------------------------------------------------------------------------- assign, progress, complete

#[test]
fn an_item_is_assigned_runs_reports_progress_and_completes_over_the_real_channel() {
    let r = rig("apc");
    let f = running(&r, "w1");
    assert_eq!(r.e1.runs(), vec![("w1".to_string(), f.n, false)], "the host's executor was told to run it once");
    assert!(said(&r, "work.assign id=w1"));

    r.e1.say(ExecEvent::Progress { work: WorkId::new("w1"), text: "42 of 96 tests run".into(), pct: 40, cost_cents: 12, tokens: 48_000 });
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("w1").unwrap();
    assert_eq!((s.pct, s.last_text.as_str(), s.cost_cents, s.tokens), (40, "42 of 96 tests run", 12, 48_000));

    r.e1.say(ExecEvent::Done { work: WorkId::new("w1"), result: result(0xab) });
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("w1").unwrap();
    assert_eq!(s.state, ItemState::Succeeded);
    assert_eq!(s.result.unwrap().digest, result(0xab).digest);
    assert!(r.h1.work_jobs().unwrap().is_empty(), "the host forgot the lease once the master had it");
    assert_eq!(r.e1.forgets.lock().unwrap().clone(), vec!["w1".to_string()]);
    let d = r.master.work_digest(None).unwrap();
    assert_eq!(d.counts.get("succeeded"), Some(&1));
    assert!(d.hosts.iter().any(|h| h.3 == 2), "the host's slots are listed");
    let w = r.master.work_watch(0, 100).unwrap();
    assert!(w.events.len() >= 3 && !w.compacted);
}

#[test]
fn the_ledger_file_holds_every_record_before_the_answer_and_an_assign_is_safe_to_repeat() {
    let r = rig("fsync");
    running(&r, "w1");
    let before = std::fs::read_to_string(&r.ledger).unwrap();
    assert!(before.starts_with("{\"ledger\":\"iyakki-work\",\"v\":1}\n"));
    let n = before.lines().count();
    // the same item again writes nothing
    r.master.work_assign(pinned("w1", &r.h1)).unwrap();
    assert_eq!(std::fs::read_to_string(&r.ledger).unwrap().lines().count(), n);
    // other content under the same id is refused in words
    let mut other = pinned("w1", &r.h1);
    other.title = "something else".into();
    let e = r.master.work_assign(other).unwrap_err();
    assert!(e.contains("another item already has the id"), "{e}");
    let text = std::fs::read_to_string(&r.ledger).unwrap();
    let d = iyakki_work_model::ledger::decode(&text).unwrap();
    assert!(!d.torn_tail);
    assert!(d.records.iter().any(|x| matches!(x, Record::Leased { .. })) && d.records.iter().any(|x| matches!(x, Record::RunStarted { .. })));
}

// ---------------------------------------------------------------------------------------------- a host that is cut off

#[test]
fn a_host_that_goes_quiet_loses_the_lease_and_its_late_completion_with_the_old_fence_is_refused() {
    let r = rig("fence");
    let old = running(&r, "w1");
    // the host's core hangs: no tick, no renew. The master's own ticks pass the lease time.
    r.mclock.store(40, Ordering::SeqCst);
    r.master.work_master_tick().unwrap();
    assert_eq!(state(&r, "w1"), ItemState::Queued, "the lease ran out on the master's own ticks");
    // after the item's back-off the pinned item is offered again, with a new fence
    r.mclock.store(60, Ordering::SeqCst);
    r.master.work_master_tick().unwrap();
    r.master.settle();
    r.h1.settle();
    let s = r.master.work_status("w1").unwrap();
    let new = s.fence.expect("the pinned item was leased again");
    assert!(new > old, "a higher fence: {new:?} over {old:?}");
    // the same host wakes up and sends the result of the OLD lease
    let svc = r.h1.host_svc().unwrap();
    let late = FromHost { term: 1, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Complete { work: WorkId::new("w1"), fence: old, result: result(1) } };
    let answers = r.h1.work_call(&svc, &late).unwrap();
    assert!(answers.iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Stale, .. })), "{answers:?}");
    assert_ne!(state(&r, "w1"), ItemState::Succeeded);
    // the lease it holds now finishes normally
    r.e1.say(ExecEvent::Done { work: WorkId::new("w1"), result: result(2) });
    r.h1.work_host_tick().unwrap();
    assert_eq!(state(&r, "w1"), ItemState::Succeeded);
    assert_eq!(r.master.work_status("w1").unwrap().result.unwrap().digest, result(2).digest, "the first accepted result is the new lease's");
}

#[test]
fn a_host_that_restarts_says_hello_again_renews_its_lease_and_goes_on_from_where_it_was() {
    let r = rig("restart");
    let f = running(&r, "w1");
    // the host's core restarts: a new service over the saved state
    r.h1.work_host_stop();
    start_host(&r, 1);
    r.h1.work_host_tick().unwrap();
    r.h1.settle();
    let jobs = r.h1.work_jobs().unwrap();
    assert_eq!(jobs.len(), 1, "the saved lease is still there");
    assert_eq!(jobs[0].fence, f);
    // the master confirmed the lease at the next renewal: the work resumes (resume = true)
    r.h1.work_host_tick().unwrap();
    assert!(r.e1.runs().iter().any(|(w, n, resume)| w == "w1" && *n == f.n && *resume), "{:?}", r.e1.runs());
    assert_eq!(state(&r, "w1"), ItemState::Running);
}

// ---------------------------------------------------------------------------------------------- the master restarts

#[test]
fn the_master_restarts_from_its_ledger_file_with_a_torn_last_record_and_the_lease_still_holds() {
    let r = rig("mrestart");
    let f = running(&r, "w1");
    r.e1.say(ExecEvent::Progress { work: WorkId::new("w1"), text: "half way".into(), pct: 50, cost_cents: 1, tokens: 10 });
    r.h1.work_host_tick().unwrap();
    r.master.work_master_stop();
    // the power went in the middle of the next line
    {
        use std::io::Write;
        let n = std::fs::read_to_string(&r.ledger).unwrap().lines().count() - 1;
        let mut raw = std::fs::OpenOptions::new().append(true).open(&r.ledger).unwrap();
        raw.write_all(format!("{n} 0badc0de {{\"rec\":\"progr").as_bytes()).unwrap();
    }
    start_master(&r);
    assert!(said(&r, "torn_tail=dropped"), "reported, not silent");
    let s = r.master.work_status("w1").unwrap();
    assert_eq!((s.state, s.fence, s.pct), (ItemState::Running, Some(f), 50), "replayed to the same item and the same fence");
    // the host goes on without noticing: its next renewal and its completion are accepted at the same fence
    r.h1.work_host_tick().unwrap();
    r.e1.say(ExecEvent::Done { work: WorkId::new("w1"), result: result(3) });
    r.h1.work_host_tick().unwrap();
    assert_eq!(state(&r, "w1"), ItemState::Succeeded);
    // and the file reads whole (no torn line is left behind)
    assert!(!iyakki_work_model::ledger::decode(&std::fs::read_to_string(&r.ledger).unwrap()).unwrap().torn_tail);
}

#[test]
fn a_ledger_of_another_master_term_is_refused_at_open_until_the_term_is_in_the_fleet_record() {
    let dir = crate::testdir::outside_project("fleet", "term2");
    let path = dir.join("work.ledger");
    let m = Master::take_over(Config::default(), Master::new(Config::default(), Limits::default(), 1, 0).ledger().to_vec(), 5).unwrap();
    assert_eq!(m.state().term, 2);
    std::fs::write(&path, iyakki_work_model::ledger::encode(m.ledger())).unwrap();
    let e = WorkMaster::open(&path, Config::default(), Arc::new(|| 0)).err().expect("refused");
    assert!(e.contains("term 2") && e.contains("F-FLEET-30"), "{e}");
}

// ---------------------------------------------------------------------------------------------- duplicates, reordering, wrong terms

#[test]
fn duplicate_and_reordered_messages_change_nothing_and_say_so() {
    let r = rig("dup");
    let f = running(&r, "w1");
    let svc = r.h1.host_svc().unwrap();
    let me = host_id_of(&r.h1.my_id());
    let w = WorkId::new("w1");
    let call = |msg: HostMsg| r.h1.work_call(&svc, &FromHost { term: 1, host: me.clone(), msg }).unwrap();
    let p = |seq: u64, text: &str| HostMsg::Progress { work: w.clone(), fence: f, host_seq: seq, text: text.into(), pct: seq as u8, cost_cents: seq, tokens: seq };
    call(p(2, "second"));
    let n = r.master.work_watch(0, 1000).unwrap().events.len();
    call(p(2, "second"));
    call(p(1, "first, late"));
    let s = r.master.work_status("w1").unwrap();
    assert_eq!((s.last_text.as_str(), s.pct), ("second", 2), "the older message did not win");
    assert_eq!(r.master.work_watch(0, 1000).unwrap().events.len(), n, "a repeat adds no event");
    // a complete twice: the first is accepted, the second is a duplicate and writes nothing
    let done = HostMsg::Complete { work: w.clone(), fence: f, result: result(7) };
    assert!(call(done.clone()).iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Accepted, .. })));
    let len = r.master.work_digest(None).unwrap().cursor;
    assert!(call(done).iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Duplicate, .. })));
    assert_eq!(r.master.work_digest(None).unwrap().cursor, len);
    // the same lease with another result is refused: the first stays
    let other = call(HostMsg::Complete { work: w.clone(), fence: f, result: result(8) });
    assert!(other.iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Stale, .. })), "{other:?}");
    assert_eq!(r.master.work_status("w1").unwrap().result.unwrap().digest, result(7).digest);
}

#[test]
fn a_message_of_another_term_is_dropped_before_the_model_and_does_not_depose_the_master() {
    let r = rig("term");
    running(&r, "w1");
    let svc = r.h1.host_svc().unwrap();
    let before = std::fs::read_to_string(&r.ledger).unwrap();
    let e = r.h1.work_call(&svc, &FromHost { term: 7, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Drain { on: true } }).unwrap_err();
    assert!(e.contains("term 7"), "{e}");
    assert_eq!(std::fs::read_to_string(&r.ledger).unwrap(), before, "nothing was written");
    assert_eq!(state(&r, "w1"), ItemState::Running);
    assert!(r.master.work_assign(pinned("w2", &r.h1)).is_ok(), "still the master");
}

#[test]
fn the_host_named_in_a_message_is_the_senders_not_the_one_it_claims() {
    let r = rig("who");
    let f = running(&r, "w1");
    // host two (a member, but not the lease holder) says hello and then tries to complete host one's lease in its own name or in host one's
    start_host(&r, 2);
    r.h2.work_host_tick().unwrap();
    let svc2 = r.h2.host_svc().unwrap();
    let claim = FromHost { term: 1, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Complete { work: WorkId::new("w1"), fence: f, result: result(9) } };
    let a = r.h2.work_call(&svc2, &claim).unwrap();
    assert!(a.iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Stale, .. })), "{a:?}");
    assert_eq!(state(&r, "w1"), ItemState::Running);
}

// ---------------------------------------------------------------------------------------------- what the host's person decides

#[test]
fn a_member_that_is_not_this_hosts_master_cannot_push_work_to_it() {
    let r = rig("notmaster");
    start_host(&r, 2);
    // host two is a member of the fleet but not host one's master: its push is refused
    let i = lock(&r.h2.inner);
    let f = &i.fleets[&r.fid];
    let m1 = f.rec.members.iter().find(|m| m.id == r.h1.my_id()).unwrap().clone();
    let addr = f.peers.get(&m1.id).and_then(|p| p.addr.clone()).unwrap();
    let spec = pinned("evil", &r.h1);
    let offer = MasterMsg::Offer { term: 1, leases: vec![LeaseGrant { work: WorkId::new("evil"), fence: Fence { term: 1, n: 99 }, ttl: 30, spec }], retry_after: 0 };
    let env = r.h2.sealed(&i, &r.fid, "work_down", &serde_json::json!({"msgs": [offer]})).unwrap();
    drop(i);
    let reply = r.h2.send_to(&addr, &env).unwrap();
    assert!(!reply.ok && reply.error.contains("does not take work from you"), "{reply:?}");
    assert!(r.h1.work_jobs().unwrap().is_empty());
    assert!(said(&r, "reason=not_my_master"));
}

#[test]
fn a_host_that_never_takes_work_declines_in_words_and_runs_nothing() {
    let r = rig("never");
    *r.g1.lock().unwrap() = WorkGate::Never;
    r.master.work_assign(pinned("w1", &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty());
    assert!(r.h1.work_jobs().unwrap().is_empty());
    let s = r.master.work_status("w1").unwrap();
    assert_ne!(s.state, ItemState::Running);
    assert!(matches!(s.state, ItemState::Queued | ItemState::Blocked), "{s:?}");
}

#[test]
fn under_ask_a_start_card_waits_on_the_host_and_only_its_person_can_answer_it() {
    let r = rig("ask");
    *r.g1.lock().unwrap() = WorkGate::Ask;
    r.master.work_assign(pinned("w1", &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty(), "nothing runs before the person says yes");
    let jobs = r.h1.work_jobs().unwrap();
    let card = jobs[0].card.clone().expect("a start card");
    assert!(card.summary.contains("w1"));
    assert_eq!(state(&r, "w1"), ItemState::NeedsApproval);
    // yes, on this computer
    r.h1.work_card_answer("w1", true).unwrap();
    assert_eq!(r.e1.runs().len(), 1);
    assert_eq!(state(&r, "w1"), ItemState::Running);
    assert!(said(&r, "work.approval id=w1 approved=true"));
    // there is no second card to answer
    assert!(r.h1.work_card_answer("w1", true).is_err());
}

#[test]
fn a_no_on_the_start_card_fails_the_item_as_denied_and_runs_nothing() {
    let r = rig("deny");
    *r.g1.lock().unwrap() = WorkGate::Ask;
    r.master.work_assign(pinned("w1", &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    r.h1.work_card_answer("w1", false).unwrap();
    assert!(r.e1.runs().is_empty());
    let s = r.master.work_status("w1").unwrap();
    assert_eq!(s.state, ItemState::Failed);
    assert_eq!(s.reason, Reason::Denied);
}

#[test]
fn work_a_host_cannot_start_is_given_back_as_a_failure_in_words() {
    let r = rig("norun");
    *r.e1.refuse.lock().unwrap() = Some("no workspace is open here".into());
    r.master.work_assign(pinned("w1", &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("w1").unwrap();
    assert_ne!(s.state, ItemState::Running, "{s:?}");
    assert!(matches!(s.reason, Reason::Words(ref w) if w.contains("no workspace")) || s.state == ItemState::Queued, "{s:?}");
}

// ---------------------------------------------------------------------------------------------- cancel

#[test]
fn cancel_stops_the_host_at_once_and_the_old_lease_can_no_longer_complete() {
    let r = rig("cancel");
    let f = running(&r, "w1");
    r.master.work_cancel("w1").unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(state(&r, "w1"), ItemState::Cancelled);
    assert!(r.e1.halts.lock().unwrap().contains(&"w1".to_string()), "the executor was told to stop");
    assert!(r.h1.work_jobs().unwrap().is_empty());
    let svc = r.h1.host_svc().unwrap();
    let late = FromHost { term: 1, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Complete { work: WorkId::new("w1"), fence: f, result: result(1) } };
    assert!(r.h1.work_call(&svc, &late).unwrap().iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Stale, .. })));
    assert_eq!(state(&r, "w1"), ItemState::Cancelled);
    assert!(said(&r, "work.cancel id=w1"));
}

#[test]
fn a_computer_that_is_not_a_master_answers_work_messages_with_words_and_assigns_nothing() {
    let r = rig("nomaster");
    let e = r.h1.work_assign(WorkSpec::simple("x")).unwrap_err();
    assert!(e.contains("not the master"), "{e}");
    // host one asks host two (which is no master) for work
    let svc = r.h1.host_svc().unwrap();
    let hello = r.h1.work_call(&svc, &FromHost { term: 0, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Drain { on: false } });
    assert!(hello.is_ok(), "the real master answers");
    r.master.work_master_stop();
    let e = r.h1.work_call(&svc, &FromHost { term: 0, host: host_id_of(&r.h1.my_id()), msg: HostMsg::Drain { on: false } }).unwrap_err();
    assert!(e.contains("not the master"), "{e}");
}

// ---------------------------------------------------------------------------------------------- slice 3: pull (F-FLEET-26)

fn unpinned(id: &str, priority: u8) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    s.priority = priority;
    s
}

#[test]
fn a_hungry_host_asks_for_work_and_gets_the_highest_priority_item_first() {
    let r = rig("pull");
    r.master.work_assign(unpinned("low", 1)).unwrap();
    r.master.work_assign(unpinned("high", 200)).unwrap();
    assert_eq!(state(&r, "high"), ItemState::Queued, "nothing is pushed: it waits for a host to ask");
    r.h1.work_host_tick().unwrap(); // want_work with two free slots
    let order: Vec<String> = r.e1.runs().into_iter().map(|x| x.0).collect();
    assert_eq!(order, vec!["high".to_string(), "low".to_string()], "priority decides the order of the grants");
    assert_eq!((state(&r, "high"), state(&r, "low")), (ItemState::Running, ItemState::Running));
    // a full host asks for nothing more
    r.master.work_assign(unpinned("later", 5)).unwrap();
    r.h1.work_host_tick().unwrap();
    assert_eq!(state(&r, "later"), ItemState::Queued);
    // a slot frees up: the next tick takes it
    r.e1.say(ExecEvent::Done { work: WorkId::new("high"), result: result(1) });
    r.h1.work_host_tick().unwrap();
    r.h1.work_host_tick().unwrap();
    assert_eq!(state(&r, "later"), ItemState::Running);
}

#[test]
fn a_host_whose_person_did_not_choose_to_take_work_without_asking_never_pulls() {
    let r = rig("nopull");
    for gate in [WorkGate::Ask, WorkGate::Never] {
        *r.g1.lock().unwrap() = gate;
        r.master.work_assign(unpinned(&format!("w-{gate:?}"), 1)).unwrap();
        r.h1.work_host_tick().unwrap();
        r.h1.work_host_tick().unwrap();
        assert!(r.e1.runs().is_empty(), "{gate:?}");
        assert_eq!(state(&r, &format!("w-{gate:?}")), ItemState::Queued);
    }
    assert!(r.master.work_digest(None).unwrap().hosts.iter().all(|h| h.2 == 0));
}

#[test]
fn a_pinned_item_is_never_handed_to_another_host_that_asks() {
    let r = rig("pin");
    start_host(&r, 2);
    r.h2.work_host_tick().unwrap();
    r.master.work_assign(pinned("mine", &r.h1)).unwrap();
    r.master.settle();
    r.h1.settle();
    for _ in 0..3 {
        r.h2.work_host_tick().unwrap();
    }
    assert!(r.e2.runs().is_empty(), "host two asked and got nothing of host one's");
    assert_eq!(r.master.work_status("mine").unwrap().host, Some(host_id_of(&r.h1.my_id())));
}

#[test]
fn a_lease_that_was_never_started_is_offered_again_under_the_same_fence_when_the_host_asks_again() {
    let r = rig("reoffer");
    r.master.work_assign(unpinned("w1", 1)).unwrap();
    // the offer is made by the master's answer to want_work; take it by hand and "lose" it: the host never starts
    let svc = r.h1.host_svc().unwrap();
    let me = host_id_of(&r.h1.my_id());
    let want = FromHost { term: 1, host: me.clone(), msg: HostMsg::WantWork { free_slots: 2, caps: caps(2) } };
    let first = r.h1.work_call(&svc, &want).unwrap();
    let grant = |ms: &[MasterMsg]| ms.iter().find_map(|m| if let MasterMsg::Offer { leases, .. } = m { leases.first().map(|g| (g.work.clone(), g.fence)) } else { None });
    let a = grant(&first).expect("an offer");
    let second = r.h1.work_call(&svc, &want).unwrap();
    assert_eq!(grant(&second), Some(a), "same lease, same fence: nothing was written twice");
}

// ---------------------------------------------------------------------------------------------- the wiring: pulled items, progress, fairness

pub(super) fn start_host_slots(r: &Rig, which: u8, slots: u32) {
    let (h, e, c, g) = if which == 1 { (&r.h1, &r.e1, &r.c1, &r.g1) } else { (&r.h2, &r.e2, &r.c2, &r.g2) };
    let g = g.clone();
    h.work_host_start(&r.fid, "alpha", caps(slots), e.clone(), Arc::new(move || *g.lock().unwrap()), clock(c)).unwrap();
}

fn agent_item(id: &str, priority: u8) -> WorkSpec {
    let mut s = unpinned(id, priority);
    s.title = format!("task {id}");
    s.goal = "do the thing".into();
    s
}

#[test]
fn an_agent_task_a_host_pulled_gets_an_outbox_entry_on_the_master_so_its_hand_back_is_accepted() {
    let r = rig("pullout");
    start_host(&r, 2);
    r.h2.work_host_tick().unwrap();
    // an unpinned agent task: no member is known when it is assigned
    r.master.work_assign_to(&r.fid, agent_item("p1", 5), None).unwrap();
    assert!(r.master.status().outbox.is_empty(), "nobody has it yet");
    r.h1.work_host_tick().unwrap(); // host one asks and is granted the item
    assert_eq!(state(&r, "p1"), ItemState::Running);
    let out = r.master.status().outbox;
    let id = crate::fleet_work_exec::inbox_id("p1");
    let o = out.iter().find(|o| o.id == id).expect("the master noted who has the item");
    assert_eq!((o.to.as_str(), o.state.as_str()), (r.h1.my_id().as_str(), "accepted"), "{o:?}");
    // the item is given back (host one went quiet) and host two asks: the entry moves with it
    r.mclock.store(40, Ordering::SeqCst);
    r.master.work_master_tick().unwrap();
    r.mclock.store(60, Ordering::SeqCst);
    r.master.work_master_tick().unwrap();
    r.h2.work_host_tick().unwrap();
    assert_eq!(r.master.work_status("p1").unwrap().host, Some(host_id_of(&r.h2.my_id())));
    let o = r.master.status().outbox.into_iter().find(|o| o.id == id).unwrap();
    assert_eq!(o.to, r.h2.my_id(), "the hand-back is now expected from the new holder");
}

#[test]
fn the_progress_of_a_task_with_its_percent_cost_and_tokens_reaches_the_master_through_the_inbox_executor() {
    let r = rig_with("progress", false);
    let exec: Arc<dyn WorkExecutor> = Arc::new(crate::fleet_work_exec::InboxExecutor::new(&r.h1, &r.fid, &r.master.my_id()));
    r.h1.work_host_start(&r.fid, "alpha", caps(2), exec, Arc::new(|| WorkGate::Direct), clock(&r.c1)).unwrap();
    r.h1.work_host_tick().unwrap();
    r.master.work_assign_to(&r.fid, agent_item("g1", 1), Some(r.h1.my_id())).unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(state(&r, "g1"), ItemState::Running);
    let inbox = crate::fleet_work_exec::inbox_id("g1");
    // the worker of the task machinery says how far the task is
    r.h1.inbox_set(&inbox, "running", "t1", "2 of 5 rows");
    r.h1.work_inbox_progress(&inbox, 40, 12, 48_000);
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("g1").unwrap();
    assert_eq!((s.pct, s.cost_cents, s.tokens, s.last_text.as_str()), (40, 12, 48_000, "2 of 5 rows"));
    // the numbers moving alone (the words stay) are reported too
    r.h1.work_inbox_progress(&inbox, 80, 30, 90_000);
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("g1").unwrap();
    assert_eq!((s.pct, s.cost_cents, s.tokens), (80, 30, 90_000));
}

#[test]
fn two_hungry_hosts_share_what_waits_by_priority_and_a_full_host_asks_for_nothing_more() {
    let r = rig_with("fair", false);
    start_host_slots(&r, 1, 1);
    start_host_slots(&r, 2, 1);
    r.h1.work_host_tick().unwrap(); // hello
    r.h2.work_host_tick().unwrap();
    for (id, p) in [("low", 1u8), ("mid", 50), ("top", 200)] {
        r.master.work_assign(unpinned(id, p)).unwrap();
    }
    // each asks for one: the best item goes to whoever asks first, the next best to the other; the last one waits
    r.h1.work_host_tick().unwrap();
    r.h2.work_host_tick().unwrap();
    let runs = |e: &FakeExec| e.runs().into_iter().map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(runs(&r.e1), vec!["top".to_string()], "the highest priority first");
    assert_eq!(runs(&r.e2), vec!["mid".to_string()], "then the next one, to the other host");
    assert_eq!(state(&r, "low"), ItemState::Queued, "a full host asks for nothing more, so the third waits");
    // a slot frees on host two: the waiting item goes to it, not twice to anyone
    r.e2.say(ExecEvent::Done { work: WorkId::new("mid"), result: result(2) });
    r.h2.work_host_tick().unwrap();
    r.h2.work_host_tick().unwrap();
    assert_eq!(runs(&r.e2), vec!["mid".to_string(), "low".to_string()]);
    assert_eq!(r.e1.runs().len(), 1, "host one still holds only its own item");
}

#[test]
fn a_lease_a_hungry_host_asked_for_and_never_started_is_taken_by_the_other_hungry_host_under_a_higher_fence() {
    let r = rig_with("steal", false);
    start_host_slots(&r, 1, 1);
    start_host_slots(&r, 2, 1);
    r.h1.work_host_tick().unwrap(); // hello
    r.h2.work_host_tick().unwrap();
    r.master.work_assign(unpinned("x", 5)).unwrap();
    // host one asks and is granted the item; its core hangs before it starts it (the answer is never read)
    let svc1 = r.h1.host_svc().unwrap();
    let me1 = host_id_of(&r.h1.my_id());
    let want = FromHost { term: 1, host: me1.clone(), msg: HostMsg::WantWork { free_slots: 1, caps: caps(1) } };
    let first = r.h1.work_call(&svc1, &want).unwrap();
    let f1 = first.iter().find_map(|m| if let MasterMsg::Offer { leases, .. } = m { leases.first().map(|g| g.fence) } else { None }).expect("host one was granted the item");
    // too soon: host two asks and gets nothing (the lease is not old enough to be taken)
    r.mclock.store(3, Ordering::SeqCst);
    r.h2.work_host_tick().unwrap();
    assert!(r.e2.runs().is_empty(), "nothing is taken from a host that was just given it");
    // after the steal time, host two asks again and gets it
    r.mclock.store(14, Ordering::SeqCst);
    r.h2.work_host_tick().unwrap();
    let s = r.master.work_status("x").unwrap();
    assert_eq!(s.host, Some(host_id_of(&r.h2.my_id())));
    assert!(s.fence.unwrap() > f1, "a higher fence: {:?} over {f1:?}", s.fence);
    assert_eq!(r.e2.runs().len(), 1);
    // host one wakes up and sends its word under the old fence: refused, and the item stays with host two
    let late = FromHost { term: 1, host: me1, msg: HostMsg::Complete { work: WorkId::new("x"), fence: f1, result: result(3) } };
    let a = r.h1.work_call(&svc1, &late).unwrap();
    assert!(a.iter().any(|m| matches!(m, MasterMsg::Ack { verdict: Verdict::Stale, .. })), "{a:?}");
    assert_eq!(r.master.work_status("x").unwrap().host, Some(host_id_of(&r.h2.my_id())));
}

#[test]
fn the_host_that_waited_longer_gets_the_item_first_even_when_a_newer_host_asks_before_it() {
    let r = rig_with("waited", false);
    start_host_slots(&r, 1, 1);
    start_host_slots(&r, 2, 1);
    r.h1.work_host_tick().unwrap(); // hello and a first ask with nothing queued: host one is hungry since 0
    r.mclock.store(2, Ordering::SeqCst);
    r.h2.work_host_tick().unwrap(); // host two is hungry since 2
    r.mclock.store(3, Ordering::SeqCst);
    r.master.work_assign(unpinned("x", 5)).unwrap();
    r.h2.work_host_tick().unwrap(); // the newer one asks first
    assert!(r.e2.runs().is_empty(), "the item is kept for the host that waited longer: {:?}", r.e2.runs());
    assert_eq!(state(&r, "x"), ItemState::Queued);
    r.mclock.store(4, Ordering::SeqCst);
    r.h1.work_host_tick().unwrap();
    assert_eq!(r.e1.runs().len(), 1, "the host that waited longer got it");
    assert_eq!(r.master.work_status("x").unwrap().host, Some(host_id_of(&r.h1.my_id())));
}

#[test]
fn a_host_that_stopped_asking_does_not_hold_an_item_back_from_the_one_that_still_does() {
    let r = rig_with("ghost", false);
    start_host_slots(&r, 1, 1);
    start_host_slots(&r, 2, 1);
    r.h1.work_host_tick().unwrap(); // host one asks once, at 0, and is never heard again
    r.mclock.store(2, Ordering::SeqCst);
    r.h2.work_host_tick().unwrap();
    r.mclock.store(3, Ordering::SeqCst);
    r.master.work_assign(unpinned("x", 5)).unwrap();
    r.h2.work_host_tick().unwrap();
    assert!(r.e2.runs().is_empty(), "kept for host one while it is still recent");
    r.mclock.store(40, Ordering::SeqCst);
    r.h2.work_host_tick().unwrap();
    assert_eq!(r.e2.runs().len(), 1, "host one has been silent for a long time: its claim is gone, nothing starves");
}

// ---------------------------------------------------------------------------------------------- fleet jobs on the master (F-FLEET-18 as kind job)

use crate::fleet_job::{Caps as JobCaps, JobRunner, JobSpec, Quota, RunState};

/// A runner that creates nothing: it records what it was told and answers what the test says.
#[derive(Default)]
pub(super) struct FakeJobs {
    pub(super) started: Mutex<Vec<(JobSpec, String)>>,
    stopped: Mutex<Vec<String>>,
    pub(super) state: Mutex<Option<RunState>>,
    pub(super) log: Mutex<String>,
    refuse: Mutex<Option<String>>,
}

impl JobRunner for FakeJobs {
    fn caps(&self) -> JobCaps {
        JobCaps { cpu_free_m: 4000, mem_free_mb: 8000, gpu: false, images: vec!["rust:1.99".into()] }
    }
    fn start(&self, spec: &JobSpec, from: &str) -> Result<String, String> {
        if let Some(w) = self.refuse.lock().unwrap().clone() {
            return Err(w);
        }
        self.started.lock().unwrap().push((spec.clone(), from.to_string()));
        Ok(format!("pod-{}", &spec.id[..6]))
    }
    fn poll(&self, _h: &str) -> RunState {
        self.state.lock().unwrap().clone().unwrap_or(RunState::Running)
    }
    fn log(&self, _h: &str) -> String {
        self.log.lock().unwrap().clone()
    }
    fn stop(&self, h: &str) {
        self.stopped.lock().unwrap().push(h.to_string());
    }
}

pub(super) fn job_item(id: &str, to: &Arc<Hub>, cpu_m: u32) -> WorkSpec {
    let mut s = pinned(id, to);
    s.kind = WorkKind::Job;
    s.title = "Quick tests".into();
    s.job = Some(JobParams { kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into(), "test".into()], cpu_m, mem_mb: 2048, gpu: false, timeout_s: 600, source: "release/alpha.14".into() , source_sha256: String::new() });
    s
}

/// A master and host one, whose executor can run jobs over the fake runner. The gate is Direct: a job asks anyway.
pub(super) fn job_rig(tag: &str) -> (Rig, Arc<FakeJobs>) {
    let r = rig_with(tag, false);
    let fake = Arc::new(FakeJobs::default());
    let exec: Arc<dyn WorkExecutor> = Arc::new(crate::fleet_work_exec::InboxExecutor::new(&r.h1, &r.fid, &r.master.my_id()).with_jobs(fake.clone(), Quota::default()));
    r.h1.work_host_start(&r.fid, "alpha", caps(2), exec, Arc::new(|| WorkGate::Direct), clock(&r.c1)).unwrap();
    r.h1.work_host_tick().unwrap();
    (r, fake)
}

pub(super) fn offered(r: &Rig, spec: WorkSpec) {
    r.master.work_assign(spec).unwrap();
    r.master.settle();
    r.h1.settle();
}

#[test]
fn a_job_lease_waits_for_the_card_on_the_host_runs_on_the_fake_runner_and_its_result_comes_back_to_the_master() {
    let (r, fake) = job_rig("jobok");
    offered(&r, job_item("j1", &r.h1, 2000));
    assert_eq!(state(&r, "j1"), ItemState::NeedsApproval, "a job asks the person on the host every time, even under Direct");
    assert!(fake.started.lock().unwrap().is_empty(), "nothing runs before the card is answered");
    let card = r.h1.work_jobs().unwrap()[0].card.clone().expect("a card");
    assert!(card.summary.contains("Quick tests") && card.summary.contains("rust:1.99") && card.summary.contains("cargo test"), "the card says what runs: {card:?}");
    r.h1.work_card_answer("j1", true).unwrap();
    assert_eq!(state(&r, "j1"), ItemState::Running);
    let (spec, from) = fake.started.lock().unwrap()[0].clone();
    assert_eq!((spec.image.as_str(), spec.command.clone(), spec.cpu_m, spec.kind.as_str()), ("rust:1.99", vec!["cargo".to_string(), "test".to_string()], 2000, "test"));
    assert_eq!(spec.id.len(), 32, "the runner gets a job spec in the shape fleet jobs already use");
    assert!(!from.is_empty());
    *fake.log.lock().unwrap() = "running 96 tests\n96 passed; 0 failed\n".into();
    *fake.state.lock().unwrap() = Some(RunState::Exited(0));
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("j1").unwrap();
    assert_eq!(s.state, ItemState::Succeeded);
    let res = s.result.unwrap();
    assert!(res.summary.contains("done") && res.summary.contains("exit 0"), "{res:?}");
    let want = crate::fleet_job::JobResult::from_run("done", Some(0), "running 96 tests\n96 passed; 0 failed\n");
    assert_eq!(res.digest.0, format!("sha256:{}", want.log_sha256), "the digest names the log");
    assert!(r.h1.work_jobs().unwrap().is_empty());
}

#[test]
fn a_job_that_exits_with_an_error_a_start_that_fails_and_a_log_with_a_credential_each_end_in_words() {
    let (r, fake) = job_rig("jobbad");
    offered(&r, job_item("j1", &r.h1, 2000));
    r.h1.work_card_answer("j1", true).unwrap();
    *fake.log.lock().unwrap() = "error[E0432]\n".into();
    *fake.state.lock().unwrap() = Some(RunState::Exited(3));
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("j1").unwrap();
    assert_eq!(s.state, ItemState::Failed);
    assert!(matches!(&s.reason, Reason::Words(w) if w.contains("exit 3")), "{:?}", s.reason);

    // a log with a credential in it: the item succeeds, the log is withheld, and the summary says so
    *fake.state.lock().unwrap() = None;
    offered(&r, job_item("j2", &r.h1, 2000));
    r.h1.work_card_answer("j2", true).unwrap();
    *fake.log.lock().unwrap() = "token=abcdefghijklmnop0123456789\n".into();
    *fake.state.lock().unwrap() = Some(RunState::Exited(0));
    r.h1.work_host_tick().unwrap();
    let res = r.master.work_status("j2").unwrap().result.unwrap();
    assert!(res.summary.contains("withheld") && !res.summary.contains("abcdefghij"), "{res:?}");

    // the runner cannot start it: given back in words
    *fake.state.lock().unwrap() = None;
    *fake.refuse.lock().unwrap() = Some("the developer namespace is full".into());
    offered(&r, job_item("j3", &r.h1, 2000));
    r.h1.work_card_answer("j3", true).unwrap();
    let s = r.master.work_status("j3").unwrap();
    assert_ne!(s.state, ItemState::Running, "{s:?}");
}

#[test]
fn a_job_over_the_hosts_quota_is_never_started_and_a_no_on_the_card_runs_nothing() {
    let (r, fake) = job_rig("jobquota");
    offered(&r, job_item("big", &r.h1, 30_000));
    let _ = r.h1.work_card_answer("big", true);
    assert!(fake.started.lock().unwrap().is_empty(), "this computer gives a job at most 4 processors");
    assert_ne!(state(&r, "big"), ItemState::Running);
    offered(&r, job_item("no", &r.h1, 1000));
    r.h1.work_card_answer("no", false).unwrap();
    assert!(fake.started.lock().unwrap().is_empty());
    let s = r.master.work_status("no").unwrap();
    assert_eq!((s.state, s.reason), (ItemState::Failed, Reason::Denied));
}

#[test]
fn cancelling_a_running_job_stops_its_pod_on_the_host() {
    let (r, fake) = job_rig("jobstop");
    offered(&r, job_item("j1", &r.h1, 2000));
    r.h1.work_card_answer("j1", true).unwrap();
    r.master.work_cancel("j1").unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(fake.stopped.lock().unwrap().len(), 1, "the runner was told to stop the pod");
    assert_eq!(state(&r, "j1"), ItemState::Cancelled);
}

// ---------------------------------------------------------------------------------------------- the wiring: roles, timers, restart (F-FLEET-25)

/// A master and a host over real loopback sockets, started the way the core starts them: the channel's own timers run on fake clocks that
/// the test moves, and the roles are set through the role calls (which keep them in the role file).
struct Boot {
    m: Arc<Hub>,
    a: Arc<Hub>,
    fid: String,
    maddr: String,
    aaddr: String,
    mdir: std::path::PathBuf,
    adir: std::path::PathBuf,
    mc: Arc<AtomicU64>,
    ac: Arc<AtomicU64>,
    lines: Arc<Mutex<Vec<String>>>,
}

fn audit_into(h: &Hub, lines: &Arc<Mutex<Vec<String>>>) {
    let l = lines.clone();
    h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    // the test kit's wait (polls fast at first, panics with what was awaited), with the long budget these two-hub tests have always had
    iyakki_testkit::wait_for_state(std::time::Duration::from_secs(90), || if f() { Ok(()) } else { Err(format!("gave up waiting for: {what}")) });
}

/// Move a hub's work clock by `ms` until its master (or host) timer has run once more.
fn tick_once(h: &Hub, c: &Arc<AtomicU64>, master: bool, ms: u64) {
    let before = if master { h.work_ticks().0 } else { h.work_ticks().1 };
    wait_until("a timer run", || {
        c.fetch_add(ms, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(40));
        (if master { h.work_ticks().0 } else { h.work_ticks().1 }) > before
    });
}

fn boot(tag: &str) -> Boot {
    let (m, a) = (hub(&format!("{tag}m")), hub(&format!("{tag}a")));
    let maddr = up(&m, 1);
    let aaddr = up(&a, 2);
    let fid = pair(&m, &a, &maddr, "host-one");
    for _ in 0..3 {
        m.heartbeat_tick(&FixedSource(hb(1)));
        a.heartbeat_tick(&FixedSource(hb(2)));
    }
    let lines = Arc::new(Mutex::new(vec![]));
    audit_into(&m, &lines);
    audit_into(&a, &lines);
    let (mc, ac) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    m.set_work_clock(clock(&mc));
    a.set_work_clock(clock(&ac));
    // the person's "Trusted dev computer" switch is on at the host: work starts without a card
    a.set_dev_trusted(Arc::new(|| true));
    let (mdir, adir) = (m.dir.clone(), a.dir.clone());
    Boot { m, a, fid, maddr, aaddr, mdir, adir, mc, ac, lines }
}

fn said_in(lines: &Arc<Mutex<Vec<String>>>, what: &str) -> bool {
    lines.lock().unwrap().iter().any(|l| l.contains(what))
}

fn agent_pinned(id: &str, to: &Arc<Hub>) -> WorkSpec {
    let mut s = agent_item(id, 1);
    s.pin = Some(host_id_of(&to.my_id()));
    s
}

/// The channel of a computer after a restart: a new hub over the same folder, listening where it did.
fn restarted(dir: &std::path::Path, addr: &str, mc: &Arc<AtomicU64>, lines: &Arc<Mutex<Vec<String>>>, n: u64) -> Arc<Hub> {
    let h = Arc::new(Hub::load(dir).unwrap());
    audit_into(&h, lines);
    h.set_work_clock(clock(mc));
    h.set_dev_trusted(Arc::new(|| true));
    h.start_node(addr, Arc::new(FixedSource(hb(n)))).unwrap();
    h
}

#[test]
fn the_channels_timers_tick_the_master_and_the_host_by_themselves_and_a_role_that_is_off_runs_nothing() {
    let b = boot("timers");
    b.m.set_work_timers(true);
    b.a.set_work_timers(true);
    assert_eq!(b.m.work_ticks(), (0, 0));
    // no role yet: the timers run and do nothing
    tick_once_idle(&b.m, &b.mc);
    assert_eq!(b.m.work_ticks(), (0, 0), "no role, no tick");
    b.m.work_role_master_on(&b.fid).unwrap();
    b.a.work_role_host_on(&b.fid, "alpha", 2).unwrap();
    tick_once(&b.m, &b.mc, true, 1000);
    tick_once(&b.m, &b.mc, true, 1000);
    tick_once(&b.a, &b.ac, false, 10_000);
    assert!(b.m.work_ticks().0 >= 2 && b.a.work_ticks().1 >= 1);
    // the host's first tick said hello by itself: the master knows it
    let d = b.m.work_digest(None).unwrap();
    assert_eq!(d.hosts.len(), 1, "{d:?} {:?} ticks {:?} {:?}", b.lines.lock().unwrap(), b.m.work_ticks(), b.a.work_ticks());
    // an item assigned runs and finishes with nobody ticking anything by hand
    b.m.work_assign_to(&b.fid, agent_pinned("t1", &b.a), Some(b.a.my_id())).unwrap();
    b.m.settle();
    b.a.settle();
    wait_until("the item runs on the host", || b.m.work_status("t1").is_ok_and(|s| s.state == ItemState::Running));
    let inbox = crate::fleet_work_exec::inbox_id("t1");
    // The master shows the item Running as soon as the host has taken the lease; the lease reaches the host's inbox in the host's next tick, and `inbox_set`
    // does nothing for an item that is not there yet (KI-4910: on a busy machine the hand-back was set too early, was lost, and the item never succeeded).
    // So wait until the inbox holds it, then set the hand-back.
    wait_until("the lease is in the host's inbox", || b.a.work_inbox_view(&inbox).is_some());
    b.a.inbox_set(&inbox, "handed_back", "task-1", "");
    assert_eq!(b.a.work_inbox_view(&inbox).map(|v| v.0).as_deref(), Some("handed_back"), "the hand-back was taken");
    tick_once(&b.a, &b.ac, false, 10_000);
    iyakki_testkit::wait_for_state(std::time::Duration::from_secs(40), || {
        if b.m.work_status("t1").is_ok_and(|s| s.state == ItemState::Succeeded) {
            return Ok(());
        }
        let lines = b.lines.lock().unwrap();
        Err(format!("the result does not reach the master: master item {:?}; host inbox {:?}; host ticks {:?}; last audit lines {:?}", b.m.work_status("t1").map(|s| (s.state, s.reason)), b.a.work_inbox_view(&inbox), b.a.work_ticks(), lines.iter().rev().take(8).collect::<Vec<_>>()))
    });
    // switching the roles off stops the ticks and forgets the roles for the next start
    b.m.work_role_master_off().unwrap();
    b.a.work_role_host_off().unwrap();
    assert_eq!(b.m.work_roles().unwrap(), WorkRoles::default());
    let n = b.m.work_ticks();
    tick_once_idle(&b.m, &b.mc);
    assert_eq!(b.m.work_ticks(), n, "off: no more ticks");
    b.m.stop_node();
    b.a.stop_node();
}

/// The clock moves far past every due time and the timer thread is seen to look at it twice more (the first look may have read the old time): whatever was
/// due has been decided by then, so a count that did not move proves "nothing ran", with no quiet window to guess.
fn tick_once_idle(h: &Hub, c: &Arc<AtomicU64>) {
    c.fetch_add(60_000, Ordering::SeqCst);
    let seen = h.work_timer_passes();
    wait_until("the timer looked at the clock again", || h.work_timer_passes() >= seen + 2);
}

#[test]
fn a_restarted_master_restores_its_role_replays_its_ledger_keeps_the_lease_and_its_timers_run_again() {
    let b = boot("mrole");
    b.m.set_work_timers(true);
    b.a.set_work_timers(true);
    b.m.work_role_master_on(&b.fid).unwrap();
    b.a.work_role_host_on(&b.fid, "alpha", 2).unwrap();
    tick_once(&b.a, &b.ac, false, 10_000); // hello
    b.m.work_assign_to(&b.fid, agent_pinned("w1", &b.a), Some(b.a.my_id())).unwrap();
    b.m.settle();
    b.a.settle();
    wait_until("w1 runs", || b.m.work_status("w1").is_ok_and(|s| s.state == ItemState::Running));
    let fence = b.m.work_status("w1").unwrap().fence.unwrap();
    // the master's core restarts: everything of the process is gone; only the folder remains
    b.m.stop_node();
    let (m, mdir) = (b.m.clone(), b.mdir.clone());
    drop(m);
    let mc2 = Arc::new(AtomicU64::new(0));
    let m2 = restarted(&mdir, &b.maddr, &mc2, &b.lines, 1);
    assert!(said_in(&b.lines, "work.role.restored which=master"), "{:?}", b.lines.lock().unwrap());
    let s = m2.work_status("w1").unwrap();
    assert_eq!((s.state, s.fence), (ItemState::Running, Some(fence)), "the lease survived the restart");
    let before = m2.work_ticks().0;
    tick_once(&m2, &mc2, true, 1000);
    tick_once(&m2, &mc2, true, 1000);
    assert!(m2.work_ticks().0 >= before + 2, "the master's timer runs again without anyone starting it");
    // the host renews and finishes: the restarted master accepts it under the same fence
    b.a.inbox_set(&crate::fleet_work_exec::inbox_id("w1"), "handed_back", "task-1", "");
    wait_until("the restarted master accepts the result", || {
        tick_once(&b.a, &b.ac, false, 10_000);
        m2.work_status("w1").is_ok_and(|s| s.state == ItemState::Succeeded)
    });
    m2.stop_node();
    b.a.stop_node();
}

#[test]
fn a_restarted_host_restores_its_role_and_goes_on_with_the_lease_it_held() {
    let b = boot("hrole");
    b.m.set_work_timers(true);
    b.a.set_work_timers(true);
    b.m.work_role_master_on(&b.fid).unwrap();
    b.a.work_role_host_on(&b.fid, "alpha", 2).unwrap();
    tick_once(&b.a, &b.ac, false, 10_000);
    b.m.work_assign_to(&b.fid, agent_pinned("w1", &b.a), Some(b.a.my_id())).unwrap();
    b.m.settle();
    b.a.settle();
    wait_until("w1 runs", || b.m.work_status("w1").is_ok_and(|s| s.state == ItemState::Running));
    let fence = b.m.work_status("w1").unwrap().fence.unwrap();
    b.a.stop_node();
    let (a, adir) = (b.a.clone(), b.adir.clone());
    drop(a);
    let ac2 = Arc::new(AtomicU64::new(0));
    let a2 = restarted(&adir, &b.aaddr, &ac2, &b.lines, 2);
    assert!(said_in(&b.lines, "work.role.restored which=host"), "{:?}", b.lines.lock().unwrap());
    // its first tick says it restarted; the master confirms the lease; the next tick resumes the work
    tick_once(&a2, &ac2, false, 10_000);
    tick_once(&a2, &ac2, false, 10_000);
    let jobs = a2.work_jobs().unwrap();
    assert_eq!(jobs.len(), 1, "the saved lease is still there");
    assert_eq!(jobs[0].fence, fence);
    assert_eq!(b.m.work_status("w1").unwrap().state, ItemState::Running);
    a2.inbox_set(&crate::fleet_work_exec::inbox_id("w1"), "handed_back", "task-1", "");
    wait_until("the result reaches the master", || {
        tick_once(&a2, &ac2, false, 10_000);
        b.m.work_status("w1").is_ok_and(|s| s.state == ItemState::Succeeded)
    });
    b.m.stop_node();
    a2.stop_node();
}

#[test]
fn a_role_that_cannot_be_restored_is_said_in_words_and_kept_and_a_failing_tick_is_audited_once() {
    let b = boot("fail");
    b.m.work_role_master_on(&b.fid).unwrap();
    b.a.work_role_host_on(&b.fid, "alpha", 1).unwrap();
    // restoring when the master member is no longer known: audited, the file keeps the role
    b.a.work_host_stop();
    let roles = b.a.work_roles().unwrap();
    let mut broken = roles.clone();
    broken.host.as_mut().unwrap().master = "00".repeat(32);
    std::fs::write(b.adir.join("fleet/work/role.json"), serde_json::to_string(&broken).unwrap()).unwrap();
    b.a.work_roles_restore();
    assert!(said_in(&b.lines, "work.role.restore_failed which=host"), "{:?}", b.lines.lock().unwrap());
    assert_eq!(b.a.work_roles().unwrap(), broken, "nothing was dropped");
    assert!(b.a.work_jobs().is_err(), "no host role is running");
    // a damaged file is said, not guessed past
    std::fs::write(b.adir.join("fleet/work/role.json"), "{not json").unwrap();
    b.a.work_roles_restore();
    assert!(said_in(&b.lines, "work.role.restore_failed which=file"));
    // a tick that fails (the master's address is not known) is written once, not every ten seconds; coming back is written too
    std::fs::write(b.adir.join("fleet/work/role.json"), serde_json::to_string(&roles).unwrap()).unwrap();
    b.a.work_roles_restore();
    let mid = b.a.work_member(&b.fid, "alpha").unwrap();
    let addr = lock(&b.a.inner).fleets.get_mut(&b.fid).unwrap().peers.get_mut(&mid).unwrap().addr.take();
    for _ in 0..3 {
        b.a.work_timer_step(false);
    }
    let failed = b.lines.lock().unwrap().iter().filter(|l| l.starts_with("work.tick.failed which=host")).count();
    assert_eq!(failed, 1, "{:?}", b.lines.lock().unwrap());
    lock(&b.a.inner).fleets.get_mut(&b.fid).unwrap().peers.get_mut(&mid).unwrap().addr = addr;
    b.a.work_timer_step(false);
    assert!(said_in(&b.lines, "work.tick.recovered which=host"));
    b.m.stop_node();
    b.a.stop_node();
}

#[test]
fn only_the_persons_trusted_dev_computer_switch_lets_work_start_without_a_card_and_never_overrides_never() {
    let b = boot("trust");
    let mid = b.a.work_member(&b.fid, "alpha").unwrap();
    // the door has not told the hub anything: not trusted, so the gate asks
    let plain = hub("trustplain");
    assert!(!plain.dev_trusted());
    assert_eq!(plain.work_gate_for("x", plain.dev_trusted()), WorkGate::Ask);
    b.a.set_dev_trusted(Arc::new(|| false));
    assert_eq!(b.a.work_gate_for(&mid, b.a.dev_trusted()), WorkGate::Ask);
    b.a.set_dev_trusted(Arc::new(|| true));
    assert_eq!(b.a.work_gate_for(&mid, b.a.dev_trusted()), WorkGate::Direct);
    lock(&b.a.inner).config.accept = Accept::Never;
    assert_eq!(b.a.work_gate_for(&mid, b.a.dev_trusted()), WorkGate::Never, "Never stays Never on a trusted computer");
    lock(&b.a.inner).config.accept = Accept::Ask;
    // the role started from the person's choice reads the switch at the moment an offer arrives: with it off the item waits for a card
    b.m.work_role_master_on(&b.fid).unwrap();
    b.a.work_role_host_on(&b.fid, "alpha", 2).unwrap();
    b.a.set_dev_trusted(Arc::new(|| false));
    b.a.work_host_tick().unwrap();
    b.m.work_assign_to(&b.fid, agent_pinned("c1", &b.a), Some(b.a.my_id())).unwrap();
    b.m.settle();
    b.a.settle();
    assert_eq!(b.m.work_status("c1").unwrap().state, ItemState::NeedsApproval, "a start card waits on the host");
    b.m.stop_node();
    b.a.stop_node();
}

// ---------------------------------------------------------------------------------------------- slice 5: suggestions and commands (F-FLEET-28)

fn command_item(id: &str, to: &Arc<Hub>, c: Command) -> WorkSpec {
    let mut s = pinned(id, to);
    s.kind = WorkKind::Command;
    if matches!(c, Command::Shell { .. }) {
        s.approval = ApprovalPolicy::AlwaysAsk;
    }
    s.command = Some(c);
    s
}

fn tests_cmd() -> Command {
    Command::RunTests { profile: "quick".into() }
}

#[test]
fn advice_from_the_master_reaches_the_host_with_the_next_renewal_and_changes_no_state() {
    let r = rig("sugg");
    running(&r, "w1");
    let before = r.master.work_status("w1").unwrap();
    let sid = r.master.work_suggest("w1", "try the smaller test set first").unwrap();
    assert!(!sid.is_empty());
    assert_eq!(r.master.work_status("w1").unwrap(), before, "advice changes no item");
    // the master shows what it recorded
    assert_eq!(r.master.work_suggestions("w1").unwrap(), vec![(sid.clone(), "try the smaller test set first".to_string())]);
    // not yet at the host: it comes with the renewal
    assert!(r.e1.advice.lock().unwrap().is_empty());
    r.c1.store(10, Ordering::SeqCst);
    r.h1.work_host_tick().unwrap();
    assert_eq!(r.e1.advice.lock().unwrap().clone(), vec!["try the smaller test set first".to_string()]);
    assert_eq!(r.h1.work_advice().unwrap(), vec![("w1".to_string(), "try the smaller test set first".to_string())], "the person here can read it");
    // again at the next renewal: shown once
    r.c1.store(20, Ordering::SeqCst);
    r.h1.work_host_tick().unwrap();
    assert_eq!(r.e1.advice.lock().unwrap().len(), 1);
    assert_eq!(state(&r, "w1"), ItemState::Running);
    // the audit says that advice was given and how long, never the words
    assert!(said(&r, "work.suggest id=w1"));
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains("smaller test set")), "the words of advice are not in the audit");
}

#[test]
fn advice_about_an_unknown_item_or_with_a_credential_is_refused_and_nothing_is_recorded() {
    let r = rig("suggbad");
    running(&r, "w1");
    assert!(r.master.work_suggest("nope", "hello").is_err());
    let e = r.master.work_suggest("w1", "use token=abcdefghijklmnopqrstuv").unwrap_err();
    assert!(e.contains("never a credential"), "{e}");
    assert!(r.master.work_suggestions("w1").unwrap().is_empty());
    // a host that is not a master has no suggestion to record
    assert!(r.h1.work_suggest("w1", "hello").unwrap_err().contains("not the master"));
}

#[test]
fn advice_from_the_host_is_recorded_by_the_master_and_shown_there() {
    let r = rig("advise");
    running(&r, "w1");
    let before = r.master.work_status("w1").unwrap();
    r.h1.work_advise("w1", "the build needs the vendored crates").unwrap();
    r.master.settle();
    let have = r.master.work_suggestions("w1").unwrap();
    assert_eq!(have.len(), 1, "{have:?}");
    assert_eq!(have[0].1, "the build needs the vendored crates");
    assert_eq!(r.master.work_status("w1").unwrap().state, before.state);
    assert!(said(&r, "work.advice"));
    // a lease this host does not hold cannot be advised about
    assert!(r.h1.work_advise("nope", "hello").is_err());
}

#[test]
fn a_command_that_is_not_on_the_hosts_list_is_declined_in_words_audited_and_never_runs() {
    let r = rig("cmdno");
    r.master.work_assign(command_item("c1", &r.h1, tests_cmd())).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty(), "nothing ran");
    assert!(said(&r, "work.command.refused id=c1 name=run_tests"), "{:?}", r.lines.lock().unwrap());
    let s = r.master.work_status("c1").unwrap();
    assert_ne!(s.state, ItemState::Running, "{s:?}");
    assert!(r.master.work_digest(None).unwrap().counts.get("succeeded").is_none());
}

#[test]
fn a_command_on_the_list_runs_without_a_card_and_the_list_is_the_hosts_own_setting_that_survives_a_restart() {
    let r = rig("cmdyes");
    r.h1.work_policy_set("run_tests", true).unwrap();
    assert!(r.h1.work_policy().unwrap().allowed.contains("run_tests"));
    r.master.work_assign(command_item("c1", &r.h1, tests_cmd())).unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(r.e1.runs().len(), 1, "an allowed command runs");
    assert_eq!(state(&r, "c1"), ItemState::Running);
    assert!(r.h1.work_jobs().unwrap()[0].card.is_none(), "an allowed typed command asks nobody");
    assert!(said(&r, "work.command.allowed id=c1 name=run_tests"));
    // another command of the same kind of list is still refused
    r.master.work_assign(command_item("c2", &r.h1, Command::Build { target: "all".into() })).unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(r.e1.runs().len(), 1);
    // restart: the list is kept
    r.h1.work_host_stop();
    start_host(&r, 1);
    assert!(r.h1.work_policy().unwrap().allowed.contains("run_tests"));
    // taking a name off the list takes effect for the next command
    r.h1.work_policy_set("run_tests", false).unwrap();
    assert!(!r.h1.work_policy().unwrap().allowed.contains("run_tests"));
}

#[test]
fn shell_is_never_on_the_list_and_a_shell_line_always_waits_for_the_person_on_the_host() {
    let r = rig("shell");
    let e = r.h1.work_policy_set("shell", true).unwrap_err();
    assert!(e.contains("shell"), "{e}");
    assert!(r.h1.work_policy_set("rm_everything", true).is_err(), "an unknown name is refused");
    let line = Command::Shell { line: "ls -l".into() };
    // shell lines from the fleet are off: declined in words
    r.master.work_assign(command_item("s1", &r.h1, line.clone())).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty());
    assert!(said(&r, "work.command.refused id=s1 name=shell"));
    // switched on, and this host takes work without asking (the gate is Direct): the line STILL asks
    r.h1.work_shell_scope(true).unwrap();
    assert!(r.h1.work_policy().unwrap().shell_scope);
    r.master.work_assign(command_item("s2", &r.h1, line)).unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty(), "nothing runs before the person says yes");
    let card = r.h1.work_jobs().unwrap().into_iter().find(|j| j.work.0 == "s2").and_then(|j| j.card).expect("a card waits");
    assert!(card.summary.contains("s2") || !card.summary.is_empty());
    assert_eq!(state(&r, "s2"), ItemState::NeedsApproval);
    r.h1.work_card_answer("s2", true).unwrap();
    assert_eq!(r.e1.runs().len(), 1);
    // the line itself is never in the audit
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains("ls -l")), "{:?}", r.lines.lock().unwrap());
}

#[test]
fn what_a_command_prints_is_bounded_and_a_secret_in_it_is_never_sent_or_logged() {
    let r = rig("out");
    r.h1.work_policy_set("collect_logs", true).unwrap();
    r.master.work_assign(command_item("c1", &r.h1, Command::CollectLogs { lines: 400 })).unwrap();
    r.master.settle();
    r.h1.settle();
    let mut out: String = (1..=900).map(|i| format!("log line {i}\n")).collect();
    out.push_str("export TOKEN=abcdefghijklmnopqrstuvwxyz\n");
    out.push_str("tail line\n");
    r.e1.say(ExecEvent::Progress { work: WorkId::new("c1"), text: out.clone(), pct: 50, cost_cents: 0, tokens: 0 });
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("c1").unwrap();
    assert!(s.last_text.len() <= 200, "{}", s.last_text.len());
    assert!(s.last_text.contains("tail line"));
    assert!(!s.last_text.contains("abcdefghijklmnop"), "the secret did not travel");
    r.e1.say(ExecEvent::Done { work: WorkId::new("c1"), result: ResultRef { digest: Digest(format!("sha256:{}", "ab".repeat(32))), size: 1, summary: "password=abcdefghijklmnopqrstuv\nok".into() } });
    r.h1.work_host_tick().unwrap();
    let s = r.master.work_status("c1").unwrap();
    assert_eq!(s.state, ItemState::Succeeded);
    assert!(!s.result.unwrap().summary.contains("abcdefghijklmnop"));
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains("abcdefghijklmnop")));
}

// F-FLEET-28: what the Fleet page says about the commands a host runs for others and about the advice it was given
#[test]
fn the_page_lists_the_commands_a_host_may_be_asked_for_with_its_own_list_and_the_shell_switch_apart() {
    let r = rig("pagecmd");
    let none = r.h2.work_panel(&|i| i.to_string());
    assert!(none.commands.is_empty() && !none.shell_lines, "a computer that takes no work has no list to show");
    let p = r.h1.work_panel(&|i| i.to_string());
    let names: Vec<&str> = p.commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["build", "collect_logs", "git_fetch", "layer_versions", "run_tests"], "shell is never a name on the list");
    assert!(p.commands.iter().all(|c| !c.on), "nothing is on until the person says so");
    r.h1.work_policy_set("run_tests", true).unwrap();
    r.h1.work_shell_scope(true).unwrap();
    let p = r.h1.work_panel(&|i| i.to_string());
    assert!(p.commands.iter().find(|c| c.name == "run_tests").unwrap().on && p.shell_lines);
    assert!(!p.commands.iter().find(|c| c.name == "build").unwrap().on);
}

#[test]
fn the_advice_a_host_was_given_is_on_its_page_with_the_item_it_is_about() {
    let r = rig("pageadv");
    running(&r, "w1");
    assert!(r.h1.work_panel(&|i| i.to_string()).advice.is_empty());
    r.master.work_suggest("w1", "try the smaller test set first").unwrap();
    r.c1.store(10, Ordering::SeqCst);
    r.h1.work_host_tick().unwrap();
    let a = r.h1.work_panel(&|i| i.to_string()).advice;
    assert_eq!(a.len(), 1);
    assert_eq!((a[0].work.as_str(), a[0].text.as_str()), ("w1", "try the smaller test set first"));
}
