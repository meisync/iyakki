//! The `job` kind carries what a build or test run needs (F-FLEET-18 over the master of F-FLEET-25/26): the image, the command as a list, the
//! limits. No other kind may carry it, and a job without it is refused when it is assigned.

mod common;
use common::*;
use iyakki_work_model::*;

fn job(id: &str) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    s.kind = WorkKind::Job;
    s.job = Some(JobParams { kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into(), "test".into()], cpu_m: 2000, mem_mb: 4096, gpu: false, timeout_s: 1800, source: "release/alpha.14".into() , source_sha256: String::new() });
    s
}

#[test]
fn a_job_item_names_its_job_and_no_other_kind_may_carry_one() {
    assert!(job("j1").check().is_ok());
    let mut bare = job("j2");
    bare.job = None;
    assert_eq!(bare.check().unwrap_err().code, ErrorCode::BadRequest, "a job without its parameters");
    let mut task = WorkSpec::simple("t1");
    task.job = job("x").job;
    assert_eq!(task.check().unwrap_err().code, ErrorCode::BadRequest, "an agent task carrying a job");
}

#[test]
fn the_parameters_of_a_job_are_plain_and_bounded_and_never_a_secret() {
    for edit in [
        |j: &mut JobParams| j.image = "bad image".into(),
        |j: &mut JobParams| j.command = vec![],
        |j: &mut JobParams| j.command = vec!["x".repeat(600)],
        |j: &mut JobParams| j.command = vec!["curl".into(), "-H".into(), "token=abcdefghijklmnop0123456789".into()],
        |j: &mut JobParams| j.timeout_s = 0,
        |j: &mut JobParams| j.command = (0..40).map(|i| format!("a{i}")).collect(),
    ] {
        let mut s = job("j");
        edit(s.job.as_mut().unwrap());
        assert!(s.check().is_err(), "{:?}", s.job);
    }
}

#[test]
fn a_job_item_is_assigned_leased_and_completed_like_any_other() {
    let mut m = master();
    join(&mut m, "h", 1, 0);
    m.assign(job("j1"), 1).unwrap();
    let g = want(&mut m, "h", 1, 2);
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].spec.job, job("j1").job, "the lease carries the job parameters");
    start(&mut m, "h", &g[0], 3);
    assert_eq!(complete(&mut m, "h", &g[0], result(1), 4), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "j1"), ItemState::Succeeded);
}

#[test]
fn an_old_ledger_line_without_job_parameters_still_reads() {
    let s: WorkSpec = serde_json::from_str(r#"{"id":"a","idem_key":"a","title":"a"}"#).unwrap();
    assert!(s.job.is_none());
    assert!(!serde_json::to_string(&s).unwrap().contains("job"), "nothing is written for a spec without one");
}
