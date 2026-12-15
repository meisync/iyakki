//! Detached jobs as work items of the ledger (F-IDE-103), written first (docs/development/TDD-RULE.md): a job shows in the digest and in `work_status`
//! with its label, progress and session; a finished one ends its item; cancel and forget go through the ledger and ask first; pause is refused in words;
//! a person reaches only their own jobs; an item whose job left the list does not stay running.
//!
//! Real jobs (`sh` in a temp folder, the real ledger files); a job waits for the test on a named pipe, so there is no sleep and no polling of the clock.
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code (it runs real `sh` and `mkfifo` in temp folders)
#[cfg(test)]
use super::*;
use crate::jobs::{Cmd, Jobs, Spec};
use crate::work_facet::RealWork;
use crate::work_ledger::forget_user;
use iyakki_agent_api::WorkApi;
use std::path::PathBuf;
use std::time::Duration;

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-wj", tag)
}

fn ok(_: &Path) -> Result<(), String> {
    Ok(())
}

/// A job that blocks on a pipe until the test writes to it, then exits with `code`.
fn waiting_job(d: &Path, user: &str, workspace: &str, label: &str, code: i32) -> (Jobs, Job, PathBuf) {
    let jobs = Jobs::new(&d.join("jobs"));
    let fifo = d.join(format!("go-{label}"));
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let cmd = format!("echo 'step 1'; cat '{}' >/dev/null; echo 'last words'; exit {code}", fifo.display());
    let job = jobs.start(user, &Spec { label: label.into(), cmd: Cmd::Shell(cmd), cwd: d.to_path_buf(), workspace: workspace.into() }, &ok).unwrap();
    (jobs, job, fifo)
}

fn release(fifo: &Path) {
    std::fs::write(fifo, "go").unwrap();
}

#[test]
fn a_running_job_is_a_work_item_in_its_workspaces_session_with_its_label_and_shows_in_the_digest() {
    let d = dir("running");
    let (jobs, job, fifo) = waiting_job(&d, "ann", "proj", "build the docs", 0);
    let w = RealWork::new(&d);
    let id = work_id(&job.id);
    let s = w.status("ann", &id).unwrap();
    assert_eq!(s.state, "running", "{s:?}");
    let dg = w.digest("ann", "proj").unwrap();
    assert_eq!(dg.count("running"), 1, "{dg:?}");
    assert_eq!(w.digest("ann", "other").unwrap().count("running"), 0, "another workspace's digest does not hold it");
    assert_eq!(w.digest("ann", "").unwrap().count("running"), 1);
    // a job started outside the IDE belongs to the chat session
    let (_, loose, f_loose) = waiting_job(&d, "ann", "", "loose", 0);
    assert_eq!(w.status("ann", &work_id(&loose.id)).unwrap().state, "running");
    assert_eq!(w.digest("ann", "chat").unwrap().count("running"), 1);
    release(&fifo);
    release(&f_loose);
    jobs.wait("ann", &loose.id, Duration::from_secs(30)).unwrap();
    jobs.wait("ann", &job.id, Duration::from_secs(30)).unwrap();
    forget_user(&d, "ann");
}

#[test]
fn a_job_that_ends_ends_its_item_as_succeeded_or_failed_and_says_how() {
    let d = dir("ends");
    let (jobs, ok_job, f1) = waiting_job(&d, "ann", "proj", "fine", 0);
    let (_, bad_job, f2) = waiting_job(&d, "ann", "proj", "broken", 3);
    let w = RealWork::new(&d);
    assert_eq!(w.digest("ann", "proj").unwrap().count("running"), 2);
    release(&f1);
    release(&f2);
    jobs.wait("ann", &ok_job.id, Duration::from_secs(30)).unwrap();
    jobs.wait("ann", &bad_job.id, Duration::from_secs(30)).unwrap();
    assert_eq!(w.status("ann", &work_id(&ok_job.id)).unwrap().state, "succeeded");
    let bad = w.status("ann", &work_id(&bad_job.id)).unwrap();
    assert_eq!(bad.state, "failed");
    assert!(bad.reason.contains("exit 3") && bad.reason.contains("last words"), "{bad:?}");
    forget_user(&d, "ann");
}

#[test]
fn a_job_that_was_already_over_when_the_ledger_first_looked_is_not_entered() {
    let d = dir("history");
    let jobs = Jobs::new(&d.join("jobs"));
    let done = jobs.start("ann", &Spec { label: "quick".into(), cmd: Cmd::Shell("true".into()), cwd: d.clone(), workspace: "proj".into() }, &ok).unwrap();
    jobs.wait("ann", &done.id, Duration::from_secs(30)).unwrap();
    let w = RealWork::new(&d);
    assert_eq!(w.digest("ann", "").unwrap().counts.len(), 0, "history is the job list's, not the ledger's");
    assert!(w.status("ann", &work_id(&done.id)).is_err());
    forget_user(&d, "ann");
}

