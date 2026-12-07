//! Tests of work started from the ledger's side (F-IDE-100), written before the code: `assign` makes the item first and the workspace's manager
//! starts the task as the executor; cancel, pause and forget are asked through the ledger and change nothing without a yes. Real `git` in temporary
//! folders, fake runs, the real ledger files; no sleeps.

use std::sync::Arc;

use super::*;
use crate::tasks::Status;
use crate::work_bg_tests::kit::*;
use crate::work_facet::RealWork;
use iyakki_agent_api::{TaskMgr, WorkApi};

const BIG: fn() -> Option<u64> = || Some(64u64 << 30);

fn open(svc: &Arc<Services>, user: &str, root: &std::path::Path, runs: &Arc<Runs>) -> Arc<dyn TaskMgr> {
    let m = svc.tasks_facet().open_for(user, root, &root.join("FEATURES.md")).unwrap();
    m.set_memory_source(Some(Arc::new(BIG)));
    m.set_runner(runs.runner());
    m
}

#[test]
fn an_assigned_item_exists_in_the_ledger_before_the_task_and_the_manager_starts_it() {
    let (svc, root, runs) = (svc("assign-ok"), repo("assign-ok"), Runs::new());
    let m = open(&svc, "as-ann", &root, &runs);
    let facet = RealWork::new(svc.dir());
    let session = for_data(svc.dir()).workspaces("as-ann")[0].session.clone();
    let q = facet.assign("as-ann", &session, "write the docs", "write the docs for the picker", false).unwrap();
    assert!(!q.done && q.text.contains(&session), "the question first, nothing started: {q:?}");
    assert!(m.list().is_empty(), "a question makes no task");
    let r = facet.assign("as-ann", &session, "write the docs", "write the docs for the picker", true).unwrap();
    assert!(r.done, "{r:?}");
    let work = r.text.split_whitespace().find(|w| w.starts_with("task-")).expect("the answer names the item").trim_end_matches('.').to_string();
    let id = crate::work_mirror::task_of(&work).unwrap().to_string();
    wait_status(&*m, &id, Status::Running);
    let st = facet.status("as-ann", &work).unwrap();
    assert_eq!(st.state, "running", "{st:?}");
    runs.release(1);
    wait_status(&*m, &id, Status::Done);
}

#[test]
fn a_task_that_cannot_be_made_leaves_a_cancelled_item_proving_the_item_came_first() {
    let (svc, root, runs) = (svc("assign-bad"), repo("assign-bad"), Runs::new());
    let _m = open(&svc, "as-ann", &root, &runs);
    let hub = for_data(svc.dir());
    let session = hub.workspaces("as-ann")[0].session.clone();
    let mut n = nt("bad row");
    n.rows = vec!["F-NOPE-1".into()];
    let e = hub.assign("as-ann", &session, n).unwrap_err();
    assert!(e.contains("no board row"), "{e}");
    let w = crate::work_ledger::for_user(svc.dir(), "as-ann").unwrap();
    let items = w.open_items();
    assert!(items.is_empty(), "nothing stays open: {items:?}");
    let all = RealWork::new(svc.dir()).watch("as-ann", 0, 50).unwrap();
    assert!(all.events.iter().any(|e| e.kind == "state" && e.what == "queued") && all.events.iter().any(|e| e.kind == "state" && e.what == "cancelled"), "{:?}", all.events);
    assert!(hub.assign("as-ann", "no-such-session", nt("x")).unwrap_err().contains("no workspace"));
    assert!(hub.assign("as-bob", &session, nt("x")).is_err(), "another person's workspace is not reachable");
}

#[test]
fn cancel_pause_and_forget_ask_first_then_go_through_the_workspaces_manager() {
    let (svc, root, runs) = (svc("assign-ops"), repo("assign-ops"), Runs::new());
    let m = open(&svc, "as-ann", &root, &runs);
    let facet = RealWork::new(svc.dir());
    let (a, b, c) = (m.spawn(nt("a")).unwrap(), m.spawn(nt("b")).unwrap(), m.spawn(nt("c")).unwrap());
    wait_status(&*m, &a, Status::Running);
    wait_status(&*m, &b, Status::Running);
    wait_status(&*m, &c, Status::Running);
    let (wa, wb) = (crate::work_mirror::work_id(&a), crate::work_mirror::work_id(&b));
    // asks first: nothing changes
    assert!(!facet.pause("as-ann", &wa, false).unwrap().done && !facet.cancel("as-ann", &wb, false).unwrap().done);
    assert_eq!(status(&*m, &a), Status::Running);
    assert_eq!(status(&*m, &b), Status::Running);
    assert!(facet.pause("as-ann", &wa, true).unwrap().done);
    wait_status(&*m, &a, Status::Paused);
    assert!(facet.cancel("as-ann", &wb, true).unwrap().done);
    wait_status(&*m, &b, Status::Failed);
    // forget drops a task that is not active (its tree goes): refused while it runs
    let wc = crate::work_mirror::work_id(&c);
    assert!(facet.forget("as-ann", &wc, true).unwrap_err().contains("stop"), "an active task is stopped first");
    assert!(facet.forget("as-ann", &crate::work_mirror::work_id(&b), true).unwrap().done);
    wait_status(&*m, &b, Status::Discarded);
    // another person's items and made-up ids are refused in words
    assert!(facet.cancel("as-bob", &wc, true).unwrap_err().contains("no task"));
    assert!(facet.cancel("as-ann", "no-such", true).is_err());
    runs.release(3);
}
