//! The master's work on a REAL ledger file across restarts (lane test-b, 2026-12-10): plans, fences, suggestions, quiet hours and the
//! fleet cap are written to the file after every step, the master is dropped and rebuilt from the file alone, and the rebuilt master
//! must be the one that was dropped. The model alone (no file) is tested in plans_limits.rs, item_machine.rs and commands_s5.rs.

mod common;
use common::*;
use iyakki_work_model::file::LedgerFile;
use iyakki_work_model::*;

struct Disk {
    file: LedgerFile,
    path: std::path::PathBuf,
}

/// Removes the folder when the test ends, whether it passed or not.
struct Guard(std::path::PathBuf);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn disk(tag: &str) -> (Disk, Guard) {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("iyakki-ledger-flow-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("work.ledger");
    (Disk { file: LedgerFile::open(&path).unwrap().file, path }, Guard(d))
}

impl Disk {
    /// Writes what the master added since the last call (the core appends after every change, before any answer).
    fn save(&mut self, m: &Master) {
        let from = self.file.next_index() as usize;
        self.file.append(&m.ledger()[from..]).unwrap();
    }
    /// The process ends and starts again: a master rebuilt from the file alone.
    fn restart(self, now: Tick) -> (Disk, Master) {
        let Disk { file, path } = self;
        drop(file);
        let again = LedgerFile::open(&path).unwrap();
        assert!(!again.torn_tail);
        let m = Master::recover(Config::default(), again.records, now).unwrap();
        (Disk { file: again.file, path }, m)
    }
}

fn step(title: &str, deps: &[usize]) -> PlanStep {
    PlanStep { title: title.into(), goal: format!("do {title}"), files: vec![], depends_on: deps.to_vec(), optional_on: vec![], on_failure_of: vec![] }
}

#[test]
fn a_plan_survives_a_restart_from_the_file_and_runs_in_order_to_its_end() {
    let (mut d, _g) = disk("plan");
    let mut m = master();
    join(&mut m, "a", 2, 0);
    let plan = Plan::from_steps("p1", "ship it", &[step("build", &[]), step("test", &[0]), step("publish", &[1])]).unwrap();
    m.plan_propose(plan, 1).unwrap();
    d.save(&m);
    // the person has not accepted: after a restart the plan still waits and nothing is offered
    let (mut d, mut m) = d.restart(2);
    assert_eq!(m.plan_status(&PlanId::new("p1")).unwrap().state, PlanState::Proposed);
    join(&mut m, "a", 2, 2);
    assert!(want(&mut m, "a", 2, 3).is_empty());
    m.plan_accept(&PlanId::new("p1"), 4).unwrap();
    d.save(&m);
    let (mut d, mut m) = d.restart(5);
    join(&mut m, "a", 2, 5);
    assert_eq!(state_of(&m, "p1-1"), ItemState::Queued);
    assert_eq!(state_of(&m, "p1-2"), ItemState::Blocked);
    finish(&mut m, "a", "p1-1", 6);
    d.save(&m);
    // restart in the middle of the plan: step 2 is now ready, step 3 still waits
    let (mut d, mut m) = d.restart(7);
    join(&mut m, "a", 2, 7);
    assert_eq!(state_of(&m, "p1-1"), ItemState::Succeeded);
    assert_eq!(state_of(&m, "p1-2"), ItemState::Queued);
    assert_eq!(state_of(&m, "p1-3"), ItemState::Blocked);
    finish(&mut m, "a", "p1-2", 8);
    finish(&mut m, "a", "p1-3", 9);
    d.save(&m);
    let (_d, m) = d.restart(10);
    assert_eq!(state_of(&m, "p1-3"), ItemState::Succeeded);
    assert_eq!(m.plan_status(&PlanId::new("p1")).unwrap().state, PlanState::Accepted);
}

#[test]
fn a_fence_that_was_given_up_stays_stale_after_a_restart_from_the_file() {
    let (mut d, _g) = disk("fence");
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    let old = run(&mut m, "a", "w1", 2);
    d.save(&m);
    // host a is cut off: its lease runs out (30 ticks without a sign of life) and the item goes to b
    renew(&mut m, "b", &[], 40);
    m.tick(40);
    m.tick(41);
    d.save(&m);
    // (the item was lost once, so it waits out its backoff first)
    let (mut d, mut m) = d.restart(142);
    join(&mut m, "b", 1, 142);
    let fresh = want(&mut m, "b", 1, 143).into_iter().find(|g| g.work == wid("w1")).expect("the item is offered to b");
    assert_ne!(fresh.fence, old.fence);
    assert_eq!(start(&mut m, "b", &fresh, 143), Some(Verdict::Accepted));
    d.save(&m);
    // the cut-off host comes back with the old fence: refused, before and after another restart
    assert_eq!(complete(&mut m, "a", &old, result(1), 144), Some(Verdict::Stale));
    let (mut d, mut m) = d.restart(145);
    assert_eq!(complete(&mut m, "a", &old, result(1), 146), Some(Verdict::Stale));
    assert_eq!(complete(&mut m, "b", &fresh, result(2), 147), Some(Verdict::Accepted));
    d.save(&m);
    let (_d, m) = d.restart(148);
    assert_eq!(state_of(&m, "w1"), ItemState::Succeeded);
}

#[test]
fn quiet_hours_the_fleet_cap_and_advice_come_back_from_the_file_unchanged() {
    let (mut d, _g) = disk("limits");
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    m.set_fleet_cap(Some(50), 2).unwrap();
    m.set_quiet_with(true, QuietRule::PauseRunning, 3);
    m.suggest(Suggestion { id: "s1".into(), about: wid("w1"), text: "try the smaller test first".into() }, 4).unwrap();
    d.save(&m);
    let words = m.limits_words();
    let (_d, m2) = d.restart(5);
    assert_eq!(m2.fleet_cap(), Some(50));
    assert_eq!(m2.limits_words(), words, "the limits read the same in words");
    assert!(m2.limits_words().iter().any(|l| l.to_lowercase().contains("quiet hours")));
    assert_eq!(m2.suggestions(&wid("w1")).len(), 1);
    assert_eq!(m2.suggestions(&wid("w1"))[0].text, "try the smaller test first");
    assert_eq!(m2.state().items, m.state().items, "the items of the rebuilt master are the ones of the dropped master");
}
