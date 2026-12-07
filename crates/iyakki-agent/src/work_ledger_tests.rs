//! Tests of the core's work ledger (F-IDE-92, F-IDE-93), written first (docs/development/TDD-RULE.md): tasks become items, the file is replayed
//! after a crash, a restart suspends what ran, a Keep session goes on after sign-out, a card waits, the digest says names and numbers only.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-wl", tag)
}

/// A clock the test moves.
fn clock() -> (Clock, Arc<AtomicU64>) {
    let t = Arc::new(AtomicU64::new(1000));
    let c = t.clone();
    (Arc::new(move || c.load(Ordering::SeqCst)), t)
}

fn snap(id: &str, st: SnapState) -> TaskSnap {
    TaskSnap { id: id.into(), title: format!("{id} title"), workspace: "iyakki-src".into(), rows: vec!["F-A-1".into()], branch: format!("feat/{id}"), state: st, text: String::new(), pct: 0, cost_cents: 0, tokens: 0, card: None, needs_secret: false }
}

#[derive(Default)]
struct Rec {
    resumed: Mutex<Vec<String>>,
    halted: Mutex<Vec<String>>,
    asked: Mutex<Vec<(String, String)>>,
}
impl WorkExecutor for Rec {
    fn resume(&self, w: &str) {
        self.resumed.lock().unwrap().push(w.into());
    }
    fn halt(&self, w: &str) {
        self.halted.lock().unwrap().push(w.into());
    }
    fn ask(&self, w: &str, c: &Card) {
        self.asked.lock().unwrap().push((w.into(), c.id.clone()));
    }
}

fn count(d: &WorkDigest, word: &str) -> u32 {
    d.counts.get(word).copied().unwrap_or(0)
}

#[test]
fn a_queued_task_is_a_queued_item_and_a_running_one_is_leased_to_this_computer() {
    let d = dir("lease");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Queued)).unwrap();
    assert_eq!(count(&w.digest(None), "queued"), 1);
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let st = w.status("task-t1").unwrap();
    assert_eq!(st.state, ItemState::Running);
    assert_eq!(st.host.as_ref().map(|h| h.as_str()), Some(LOCAL));
    assert_eq!(count(&w.digest(None), "running"), 1);
}

#[test]
fn a_task_that_was_already_over_when_first_seen_is_not_entered() {
    let d = dir("old");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t9", SnapState::Merged)).unwrap();
    assert!(w.status("task-t9").is_err());
    assert!(w.digest(None).counts.is_empty());
}

#[test]
fn progress_cost_and_the_end_of_a_task_reach_the_item() {
    let d = dir("prog");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    let mut t = snap("task-t1", SnapState::Running);
    w.observe(&t).unwrap();
    t.text = "step 2 of 5".into();
    t.pct = 40;
    t.cost_cents = 12;
    t.tokens = 3000;
    w.observe(&t).unwrap();
    let st = w.status("task-t1").unwrap();
    assert_eq!((st.pct, st.cost_cents, st.tokens, st.last_text.as_str()), (40, 12, 3000, "step 2 of 5"));
    t.state = SnapState::Done;
    t.text = "all rows verified".into();
    w.observe(&t).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Succeeded);
    let dg = w.digest(None);
    assert_eq!((count(&dg, "succeeded"), dg.cost_cents), (1, 12));
}

#[test]
fn a_failed_and_a_discarded_task_end_their_items() {
    let d = dir("end");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut f = snap("task-t1", SnapState::Failed);
    f.text = "the tests failed".into();
    w.observe(&f).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Failed);
    w.observe(&snap("task-t2", SnapState::Queued)).unwrap();
    w.observe(&snap("task-t2", SnapState::Discarded)).unwrap();
    assert_eq!(w.status("task-t2").unwrap().state, ItemState::Cancelled);
}

