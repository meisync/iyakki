//! Fleet work: what a host says in its hello (F-FLEET-37, F-FLEET-36), the clock schedule of quiet hours and of a host's own drain
//! (F-FLEET-35), and the hub's side of the update drain (F-FLEET-36). The rig is the one of `work_wire_tests`; the clock is a number the
//! test moves, and the timer is called by hand.

use std::sync::atomic::{AtomicU32, Ordering};

use iyakki_work_model::*;

use super::work_wire_tests::{rig, running, said, state, Rig};
use super::*;
use crate::fleet_job::{Caps, JobRunner, JobSpec, RunState};
use crate::fleet_machine::MachineFacts;

const MON: u32 = 24 * 60;
fn at(day: u32, h: u32, m: u32) -> u32 {
    day * MON + h * 60 + m
}

fn wall(r: &Arc<Hub>) -> Arc<AtomicU32> {
    let w = Arc::new(AtomicU32::new(at(1, 12, 0)));
    let c = w.clone();
    r.set_work_wall(Arc::new(move || c.load(Ordering::SeqCst)));
    w
}

fn facts() -> MachineFacts {
    MachineFacts { cpus: 12, mem_mb: 32_000, gpu: false, images: vec!["rust:1.99".into()], tools: vec!["cargo".into()], models: vec!["vision".into()], layers: vec!["core=0.1.0-alpha.14".into(), "apps=0.1.0-alpha.14".into()] }
}

struct Runner;
impl JobRunner for Runner {
    fn caps(&self) -> Caps {
        Caps { cpu_free_m: 4000, mem_free_mb: 8000, gpu: true, images: vec!["node:22".into()] }
    }
    fn start(&self, _: &JobSpec, _: &str) -> Result<String, String> {
        Ok("h".into())
    }
    fn poll(&self, _: &str) -> RunState {
        RunState::Running
    }
    fn log(&self, _: &str) -> String {
        String::new()
    }
    fn stop(&self, _: &str) {}
}

fn restart_host(r: &Rig) {
    r.h1.work_host_stop();
    r.h1.work_role_host_on(&r.fid, "alpha", 2).unwrap();
    r.h1.work_host_tick().unwrap();
    r.master.settle();
    r.h1.settle();
}

// ------------------------------------------------------------------------------------------------ the schedule words