#[test]
fn cancel_through_the_ledger_asks_first_and_then_stops_the_job_and_ends_the_item() {
    let d = dir("cancel");
    let (jobs, job, fifo) = waiting_job(&d, "ann", "proj", "long", 0);
    let w = RealWork::new(&d);
    let id = work_id(&job.id);
    assert_eq!(w.status("ann", &id).unwrap().state, "running");
    let q = w.cancel("ann", &id, false).unwrap();
    assert!(!q.done && q.text.contains(&id), "{q:?}");
    assert!(jobs.get("ann", &job.id).unwrap().running(), "a question stops nothing");
    let r = w.cancel("ann", &id, true).unwrap();
    assert!(r.done, "{r:?}");
    assert_eq!(jobs.get("ann", &job.id).unwrap().state, iyakki_shared::jobs::State::Stopped);
    assert_eq!(w.status("ann", &id).unwrap().state, "cancelled");
    assert_eq!(w.digest("ann", "proj").unwrap().count("running"), 0);
    let _ = fifo;
    forget_user(&d, "ann");
}

#[test]
fn a_job_cannot_be_paused_and_a_running_one_cannot_be_forgotten_but_a_finished_one_leaves_the_list() {
    let d = dir("pause-forget");
    let (jobs, job, fifo) = waiting_job(&d, "ann", "proj", "x", 0);
    let w = RealWork::new(&d);
    let id = work_id(&job.id);
    assert_eq!(w.status("ann", &id).unwrap().state, "running");
    let e = w.pause("ann", &id, true).unwrap_err();
    assert!(e.contains("cannot be paused"), "{e}");
    assert!(jobs.get("ann", &job.id).unwrap().running());
    let e = w.forget("ann", &id, true).unwrap_err();
    assert!(e.contains("still runs"), "{e}");
    release(&fifo);
    jobs.wait("ann", &job.id, Duration::from_secs(30)).unwrap();
    assert!(!w.forget("ann", &id, false).unwrap().done, "the question first");
    assert!(jobs.visible_all("ann").iter().any(|j| j.id == job.id), "a question removes nothing");
    assert!(w.forget("ann", &id, true).unwrap().done);
    assert!(!jobs.visible_all("ann").iter().any(|j| j.id == job.id), "the finished job left the list");
    forget_user(&d, "ann");
}

#[test]
fn a_person_reaches_only_their_own_jobs_through_the_ledger() {
    let d = dir("own");
    let (jobs, job, fifo) = waiting_job(&d, "ann", "proj", "mine", 0);
    let w = RealWork::new(&d);
    let id = work_id(&job.id);
    assert_eq!(w.status("ann", &id).unwrap().state, "running");
    assert!(w.status("bob", &id).is_err(), "bob's ledger has no such item");
    assert!(w.cancel("bob", &id, true).unwrap_err().contains("no job behind"), "bob cannot stop ann's job");
    assert!(jobs.get("ann", &job.id).unwrap().running());
    release(&fifo);
    jobs.wait("ann", &job.id, Duration::from_secs(30)).unwrap();
    forget_user(&d, "ann");
    forget_user(&d, "bob");
}

#[test]
fn an_item_whose_job_left_the_list_before_the_ledger_saw_it_end_is_not_left_running() {
    let d = dir("gone");
    let (jobs, job, _fifo) = waiting_job(&d, "ann", "proj", "gone", 0);
    let w = RealWork::new(&d);
    let id = work_id(&job.id);
    assert_eq!(w.status("ann", &id).unwrap().state, "running");
    // the job is stopped and removed from the list directly (the Runs screen), with no read of the ledger in between
    jobs.stop("ann", &job.id, Duration::from_millis(200)).unwrap();
    jobs.dismiss("ann", &job.id).unwrap();
    let s = w.status("ann", &id).unwrap();
    assert_eq!(s.state, "cancelled", "{s:?}");
    assert_eq!(w.digest("ann", "").unwrap().count("running"), 0);
    forget_user(&d, "ann");
}

#[test]
fn the_snapshot_of_a_job_carries_names_and_numbers_only() {
    let j = Job { id: "j7".into(), label: "build".into(), command: "make SECRET=hunter2".into(), cwd: "/w".into(), owner: "ann".into(), workspace: "proj".into(), pid: 1, state: iyakki_shared::jobs::State::Running, started_ms: 1, ended_ms: 0, progress: Some(41.6), last_line: "compiling".into(), last_active_ms: 0, dismissed: false };
    let s = snap_of(&j);
    assert_eq!((s.id.as_str(), s.title.as_str(), s.workspace.as_str(), s.pct, s.text.as_str()), ("job-j7", "build", "proj", 42, "compiling"));
    assert!(!format!("{s:?}").contains("hunter2"), "the command line never goes to the ledger");
    assert_eq!(job_of("job-j7"), Some("j7"));
    assert_eq!(job_of("task-t1"), None);
    assert_eq!(job_of("job-"), None);
}