#[test]
fn a_failed_task_the_person_retries_is_an_item_that_runs_again() {
    let d = dir("retry");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut f = snap("task-t1", SnapState::Failed);
    f.text = "the tests failed".into();
    w.observe(&f).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Failed);
    w.observe(&snap("task-t1", SnapState::Queued)).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Queued, "retried: round again");
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Running);
}

#[test]
fn a_repeated_snapshot_writes_nothing() {
    let d = dir("same");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let before = std::fs::metadata(d.join("work.ledger")).unwrap().len();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    assert_eq!(std::fs::metadata(d.join("work.ledger")).unwrap().len(), before);
}

#[test]
fn the_digest_is_names_and_numbers_only() {
    let d = dir("names");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    let mut t = snap("task-t1", SnapState::Running);
    t.text = "SECRET-LOOKING progress text".into();
    w.observe(&t).unwrap();
    let json = serde_json::to_string(&w.digest(None)).unwrap();
    assert!(!json.contains("SECRET"), "{json}");
    assert!(!json.contains("title"), "a title is content: {json}");
}

// --------------------------------------------------------------------------------------------------------------------------- restart

#[test]
fn after_a_core_restart_the_replay_gives_the_same_digest() {
    let d = dir("replay");
    let (c, _) = clock();
    let before = {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
        w.observe(&snap("task-t2", SnapState::Queued)).unwrap();
        let mut t = snap("task-t3", SnapState::Running);
        t.cost_cents = 7;
        w.observe(&t).unwrap();
        w.digest(None)
    };
    let w = WorkLedger::open(&d, c).unwrap();
    let after = w.digest(None);
    assert_eq!(after.counts, before.counts);
    assert_eq!((after.cost_cents, after.needs_approval.clone(), after.blocked.clone()), (before.cost_cents, before.needs_approval.clone(), before.blocked.clone()));
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Running);
}

#[test]
fn a_power_cut_in_the_middle_of_a_record_loses_only_that_record() {
    let d = dir("torn");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    }
    // the writer died halfway through the next line
    let p = d.join("work.ledger");
    let mut text = std::fs::read_to_string(&p).unwrap();
    text.push_str("99 0badc0de {\"rec\":\"cance");
    std::fs::write(&p, text).unwrap();
    let w = WorkLedger::open(&d, c).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Running, "the good records are all there");
    w.observe(&snap("task-t2", SnapState::Queued)).unwrap();
    // and the file is whole again: a third open reads everything without complaint
    drop(w);
    let (c2, _) = clock();
    let w = WorkLedger::open(&d, c2).unwrap();
    assert!(w.status("task-t2").is_ok());
}

#[test]
fn a_damaged_line_in_the_middle_is_refused_not_guessed_past() {
    let d = dir("bad");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
        w.observe(&snap("task-t2", SnapState::Queued)).unwrap();
    }
    let p = d.join("work.ledger");
    let text = std::fs::read_to_string(&p).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[2] = lines[2].replacen("rec", "rex", 1);
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    let err = WorkLedger::open(&d, c).err().expect("refused");
    assert!(err.contains("damaged"), "{err}");
}

/// A ledger in `tag` whose task ran and was left running (the core stopped), ready for ONE restart.
fn ran_then_stopped(tag: &str) -> (PathBuf, Clock) {
    let d = dir(tag);
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c.clone()).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    drop(w);
    (d, c)
}

#[test]
fn after_a_restart_with_the_setting_off_nothing_resumes_and_the_item_waits_on_the_restart_card() {
    let (d, c) = ran_then_stopped("resume-off");
    let rec = Arc::new(Rec::default());
    let w = WorkLedger::open_with(&d, c, Arc::new(|| false), rec.clone()).unwrap();
    assert!(rec.resumed.lock().unwrap().is_empty(), "no agent starts unasked after a restart");
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Running, "the lease is still the item's");
}

