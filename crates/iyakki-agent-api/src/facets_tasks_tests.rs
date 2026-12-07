use super::*;
use std::sync::Mutex;

/// A manager that overrides nothing: every answer is the trait's default.
struct Bare;
impl TaskMgr for Bare {}

fn err_of<T>(r: Result<T, String>) -> String {
    match r {
        Err(e) => e,
        Ok(_) => panic!("expected the default to refuse"),
    }
}

#[test]
fn the_unavailable_answer_for_tasks_has_its_exact_words() {
    assert_eq!(UNAVAILABLE_TASKS, "unavailable: this core does not serve this call");
}

#[test]
fn a_bare_manager_runs_no_tasks_and_reports_zero_concurrency() {
    let m = Bare;
    assert_eq!(m.concurrency(), 0);
    m.set_concurrency(4);
    assert_eq!(m.concurrency(), 0, "the default ignores the setting");
    assert_eq!(m.effective_concurrency(), 0);
    assert_eq!(m.counts(), (0, 0, 0));
}

#[test]
fn a_bare_manager_has_no_approvals_log_chat_or_tasks() {
    let m = Bare;
    assert!(m.approvals().is_empty());
    assert!(m.log("t1").is_empty());
    assert!(m.chat("t1").is_empty());
    assert!(m.list().is_empty());
    assert!(m.waiting_on("t1").is_empty());
    assert!(m.get("t1").is_none());
    assert!(m.owner_of("row").is_none());
    assert!(m.mode("t1").is_none());
}

#[test]
fn a_bare_manager_refuses_every_action_with_the_unavailable_words() {
    let m = Bare;
    assert_eq!(err_of(m.stop("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.resume("t1", "go on")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.pause("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.retry("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.rebase("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.merge("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.keep("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.discard("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.guide("t1", "try again")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.diff("t1")), UNAVAILABLE_TASKS);
    assert_eq!(err_of(m.run_tests("t1", "cargo", &["test".to_string()])), UNAVAILABLE_TASKS);
}

#[test]
fn a_bare_manager_keeps_auto_assign_off() {
    let m = Bare;
    assert!(matches!(m.auto_assign(), AutoAssign::Off));
}

#[test]
fn a_bare_manager_hands_out_an_opaque_handle_that_is_unit() {
    let m = Bare;
    let h = m.agent_manager_any();
    assert!(h.downcast_ref::<()>().is_some());
}

#[test]
fn a_bare_manager_accepts_a_memory_source_and_a_poll_without_effect() {
    let m = Bare;
    m.set_memory_source(Some(Arc::new(|| Some(1024))));
    m.poll();
    m.shutdown();
    assert_eq!(m.counts(), (0, 0, 0));
}

#[test]
fn a_bare_tasks_facet_opens_no_manager_and_has_no_cluster() {
    struct NoTasks;
    impl TasksFacet for NoTasks {}
    let f = NoTasks;
    assert!(f.open(Path::new("/home/pat/ws"), Path::new("/home/pat/features")).is_none());
    assert!(f.cluster().is_none());
}

#[test]
fn the_task_hooks_start_with_nothing_wired() {
    let h = TaskHooksIn::default();
    assert!(h.audit.is_none());
    assert!(h.notify.is_none());
    assert!(h.record.is_none());
    assert!(h.cluster.is_none());
}

#[test]
fn a_clone_of_empty_task_hooks_is_still_empty() {
    let h = TaskHooksIn::default().clone();
    assert!(h.audit.is_none() && h.notify.is_none() && h.record.is_none() && h.cluster.is_none());
}

#[test]
fn a_wired_audit_hook_is_called_with_its_two_strings() {
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let s2 = seen.clone();
    let h = TaskHooksIn { audit: Some(Arc::new(move |a: &str, d: &str| s2.lock().unwrap().push((a.to_string(), d.to_string())))), ..Default::default() };
    (h.audit.as_ref().unwrap())("task.stop", "t1");
    assert_eq!(*seen.lock().unwrap(), vec![("task.stop".to_string(), "t1".to_string())]);
}
