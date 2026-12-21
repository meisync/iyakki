use crate::installstrip::*;

fn job(id: &str, title: &str, done: usize, of: usize, pct: u8, state: StripState) -> StripJob {
    StripJob { id: id.into(), title: title.into(), start: false, steps_done: done, steps: of, percent: pct, state }
}

#[test]
fn nothing_to_show_hides_the_strip() {
    assert_eq!(strip(&[], &[]), Strip::default());
    let ended = [job("a", "A", 2, 2, 100, StripState::Done), job("b", "B", 0, 2, 0, StripState::Cancelled)];
    let s = strip(&ended, &[]);
    assert!(!s.visible && s.count == 0 && s.cancel.is_none() && s.text.is_empty(), "{s:?}");
}

#[test]
fn one_running_job_reads_with_its_step_and_percent_and_offers_cancel() {
    let s = strip(&[job("ffmpeg", "Media tools", 1, 5, 20, StripState::Running)], &[]);
    assert_eq!(s.text, "Installing Media tools, step 2 of 5, 20%");
    assert_eq!((s.visible, s.percent, s.count, s.cancel.as_deref(), s.failed), (true, Some(20), 1, Some("ffmpeg"), 0));
    // the last step is never past the end; a start-up job says Starting
    let mut j = job("svc", "Sync", 5, 5, 100, StripState::Running);
    j.start = true;
    assert_eq!(strip(&[j], &[]).text, "Starting Sync, step 5 of 5, 100%");
    // a job with no steps has no step part
    assert_eq!(strip(&[job("x", "X", 0, 0, 0, StripState::Running)], &[]).text, "Installing X, 0%");
}

#[test]
fn a_waiting_job_alone_says_it_waits() {
    let s = strip(&[job("a", "A", 0, 3, 0, StripState::Queued)], &[]);
    assert_eq!(s.text, "A is waiting");
    assert_eq!((s.percent, s.count, s.cancel.as_deref()), (None, 1, Some("a")));
}

#[test]
fn several_jobs_collapse_to_a_count_with_the_mean_percent_and_no_single_cancel() {
    let jobs = [job("a", "A", 1, 2, 50, StripState::Running), job("b", "B", 0, 2, 0, StripState::Running), job("c", "C", 0, 1, 0, StripState::Queued), job("d", "D", 1, 1, 100, StripState::Done)];
    let s = strip(&jobs, &[]);
    assert_eq!(s.text, "3 jobs");
    assert_eq!((s.count, s.percent, s.cancel), (3, Some(17), None));
}

#[test]
fn a_failure_stays_until_dismissed_and_says_why() {
    let failed = job("lib", "Library", 0, 2, 0, StripState::Failed("download refused".into()));
    let blocked = job("app", "App", 0, 1, 0, StripState::Blocked("blocked: needs lib failed".into()));
    let s = strip(&[failed.clone()], &[]);
    assert_eq!((s.visible, s.failed, s.count, s.percent), (true, 1, 0, None));
    assert_eq!(s.text, "Library failed: download refused");
    let s2 = strip(&[failed.clone(), blocked.clone()], &[]);
    assert_eq!((s2.text.as_str(), s2.failed), ("2 jobs failed", 2));
    // dismissed ones go; the strip hides when nothing is left
    assert_eq!(strip(&[failed.clone(), blocked.clone()], &["lib".to_string()]).failed, 1);
    assert!(!strip(&[failed, blocked], &["lib".to_string(), "app".to_string()]).visible);
}

#[test]
fn work_in_progress_shows_a_failure_count_beside_it() {
    let jobs = [job("a", "A", 0, 2, 0, StripState::Running), job("b", "B", 0, 1, 0, StripState::Failed("no space".into()))];
    let s = strip(&jobs, &[]);
    assert_eq!(s.text, "Installing A, step 1 of 2, 0% (1 failed)");
    assert_eq!((s.failed, s.cancel.as_deref(), s.count), (1, Some("a"), 1));
}

#[test]
fn texts_are_short_enough_for_the_bar() {
    let long = "x".repeat(200);
    let s = strip(&[job("a", &long, 0, 2, 0, StripState::Running)], &[]);
    assert!(s.text.chars().count() <= 80, "{}", s.text.chars().count());
    assert!(s.text.contains("step 1 of 2"), "the step and percent survive the cut: {}", s.text);
}