#[test]
fn after_a_restart_with_the_setting_on_the_executor_is_asked_to_resume_once() {
    let (d, c) = ran_then_stopped("resume-on");
    let rec = Arc::new(Rec::default());
    let w = WorkLedger::open_with(&d, c, Arc::new(|| true), rec.clone()).unwrap();
    assert_eq!(rec.resumed.lock().unwrap().as_slice(), ["task-t1"], "{:?}", w.status("task-t1"));
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::Running);
}

#[test]
fn a_second_restart_while_the_same_item_ran_gives_it_back_instead_of_looping() {
    let (d, c) = ran_then_stopped("twice");
    drop(WorkLedger::open_with(&d, c.clone(), Arc::new(|| true), Arc::new(NoExecutor)).unwrap());
    let rec = Arc::new(Rec::default());
    let w = WorkLedger::open_with(&d, c, Arc::new(|| true), rec.clone()).unwrap();
    assert!(rec.resumed.lock().unwrap().is_empty(), "the second restart resumes nothing");
    assert_ne!(w.status("task-t1").unwrap().state, ItemState::Running);
}

#[test]
fn an_item_on_the_restart_card_is_given_back_after_ten_minutes() {
    let d = dir("card10");
    let (c, t) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    }
    let w = WorkLedger::open(&d, c).unwrap();
    assert_eq!(w.settle_restart_cards().unwrap().len(), 0);
    t.fetch_add(RESTART_CARD_TICKS - 1, Ordering::SeqCst);
    assert!(w.settle_restart_cards().unwrap().is_empty(), "not yet");
    t.fetch_add(1, Ordering::SeqCst);
    assert_eq!(w.settle_restart_cards().unwrap(), vec!["task-t1".to_string()]);
    assert_ne!(w.status("task-t1").unwrap().state, ItemState::Running);
}

#[test]
fn the_person_can_resume_an_item_from_the_restart_card() {
    let d = dir("pick");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    }
    let w = WorkLedger::open(&d, c).unwrap();
    let rec = Arc::new(Rec::default());
    w.set_executor(rec.clone());
    w.resume_after_restart("task-t1").unwrap();
    assert_eq!(rec.resumed.lock().unwrap().as_slice(), ["task-t1"]);
}

// --------------------------------------------------------------------------------------------------------------------------- cards

fn waiting_card() -> TaskSnap {
    let mut t = snap("task-t1", SnapState::NeedsYou);
    t.card = Some(("call-9".into(), "run cargo publish".into()));
    t
}

#[test]
fn a_card_makes_the_item_wait_for_approval_and_the_digest_names_it() {
    let d = dir("card");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    w.observe(&waiting_card()).unwrap();
    let dg = w.digest(None);
    assert_eq!(dg.needs_approval, vec![WorkId::new("task-t1")]);
    assert_eq!(w.status("task-t1").unwrap().card.unwrap().id, "call-9");
}

#[test]
fn no_time_passing_answers_a_card() {
    let d = dir("nocard");
    let (c, t) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    w.observe(&waiting_card()).unwrap();
    t.fetch_add(10 * 24 * 3600, Ordering::SeqCst);
    let _ = w.settle_restart_cards();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::NeedsApproval, "ten days later it still waits");
}

#[test]
fn with_durable_cards_the_card_survives_a_restart_and_is_raised_again() {
    let d = dir("durable");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.set_durable_cards(true).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
        w.observe(&waiting_card()).unwrap();
    }
    let rec = Arc::new(Rec::default());
    let w = WorkLedger::open_with(&d, c, Arc::new(|| false), rec.clone()).unwrap();
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::NeedsApproval);
    assert_eq!(rec.asked.lock().unwrap().as_slice(), [("task-t1".to_string(), "call-9".to_string())]);
}

#[test]
fn by_default_a_card_does_not_survive_a_restart_as_today() {
    let d = dir("nodurable");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        assert!(!w.durable_cards(), "off by default");
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
        w.observe(&waiting_card()).unwrap();
    }
    let rec = Arc::new(Rec::default());
    let w = WorkLedger::open_with(&d, c, Arc::new(|| false), rec.clone()).unwrap();
    assert!(rec.asked.lock().unwrap().is_empty());
    assert_ne!(w.status("task-t1").unwrap().state, ItemState::NeedsApproval, "the card was given back in words, not kept");
}