#[test]
fn a_window_belongs_to_the_day_it_starts_on_and_a_bad_window_is_said_in_words() {
    let q = QuietSchedule::parse("mon-fri 22:00-06:30").unwrap();
    assert!(q.contains(at(1, 23, 0)) && q.contains(at(2, 5, 0)) && q.contains(at(6, 5, 0)), "Monday night, Tuesday morning, and Friday night into Saturday");
    assert!(!q.contains(at(1, 5, 0)), "Monday 05:00 follows Sunday night, which is not a window day");
    assert!(!q.contains(at(0, 5, 0)) && !q.contains(at(6, 23, 0)) && !q.contains(at(3, 12, 0)));
    let all = QuietSchedule::parse("08:00-17:00").unwrap();
    assert!(all.contains(at(0, 8, 0)) && all.contains(at(5, 16, 59)) && !all.contains(at(5, 17, 0)), "from the start minute up to the end minute");
    let q = QuietSchedule::parse("sat,sun 00:00-23:59").unwrap();
    assert!(q.contains(at(0, 3, 0)) && q.contains(at(6, 12, 0)) && !q.contains(at(1, 12, 0)));
    let wrap = QuietSchedule::parse("fri-mon 20:00-04:00").unwrap();
    assert!(wrap.contains(at(0, 21, 0)) && wrap.contains(at(1, 21, 0)) && !wrap.contains(at(2, 21, 0)), "a range of days may wrap the week");
    for bad in ["", "22:00", "25:00-06:00", "22:00-22:00", "mon-xyz 22:00-06:00", "someday 22:00-06:00", "22:60-23:00", "22:00-06:30:00"] {
        assert!(QuietSchedule::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_masters_quiet_hours_follow_the_clock_at_the_edges_and_never_overrule_a_hand_switch() {
    let r = rig("sched-master");
    let w = wall(&r.master);
    let words = r.master.work_schedule_set("mon-fri 22:00-06:30", QuietRule::PauseRunning).unwrap();
    assert!(words.contains("mon-fri 22:00-06:30") && words.contains("paused"), "{words}");
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are off"), "noon: the window is not open");
    assert!(r.master.fd().join("work").join("schedule.json").is_file(), "kept for the next start");
    w.store(at(1, 23, 0), Ordering::SeqCst);
    r.master.work_schedule_step();
    let t = r.master.work_limits_text().unwrap();
    assert!(t.contains("Quiet hours are ON") && t.contains("paused"), "the window opened with the rule chosen: {t}");
    assert!(said(&r, "work.schedule.edge master quiet=on"));
    let n = r.lines.lock().unwrap().len();
    r.master.work_schedule_step();
    assert_eq!(r.lines.lock().unwrap().len(), n, "no edge, nothing written");
    w.store(at(2, 7, 0), Ordering::SeqCst);
    r.master.work_schedule_step();
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are off"));
    assert!(said(&r, "work.schedule.edge master quiet=off"));
    // a person switches quiet hours on by hand in the daytime: the schedule does not undo it at the next pass
    r.master.work_limits_set(Some(QuietRule::Finish), None).unwrap();
    w.store(at(2, 13, 0), Ordering::SeqCst);
    r.master.work_schedule_step();
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are ON"));
    // clearing the schedule ends what the schedule itself switched on, and only that
    r.master.work_quiet_off().unwrap();
    w.store(at(3, 22, 30), Ordering::SeqCst);
    r.master.work_schedule_step();
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are ON"));
    let cleared = r.master.work_schedule_clear().unwrap();
    assert!(cleared.contains("No schedule"), "{cleared}");
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are off"));
}

#[test]
fn only_the_master_sets_a_schedule_a_bad_window_changes_nothing_and_without_a_clock_nothing_acts() {
    let r = rig("sched-refuse");
    assert!(r.h1.work_schedule_set("22:00-06:00", QuietRule::Finish).unwrap_err().contains("not the master"));
    assert!(r.master.work_schedule_set("22:00-22:00", QuietRule::Finish).unwrap_err().contains("same time"));
    assert!(r.master.work_schedule_words().unwrap().contains("No schedule"));
    let words = r.master.work_schedule_set("00:00-23:59", QuietRule::Finish).unwrap();
    assert!(words.contains("No clock is set"), "{words}");
    assert!(r.master.work_limits_text().unwrap().contains("Quiet hours are off"), "no clock: no edge");
}

#[test]
fn a_hosts_own_quiet_hours_make_it_drain_and_end_only_the_drain_the_schedule_made() {
    let r = rig("sched-host");
    let w = wall(&r.h1);
    w.store(at(1, 3, 0), Ordering::SeqCst);
    let words = r.h1.work_host_quiet_set(Some("00:00-12:00")).unwrap();
    assert!(words.contains("drains by itself during 00:00-12:00"), "{words}");
    assert!(r.h1.work_drain_state().unwrap().draining, "inside the window the host takes nothing new");
    assert!(said(&r, "work.schedule.edge host drain=on"));
    r.h1.settle();
    r.master.settle();
    r.master.work_assign(WorkSpec::simple("w1")).unwrap();
    r.h1.work_host_tick().unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(r.e1.runs().is_empty(), "a draining host is given nothing");
    w.store(at(1, 13, 0), Ordering::SeqCst);
    r.h1.work_schedule_step();
    assert!(!r.h1.work_drain_state().unwrap().draining);
    assert!(said(&r, "work.schedule.edge host drain=off"));
    r.h1.work_host_tick().unwrap();
    r.master.settle();
    r.h1.settle();
    assert_eq!(r.e1.runs().len(), 1, "after the window the host asks for work and gets it");
    // a drain a person started is not ended by the schedule
    r.h1.work_drain_for_update().unwrap();
    w.store(at(2, 3, 0), Ordering::SeqCst);
    r.h1.work_schedule_step();
    w.store(at(2, 13, 0), Ordering::SeqCst);
    r.h1.work_schedule_step();
    assert!(r.h1.work_drain_state().unwrap().draining, "the person's drain stays");
    // taking the schedule away while the schedule's own drain is on takes work again
    r.h1.work_drain_release().unwrap();
    w.store(at(3, 3, 0), Ordering::SeqCst);
    r.h1.work_schedule_step();
    assert!(r.h1.work_drain_state().unwrap().draining);
    r.h1.work_host_quiet_set(None).unwrap();
    assert!(!r.h1.work_drain_state().unwrap().draining);
}

#[test]
fn a_damaged_schedule_file_is_said_once_in_the_audit_log_and_never_acts() {
    let r = rig("sched-damaged");
    let _w = wall(&r.h2);
    let d = r.h2.fd().join("work");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("schedule.json"), "{ not json").unwrap();
    r.h2.work_schedule_step();
    r.h2.work_schedule_step();
    let n = r.lines.lock().unwrap().iter().filter(|l| l.contains("work.schedule.failed") && l.contains("damaged")).count();
    assert_eq!(n, 1, "one line per change of the error");
    assert!(r.h2.work_schedule_words().unwrap_err().contains("damaged"));
}

// ------------------------------------------------------------------------------------------------ the hello

#[test]
fn a_hosts_hello_carries_what_the_machine_really_has_and_the_master_keeps_it() {
    let r = rig("hello-facts");
    r.h1.set_work_facts(Arc::new(facts));
    restart_host(&r);
    let c = r.master.work_host_caps(&r.h1.my_id()).unwrap().expect("the master knows the host");
    assert_eq!((c.slots, c.cpus, c.mem_mb, c.gpu), (2, 12, 32_000, false));
    assert_eq!((c.images, c.tools, c.models), (vec!["rust:1.99".to_string()], vec!["cargo".to_string()], vec!["vision".to_string()]));
    assert_eq!(c.layers, vec!["apps=0.1.0-alpha.14".to_string(), "core=0.1.0-alpha.14".to_string()], "the versions of its layers, for the update and for a result");
    assert!(r.master.work_host_caps("no-such-member").unwrap().is_none());
}

#[test]
fn the_job_runner_adds_its_images_and_gpu_to_what_the_host_says() {
    let r = rig("hello-jobs");
    r.h1.set_work_job_runner(Arc::new(Runner), crate::fleet_job::Quota::default());
    r.h1.set_work_facts(Arc::new(facts));
    restart_host(&r);
    let c = r.master.work_host_caps(&r.h1.my_id()).unwrap().unwrap();
    assert!(c.gpu && c.images.contains(&"node:22".to_string()) && c.images.contains(&"rust:1.99".to_string()) && c.tools.contains(&"job-runner".to_string()) && c.tools.contains(&"cargo".to_string()), "{c:?}");
}

#[test]
fn an_item_that_needs_a_gpu_an_image_or_more_memory_goes_only_to_a_host_whose_words_say_it_has_them() {
    let r = rig("hello-fit");
    let mut f = facts();
    f.gpu = true;
    f.images.push("node:22".into());
    let mut caps = HostCaps { slots: 2, ..Default::default() };
    f.apply(&mut caps);
    r.h1.work_host_stop();
    r.h1.work_host_start(&r.fid, "alpha", caps, r.e1.clone(), Arc::new(|| WorkGate::Direct), super::work_wire_tests::clock(&r.c1)).unwrap();
    r.h1.work_host_tick().unwrap();
    let mut spec = WorkSpec::simple("needs-gpu");
    spec.requires.gpu = true;
    spec.requires.images = vec!["node:22".into()];
    r.master.work_assign(spec).unwrap();
    let mut big = WorkSpec::simple("needs-more-memory");
    big.requires.mem_mb = 64_000;
    r.master.work_assign(big).unwrap();
    for _ in 0..3 {
        r.h1.work_host_tick().unwrap();
        r.master.settle();
        r.h1.settle();
    }
    let ran: Vec<String> = r.e1.runs().into_iter().map(|x| x.0).collect();
    assert_eq!(ran, ["needs-gpu"], "the item that needs more than the host has waits");
    assert_eq!(state(&r, "needs-more-memory"), ItemState::Blocked, "no host fits it, and the master says so instead of leaving it to wait unseen");
}

// ------------------------------------------------------------------------------------------------ the hub's side of the update hook

#[test]
fn the_update_hook_of_the_hub_says_not_ready_while_an_item_runs_and_ready_when_it_is_done() {
    use crate::devmode::centre::UpdateDrain;
    let r = rig("update-hook");
    running(&r, "w1");
    let (ready, words) = UpdateDrain::begin(&*r.h1).unwrap();
    assert!(!ready && words.contains("holds 1 item"), "{words}");
    r.h1.settle();
    r.master.settle();
    r.e1.say(ExecEvent::Done { work: WorkId::new("w1"), result: super::work_wire_tests::result(1) });
    r.h1.work_host_tick().unwrap();
    r.master.settle();
    r.h1.settle();
    assert!(UpdateDrain::begin(&*r.h1).unwrap().0, "nothing held: the update may be written");
    UpdateDrain::release(&*r.h1);
    assert!(said(&r, "work.drain on=false reason=update"));
    assert!(!r.h1.work_drain_state().unwrap().draining);
}
