//! The workspace chat's run reports itself to the core's ledger (F-IDE-107), written first: begin, steps, a card, pause and stop requests the run reads, the end;
//! over the REAL work facet in a temporary data folder, and over a core that serves no ledger (the run goes on, the report just says so once).
use super::*;
use iyakki_agent::work_ledger::forget_user;
use iyakki_agent_api::NoWork;

fn data(tag: &str) -> std::path::PathBuf {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    iyakki_agent::testdir::outside_project("iyakki-cr", tag)
}

fn real(d: &std::path::Path) -> Arc<dyn WorkApi> {
    Arc::new(iyakki_agent::work_facet::RealWork::new(d))
}

#[test]
fn a_run_begins_steps_waits_and_ends_in_the_ledger_and_reads_the_requests_between_steps() {
    let d = data("life");
    let w = real(&d);
    let mut r = ChatRunReporter::new(w.clone(), "cr-ann", "r1", "proj", "fix the parser");
    r.begin();
    assert_eq!(w.status("cr-ann", "chat-r1").unwrap().state, "running");
    r.step("reading the tests", 30);
    let s = w.status("cr-ann", "chat-r1").unwrap();
    assert_eq!((s.pct, s.last_text.as_str()), (30, "reading the tests"));
    r.waiting("c1", "Run `cargo test`?");
    assert_eq!(w.status("cr-ann", "chat-r1").unwrap().state, "needs_approval");
    r.step("going on", 60);
    assert_eq!(w.status("cr-ann", "chat-r1").unwrap().state, "running");
    assert_eq!(r.control(), RunControl::Go);
    assert!(w.pause("cr-ann", "chat-r1", true).unwrap().done);
    assert_eq!(r.control(), RunControl::Pause);
    r.paused();
    assert!(w.status("cr-ann", "chat-r1").unwrap().paused);
    r.step("resumed", 61);
    assert_eq!(r.control(), RunControl::Go);
    assert!(w.cancel("cr-ann", "chat-r1", true).unwrap().done);
    assert_eq!(r.control(), RunControl::Stop);
    r.stopped();
    assert_eq!(w.status("cr-ann", "chat-r1").unwrap().state, "cancelled");
    forget_user(&d, "cr-ann");
}

#[test]
fn a_run_that_finishes_says_done_or_failed_and_a_core_without_a_ledger_never_stops_the_run() {
    let d = data("end");
    let w = real(&d);
    let mut ok = ChatRunReporter::new(w.clone(), "cr-bob", "a", "proj", "t");
    ok.begin();
    ok.finish(true, "all tests pass");
    assert_eq!(w.status("cr-bob", "chat-a").unwrap().state, "succeeded");
    let mut bad = ChatRunReporter::new(w.clone(), "cr-bob", "b", "proj", "t");
    bad.begin();
    bad.finish(false, "the model refused");
    assert_eq!(w.status("cr-bob", "chat-b").unwrap().state, "failed");
    let mut none = ChatRunReporter::new(Arc::new(NoWork), "cr-bob", "c", "proj", "t");
    none.begin();
    none.step("x", 1);
    assert_eq!(none.control(), RunControl::Go, "no ledger: nothing asks anything of the run");
    assert!(none.unavailable(), "said once that the core serves no ledger");
    forget_user(&d, "cr-bob");
}