// --------------------------------------------------------------------------------------------------------------------------- sign-out

#[test]
fn keep_is_off_by_default_and_survives_a_restart() {
    let d = dir("keep");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        assert!(!w.keep("iyakki-src"));
        w.set_keep("iyakki-src", true).unwrap();
        assert!(w.keep("iyakki-src"));
    }
    let w = WorkLedger::open(&d, c).unwrap();
    assert!(w.keep("iyakki-src"));
    assert_eq!(w.kept(), vec!["iyakki-src".to_string()]);
}

#[test]
fn sign_out_stops_a_session_that_is_not_kept_in_words() {
    let d = dir("so1");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    let rec = Arc::new(Rec::default());
    w.set_executor(rec.clone());
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let rep = w.sign_out(false).unwrap();
    assert!(rep.continued.is_empty());
    assert_eq!(rep.stopped.len(), 1);
    assert!(rep.stopped[0].1.contains("not marked Keep"), "{rep:?}");
    assert_eq!(rec.halted.lock().unwrap().as_slice(), ["task-t1"], "the executor was told to stop");
    assert!(w.status("task-t1").unwrap().paused);
    assert!(w.paused_why("task-t1").contains("not marked Keep"));
}

#[test]
fn sign_out_lets_a_keep_session_go_on() {
    let d = dir("so2");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    let rec = Arc::new(Rec::default());
    w.set_executor(rec.clone());
    w.set_keep("iyakki-src", true).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let rep = w.sign_out(false).unwrap();
    assert_eq!(rep.continued, vec!["task-t1".to_string()]);
    assert!(rep.stopped.is_empty());
    assert!(rec.halted.lock().unwrap().is_empty());
    assert!(!w.status("task-t1").unwrap().paused);
}

#[test]
fn a_keep_session_that_needs_a_secret_does_not_go_on() {
    let d = dir("so3");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.set_keep("iyakki-src", true).unwrap();
    let mut t = snap("task-t1", SnapState::Running);
    t.needs_secret = true;
    w.observe(&t).unwrap();
    let rep = w.sign_out(false).unwrap();
    assert!(rep.continued.is_empty(), "{rep:?}");
    assert!(rep.stopped[0].1.contains("secret"), "{rep:?}");
}

#[test]
fn an_item_that_waits_for_a_card_keeps_waiting_through_sign_out() {
    let d = dir("so4");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    w.observe(&waiting_card()).unwrap();
    let rep = w.sign_out(false).unwrap();
    assert_eq!(rep.waiting, vec!["task-t1".to_string()]);
    assert!(rep.stopped.is_empty() && rep.continued.is_empty());
    assert_eq!(w.status("task-t1").unwrap().state, ItemState::NeedsApproval);
    assert_eq!(w.status("task-t1").unwrap().card.unwrap().id, "call-9", "the card is kept");
}

#[test]
fn a_locked_encrypted_home_pauses_everything_even_a_keep_session() {
    let d = dir("so5");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.set_keep("iyakki-src", true).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let rep = w.sign_out(true).unwrap();
    assert!(rep.continued.is_empty());
    assert_eq!(rep.stopped, vec![("task-t1".to_string(), "home is locked".to_string())]);
    assert_eq!(w.paused_why("task-t1"), "home is locked");
}

#[test]
fn at_the_next_sign_in_what_was_paused_goes_on_by_the_saved_place() {
    let d = dir("si");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    let rec = Arc::new(Rec::default());
    w.set_executor(rec.clone());
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    w.sign_out(true).unwrap();
    let went = w.sign_in().unwrap();
    assert_eq!(went, vec!["task-t1".to_string()]);
    assert!(!w.status("task-t1").unwrap().paused);
    assert_eq!(w.paused_why("task-t1"), "");
    assert_eq!(rec.resumed.lock().unwrap().as_slice(), ["task-t1"]);
}

#[test]
fn the_reason_of_a_sign_out_pause_survives_a_core_restart() {
    let d = dir("so6");
    let (c, _) = clock();
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        w.observe(&snap("task-t1", SnapState::Running)).unwrap();
        w.sign_out(false).unwrap();
    }
    let w = WorkLedger::open(&d, c).unwrap();
    assert!(w.paused_why("task-t1").contains("not marked Keep"));
    assert!(w.status("task-t1").unwrap().paused);
}

// --------------------------------------------------------------------------------------------------------------------------- watch

#[test]
fn watch_gives_what_happened_since_a_cursor() {
    let d = dir("watch");
    let (c, _) = clock();
    let w = WorkLedger::open(&d, c).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let first = w.watch(0, 100);
    assert!(!first.events.is_empty() && !first.compacted);
    let cur = first.next;
    assert!(w.watch(cur, 100).events.is_empty());
    let mut t = snap("task-t1", SnapState::Running);
    t.text = "halfway".into();
    t.pct = 50;
    w.observe(&t).unwrap();
    let more = w.watch(cur, 100);
    assert!(more.events.iter().any(|e| matches!(&e.what, EventKind::Progress { pct: 50, .. })), "{more:?}");
}

#[test]
fn one_ledger_per_person_and_a_bad_account_name_is_refused() {
    let d = dir("who");
    let a = for_user(&d, "ann").unwrap();
    let a2 = for_user(&d, "ann").unwrap();
    assert!(Arc::ptr_eq(&a, &a2));
    let b = for_user(&d, "bob").unwrap();
    a.observe(&snap("task-t1", SnapState::Queued)).unwrap();
    assert!(b.status("task-t1").is_err(), "bob does not see ann's items");
    assert!(for_user(&d, "../evil").is_err());
}

#[test]
fn the_core_service_killed_at_any_byte_of_the_file_reopens_and_can_write_again() {
    // the service dies between two records, or in the middle of one: every cut of the file opens (never a refusal), the history only grows with the cut,
    // the uncut file shows everything, and the reopened ledger takes new records
    let d = dir("everycut");
    let (c, _) = clock();
    let mut seen: Vec<u64> = vec![];
    {
        let w = WorkLedger::open(&d, c.clone()).unwrap();
        for (id, st) in [("task-t1", SnapState::Queued), ("task-t1", SnapState::Running), ("task-t2", SnapState::Running), ("task-t1", SnapState::Done), ("task-t2", SnapState::Failed)] {
            let mut t = snap(id, st);
            t.text = "step".into();
            w.observe(&t).unwrap();
            let dg = w.digest(None);
            seen.push(dg.cursor);
        }
    }
    let whole = std::fs::read(d.join("work.ledger")).unwrap();
    let mut last_cursor = 0;
    for cut in (0..=whole.len()).step_by(37).chain([whole.len()]) {
        let e = dir(&format!("cut{cut}"));
        std::fs::write(e.join("work.ledger"), &whole[..cut]).unwrap();
        let w = WorkLedger::open(&e, c.clone()).unwrap_or_else(|err| panic!("a cut at byte {cut} of {} refuses to open: {err}", whole.len()));
        let dg = w.digest(None);
        assert!(dg.cursor >= last_cursor, "the history grows with the cut: {} then {} at {cut}", last_cursor, dg.cursor);
        last_cursor = dg.cursor;
        // never more items than the service ever had
        assert!(dg.counts.values().sum::<u32>() <= 2, "{:?} at {cut}", dg.counts);
        // and it can write again
        w.observe(&snap("task-t9", SnapState::Queued)).unwrap();
        let _ = std::fs::remove_dir_all(&e);
    }
    assert_eq!(last_cursor, *seen.last().unwrap(), "the uncut file shows everything");
}
