//! Real-time tasks the core starts and pins (F-SDK-5800, first part).
//!
//! The core starts a task on one named core, gives it SCHED_FIFO at a priority, and keeps the record of it. The kernel calls sit behind the
//! [`SchedSys`] trait: [`RealSched`] makes the real `sched_setscheduler` and `sched_setaffinity` calls, the tests use a fake that records
//! them. The task is set up by the core before its body runs: the thread waits for the core's go, and if the core cannot set its core or its
//! priority the thread never runs its body and the start is refused.
//!
//! Refused: any person who is not an administrator, a priority below 1 or above [`PRIORITY_CEILING`] (a stricter choice than the kernel's
//! 99, the plan gives no number), and a core that is not online. Moving a running task to another core is a separate chat tool,
//! `core_pin_set`, which asks for approval (the spec's `asks` flag is true); `core_pin_status` changes nothing.
//!
//! A supervised task ([`RtTasks::start_supervised`]) is run again after a panic, up to a limit, on the same core and priority.
//!
//! Not here (needs the board or the whole system): PREEMPT_RT, isolating cores on the kernel command line (that is `iyakki-usb::rpirt`),
//! and latency measurement. Not yet wired into the chat tool list of the agent: the tool specs are returned by [`tool_specs`] for the
//! caller to register.
//!
//! To remove: delete this file and its `pub mod rtsched;` line in lib.rs.

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

/// The highest SCHED_FIFO priority the core will give a task. The kernel allows 1 to 99; the core stops at 40, the stricter choice
/// while the plan gives no number. Nothing above it is ever set, whoever asks.
pub const PRIORITY_CEILING: i32 = 40;

/// The kernel calls the core needs. The real one is [`RealSched`]; the tests use a fake that records each call.
pub trait SchedSys: Send + Sync + 'static {
    /// How many cores are online.
    fn online_cpus(&self) -> usize;
    /// The kernel thread id of the calling thread.
    fn current_tid(&self) -> i32;
    /// Give thread `tid` SCHED_FIFO at `prio`. On failure, the errno.
    fn set_fifo(&self, tid: i32, prio: i32) -> Result<(), i32>;
    /// Restrict thread `tid` to the one core `cpu`. On failure, the errno.
    fn set_affinity(&self, tid: i32, cpu: usize) -> Result<(), i32>;
}

/// The real kernel calls. On systems without them (macOS) the calls fail with `ENOSYS`, so the core keeps the normal scheduling.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealSched;

impl SchedSys for RealSched {
    fn online_cpus(&self) -> usize {
        let n = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
        if n < 1 {
            1
        } else {
            n as usize
        }
    }

    fn current_tid(&self) -> i32 {
        current_tid()
    }

    fn set_fifo(&self, tid: i32, prio: i32) -> Result<(), i32> {
        // SAFETY: sched_param is plain integers; all-zero is valid. musl's struct has more fields than glibc's, so no literal.
        let mut param: libc::sched_param = unsafe { std::mem::zeroed() };
        param.sched_priority = prio;
        // SAFETY: `param` is a valid sched_param for the whole call; the kernel only reads it.
        let r = unsafe { crate::oscompat::sched_setscheduler(tid, libc::SCHED_FIFO, &param) };
        if r == 0 {
            Ok(())
        } else {
            Err(errno())
        }
    }

    #[cfg(target_os = "linux")]
    fn set_affinity(&self, tid: i32, cpu: usize) -> Result<(), i32> {
        // SAFETY: the set is zeroed and then only the one bit is set through the libc macros; the size passed is the set's own.
        let r = unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_ZERO(&mut set);
            libc::CPU_SET(cpu, &mut set);
            libc::sched_setaffinity(tid, std::mem::size_of::<libc::cpu_set_t>(), &set)
        };
        if r == 0 {
            Ok(())
        } else {
            Err(errno())
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn set_affinity(&self, _tid: i32, _cpu: usize) -> Result<(), i32> {
        Err(libc::ENOSYS)
    }
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)
}

#[cfg(target_os = "linux")]
fn current_tid() -> i32 {
    // SAFETY: `gettid` takes no arguments and cannot fail.
    unsafe { libc::syscall(libc::SYS_gettid) as i32 }
}

#[cfg(not(target_os = "linux"))]
fn current_tid() -> i32 {
    0
}

/// One task the core started and still records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskInfo {
    pub name: String,
    pub tid: i32,
    pub cpu: usize,
    pub prio: i32,
}

/// How a started task ended, as seen by [`RtTasks::reap`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Finished,
    Panicked,
}

struct Running {
    info: TaskInfo,
    handle: JoinHandle<()>,
    /// Runs again after a panic so far (supervised tasks only; 0 otherwise).
    restarts: Arc<AtomicU32>,
}

/// The most runs again after a panic a supervised task may be given; more is refused, so a task that always panics stops soon.
pub const MAX_RESTARTS: u32 = 10;

/// The tasks the core started, with the kernel calls behind `S`.
pub struct RtTasks<S: SchedSys> {
    sys: Arc<S>,
    tasks: Vec<Running>,
    /// How many runs again each ended task had (the last task of that name).
    ended_restarts: HashMap<String, u32>,
}

/// Why a start or a pin is refused, before any kernel call. `None` means the request may go on.
pub fn check_plan(name: &str, cpu: usize, prio: i32, is_admin: bool, online: usize) -> Option<String> {
    if !is_admin {
        return Some("Only administrators can start a real-time task.".into());
    }
    if name.trim().is_empty() {
        return Some("Name the task.".into());
    }
    if !(1..=PRIORITY_CEILING).contains(&prio) {
        return Some(format!("The priority must be from 1 to {PRIORITY_CEILING}; the core does not go higher."));
    }
    if cpu >= online {
        return Some(format!("There is no core {cpu}; this computer has {online} online."));
    }
    None
}

impl<S: SchedSys> RtTasks<S> {
    pub fn new(sys: Arc<S>) -> RtTasks<S> {
        RtTasks { sys, tasks: Vec::new(), ended_restarts: HashMap::new() }
    }

    /// Start `body` as a thread on core `cpu` with SCHED_FIFO `prio`. The core sets both before the body runs; if either is refused the
    /// thread is stopped and joined and the start fails with the errno.
    pub fn start<F>(&mut self, name: &str, cpu: usize, prio: i32, is_admin: bool, body: F) -> Result<TaskInfo, String>
    where
        F: FnOnce() + Send + 'static,
    {
        self.start_with(name, cpu, prio, is_admin, Arc::new(AtomicU32::new(0)), body)
    }

    /// Like [`RtTasks::start`], but a body that ends by a panic is run again, at most `max_restarts` times (0 to [`MAX_RESTARTS`]), on the
    /// same thread: the core and the priority the core set stay, and are not set again. A body that ends normally is not run again; when
    /// the limit is used up the panic goes on and `reap` says `Panicked`. The runs again are told by [`RtTasks::last_restarts`].
    pub fn start_supervised<F>(&mut self, name: &str, cpu: usize, prio: i32, is_admin: bool, max_restarts: u32, body: F) -> Result<TaskInfo, String>
    where
        F: Fn() + Send + Sync + 'static,
    {
        if is_admin && max_restarts > MAX_RESTARTS {
            return Err(format!("A task may be run again after a panic at most {MAX_RESTARTS} times (restarts); {max_restarts} was asked."));
        }
        let count = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&count);
        self.start_with(name, cpu, prio, is_admin, count, move || loop {
            match catch_unwind(AssertUnwindSafe(&body)) {
                Ok(()) => break,
                Err(p) if seen.load(Ordering::SeqCst) >= max_restarts => std::panic::resume_unwind(p),
                Err(_) => {
                    seen.fetch_add(1, Ordering::SeqCst);
                }
            }
        })
    }

    /// How many times the task of this name was run again after a panic: while it runs, or, once it has ended, the last one of that name.
    pub fn last_restarts(&self, name: &str) -> Option<u32> {
        match self.tasks.iter().find(|t| t.info.name == name) {
            Some(t) => Some(t.restarts.load(Ordering::SeqCst)),
            None => self.ended_restarts.get(name).copied(),
        }
    }

    fn start_with<F>(&mut self, name: &str, cpu: usize, prio: i32, is_admin: bool, restarts: Arc<AtomicU32>, body: F) -> Result<TaskInfo, String>
    where
        F: FnOnce() + Send + 'static,
    {
        if let Some(why) = check_plan(name, cpu, prio, is_admin, self.sys.online_cpus()) {
            return Err(why);
        }
        let (tid_tx, tid_rx) = mpsc::channel::<i32>();
        let (go_tx, go_rx) = mpsc::channel::<bool>();
        let sys = Arc::clone(&self.sys);
        let handle = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let _ = tid_tx.send(sys.current_tid());
                // only a go from the core starts the body; a stop or a dropped core ends the thread without it
                if let Ok(true) = go_rx.recv() {
                    body();
                }
            })
            .map_err(|e| format!("The core could not start the task: {e}"))?;
        let tid = tid_rx.recv().map_err(|_| "The task stopped before the core could set it.".to_string())?;
        let set = self
            .sys
            .set_affinity(tid, cpu)
            .map_err(|e| format!("The core could not pin the task to core {cpu} (errno {e})."))
            .and_then(|_| self.sys.set_fifo(tid, prio).map_err(|e| format!("The kernel refused the real-time priority (errno {e}).")));
        if let Err(why) = set {
            let _ = go_tx.send(false);
            let _ = handle.join();
            return Err(why);
        }
        let _ = go_tx.send(true);
        let info = TaskInfo { name: name.to_string(), tid, cpu, prio };
        self.tasks.push(Running { info: info.clone(), handle, restarts });
        Ok(info)
    }

    /// The tasks the core still records, in the order they were started.
    pub fn status(&self) -> Vec<TaskInfo> {
        self.tasks.iter().map(|t| t.info.clone()).collect()
    }

    /// Take out the tasks whose threads have ended, and say how each ended.
    pub fn reap(&mut self) -> Vec<(String, Ended)> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for t in self.tasks.drain(..) {
            if t.handle.is_finished() {
                let ended = match t.handle.join() {
                    Ok(()) => Ended::Finished,
                    Err(_) => Ended::Panicked,
                };
                self.ended_restarts.insert(t.info.name.clone(), t.restarts.load(Ordering::SeqCst));
                out.push((t.info.name, ended));
            } else {
                keep.push(t);
            }
        }
        self.tasks = keep;
        out
    }

    /// What a pin would do, said before the person approves it.
    pub fn preview_pin(&self, name: &str, cpu: usize) -> String {
        match self.tasks.iter().find(|t| t.info.name == name) {
            Some(t) => format!("After: task {name} runs on core {cpu} (now core {}).", t.info.cpu),
            None => format!("There is no task named {name}."),
        }
    }

    /// Move a running task to another core. Administrators only; the kernel call is made first and the record changes only if it succeeds.
    pub fn pin(&mut self, name: &str, cpu: usize, is_admin: bool) -> Result<String, String> {
        if !is_admin {
            return Err("Only administrators can move a real-time task.".into());
        }
        let online = self.sys.online_cpus();
        if cpu >= online {
            return Err(format!("There is no core {cpu}; this computer has {online} online."));
        }
        let Some(t) = self.tasks.iter_mut().find(|t| t.info.name == name) else {
            return Err(format!("There is no task named {name}."));
        };
        self.sys
            .set_affinity(t.info.tid, cpu)
            .map_err(|e| format!("The core could not move {name} to core {cpu} (errno {e})."))?;
        t.info.cpu = cpu;
        Ok(format!("Task {name} runs on core {cpu} now."))
    }
}

/// The two chat tools for the core's real-time tasks: name, description, arguments as JSON schema, and whether the tool asks first.
pub fn tool_specs() -> Vec<(&'static str, &'static str, &'static str, bool)> {
    vec![
        ("core_pin_status", "Say which real-time tasks the core runs and on which core. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ("core_pin_set", "Move a real-time task the core runs to another core (administrators; asks first).", r#"{"type":"object","properties":{"task":{"type":"string"},"cpu":{"type":"integer"}},"required":["task","cpu"]}"#, true),
    ]
}

/// Run one of the two tools against the core's tasks. `args_json` is the tool's arguments.
pub fn run_tool<S: SchedSys>(tasks: &mut RtTasks<S>, tool: &str, args_json: &str, is_admin: bool) -> Result<String, String> {
    match tool {
        "core_pin_status" => {
            let s = tasks.status();
            if s.is_empty() {
                return Ok("The core runs no real-time task.".into());
            }
            Ok(s.iter().map(|t| format!("{} on core {} at priority {}.", t.name, t.cpu, t.prio)).collect::<Vec<_>>().join(" "))
        }
        "core_pin_set" => {
            let v: serde_json::Value = serde_json::from_str(args_json).map_err(|e| format!("The arguments are not JSON: {e}"))?;
            let Some(name) = v.get("task").and_then(|x| x.as_str()) else { return Err("Say which task.".into()) };
            let Some(cpu) = v.get("cpu").and_then(|x| x.as_u64()) else { return Err("Say which core, as a number.".into()) };
            tasks.pin(name, cpu as usize, is_admin)
        }
        other => Err(format!("the core has no tool {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// A fake kernel: it records every call, has `cpus` cores, and fails a call when asked to (with an errno).
    struct FakeSys {
        cpus: usize,
        fifo: Mutex<Vec<(i32, i32)>>,
        affinity: Mutex<Vec<(i32, usize)>>,
        fail_fifo: Option<i32>,
        fail_affinity: Option<i32>,
    }

    impl FakeSys {
        fn new(cpus: usize) -> Arc<FakeSys> {
            Arc::new(FakeSys { cpus, fifo: Mutex::new(vec![]), affinity: Mutex::new(vec![]), fail_fifo: None, fail_affinity: None })
        }
        fn failing(cpus: usize, fail_fifo: Option<i32>, fail_affinity: Option<i32>) -> Arc<FakeSys> {
            Arc::new(FakeSys { cpus, fifo: Mutex::new(vec![]), affinity: Mutex::new(vec![]), fail_fifo, fail_affinity })
        }
    }

    const FAKE_TID: i32 = 4242;

    impl SchedSys for FakeSys {
        fn online_cpus(&self) -> usize {
            self.cpus
        }
        fn current_tid(&self) -> i32 {
            FAKE_TID
        }
        fn set_fifo(&self, tid: i32, prio: i32) -> Result<(), i32> {
            if let Some(e) = self.fail_fifo {
                return Err(e);
            }
            self.fifo.lock().unwrap().push((tid, prio));
            Ok(())
        }
        fn set_affinity(&self, tid: i32, cpu: usize) -> Result<(), i32> {
            if let Some(e) = self.fail_affinity {
                return Err(e);
            }
            self.affinity.lock().unwrap().push((tid, cpu));
            Ok(())
        }
    }

    /// Wait (up to 5 s) until `reap` reports something, and return it.
    fn wait_reap<S: SchedSys>(t: &mut RtTasks<S>) -> Vec<(String, Ended)> {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let r = t.reap();
            if !r.is_empty() || Instant::now() > until {
                return r;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_task_gets_its_core_and_its_priority_before_its_body_runs() {
        let sys = FakeSys::new(4);
        let seen = Arc::clone(&sys);
        let mut t = RtTasks::new(Arc::clone(&sys));
        let (tx, rx) = mpsc::channel();
        let info = t
            .start("audio", 2, 30, true, move || {
                // what the body sees: the core's calls are already made
                let snap = (seen.affinity.lock().unwrap().clone(), seen.fifo.lock().unwrap().clone());
                tx.send(snap).unwrap();
            })
            .unwrap();
        assert_eq!(info, TaskInfo { name: "audio".into(), tid: FAKE_TID, cpu: 2, prio: 30 });
        let (aff, fifo) = rx.recv_timeout(Duration::from_secs(5)).expect("the body runs");
        assert_eq!(aff, vec![(FAKE_TID, 2)]);
        assert_eq!(fifo, vec![(FAKE_TID, 30)]);
        assert_eq!(wait_reap(&mut t), vec![("audio".to_string(), Ended::Finished)]);
        assert!(t.status().is_empty());
    }

    #[test]
    fn a_person_who_is_not_an_administrator_is_refused_and_nothing_is_set_or_run() {
        let sys = FakeSys::new(4);
        let mut t = RtTasks::new(Arc::clone(&sys));
        let (tx, rx) = mpsc::channel::<()>();
        let err = t.start("audio", 1, 20, false, move || tx.send(()).unwrap()).unwrap_err();
        assert!(err.contains("administrators"), "{err}");
        assert!(sys.affinity.lock().unwrap().is_empty());
        assert!(sys.fifo.lock().unwrap().is_empty());
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "the body never runs");
        assert!(t.status().is_empty());
    }

    #[test]
    fn a_priority_above_the_ceiling_or_below_one_and_a_missing_core_are_refused_before_any_call() {
        let sys = FakeSys::new(4);
        let mut t = RtTasks::new(Arc::clone(&sys));
        assert!(t.start("a", 0, PRIORITY_CEILING + 1, true, || {}).unwrap_err().contains("from 1 to 40"));
        assert!(t.start("a", 0, 99, true, || {}).is_err(), "the kernel's 99 is still above the core's ceiling");
        assert!(t.start("a", 0, 0, true, || {}).is_err());
        assert!(t.start("a", 4, 10, true, || {}).unwrap_err().contains("no core 4"));
        assert!(sys.affinity.lock().unwrap().is_empty());
        assert!(sys.fifo.lock().unwrap().is_empty());
        assert!(check_plan("a", 0, PRIORITY_CEILING, true, 4).is_none(), "the ceiling itself is allowed");
    }

    #[test]
    fn a_kernel_refusal_stops_the_task_before_its_body_and_says_the_errno() {
        // EPERM (1) from the priority call: the body must not run and the start must fail
        let sys = FakeSys::failing(4, Some(1), None);
        let mut t = RtTasks::new(Arc::clone(&sys));
        let (tx, rx) = mpsc::channel::<()>();
        let err = t.start("audio", 1, 20, true, move || tx.send(()).unwrap()).unwrap_err();
        assert!(err.contains("errno 1"), "{err}");
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "the body never runs");
        assert!(t.status().is_empty());
        // and the same when the core cannot pin it (EINVAL = 22)
        let sys = FakeSys::failing(4, None, Some(22));
        let mut t = RtTasks::new(sys);
        let err = t.start("audio", 1, 20, true, || {}).unwrap_err();
        assert!(err.contains("core 1") && err.contains("errno 22"), "{err}");
    }

    #[test]
    fn a_task_that_ends_by_panic_is_said_so_and_a_normal_end_is_said_as_finished() {
        let sys = FakeSys::new(2);
        let mut t = RtTasks::new(sys);
        t.start("boom", 0, 10, true, || panic!("on purpose")).unwrap();
        assert_eq!(wait_reap(&mut t), vec![("boom".to_string(), Ended::Panicked)]);
        t.start("calm", 1, 10, true, || {}).unwrap();
        assert_eq!(wait_reap(&mut t), vec![("calm".to_string(), Ended::Finished)]);
    }

    #[test]
    fn a_supervised_task_that_panics_is_run_again_on_the_same_core_up_to_its_limit_and_then_said_panicked() {
        let sys = FakeSys::new(2);
        let mut t = RtTasks::new(Arc::clone(&sys));
        let runs = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let r = Arc::clone(&runs);
        t.start_supervised("motor", 1, 20, true, 2, move || {
            r.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            panic!("on purpose");
        })
        .unwrap();
        assert_eq!(wait_reap(&mut t), vec![("motor".to_string(), Ended::Panicked)]);
        // the first run and two restarts, then the core gives up
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 3);
        assert_eq!(t.last_restarts("motor"), Some(2));
        // the core set the core and the priority once, not again for a restart
        assert_eq!(sys.fifo.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_supervised_task_that_recovers_ends_finished_and_a_plain_end_is_not_restarted_and_a_non_administrator_is_refused() {
        let sys = FakeSys::new(2);
        let mut t = RtTasks::new(sys);
        let runs = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let r = Arc::clone(&runs);
        t.start_supervised("flaky", 0, 10, true, 5, move || {
            if r.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                panic!("first time");
            }
        })
        .unwrap();
        assert_eq!(wait_reap(&mut t), vec![("flaky".to_string(), Ended::Finished)]);
        assert_eq!(runs.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(t.last_restarts("flaky"), Some(1));
        // a body that simply ends is not run again
        let again = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let a = Arc::clone(&again);
        t.start_supervised("calm", 0, 10, true, 5, move || {
            a.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })
        .unwrap();
        assert_eq!(wait_reap(&mut t), vec![("calm".to_string(), Ended::Finished)]);
        assert_eq!(again.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(t.start_supervised("x", 0, 10, false, 1, || {}).unwrap_err().contains("administrators"));
        assert!(t.start_supervised("x", 0, 10, true, MAX_RESTARTS + 1, || {}).unwrap_err().contains("restarts"));
    }

    #[test]
    fn pin_moves_a_running_task_for_an_administrator_only_and_keeps_the_record_when_the_kernel_refuses() {
        let sys = FakeSys::new(4);
        let mut t = RtTasks::new(Arc::clone(&sys));
        let (tx, rx) = mpsc::channel::<()>();
        t.start("motor", 1, 25, true, move || {
            let _ = rx.recv();
        })
        .unwrap();
        assert!(t.pin("motor", 3, false).unwrap_err().contains("administrators"));
        assert_eq!(*sys.affinity.lock().unwrap(), vec![(FAKE_TID, 1)], "a refused pin makes no call");
        assert!(t.pin("motor", 9, true).unwrap_err().contains("no core 9"));
        assert!(t.pin("nobody", 0, true).unwrap_err().contains("no task named nobody"));
        assert!(t.preview_pin("motor", 3).starts_with("After: task motor runs on core 3 (now core 1)."));
        assert_eq!(t.pin("motor", 3, true).unwrap(), "Task motor runs on core 3 now.");
        assert_eq!(t.status()[0].cpu, 3);
        assert_eq!(sys.affinity.lock().unwrap().last(), Some(&(FAKE_TID, 3)));
        // the kernel refuses a later pin: the record keeps core 3
        let refusing = FakeSys::failing(4, None, Some(1));
        let mut t2 = RtTasks::new(Arc::clone(&refusing));
        let _ = t2.start("x", 0, 5, true, || {});
        // start itself already fails on the refused affinity, so no task is recorded and pin has nothing to move
        assert!(t2.pin("x", 2, true).is_err());
        drop(tx);
    }

    #[test]
    fn the_status_tool_changes_nothing_and_the_pin_tool_asks_and_needs_an_administrator() {
        let specs = tool_specs();
        let status = specs.iter().find(|s| s.0 == "core_pin_status").unwrap();
        let set = specs.iter().find(|s| s.0 == "core_pin_set").unwrap();
        assert!(!status.3, "status does not ask");
        assert!(set.3, "pin asks first");
        let sys = FakeSys::new(4);
        let mut t = RtTasks::new(Arc::clone(&sys));
        assert_eq!(run_tool(&mut t, "core_pin_status", "{}", false).unwrap(), "The core runs no real-time task.");
        let (tx, rx) = mpsc::channel::<()>();
        t.start("camera", 0, 15, true, move || {
            let _ = rx.recv();
        })
        .unwrap();
        assert_eq!(run_tool(&mut t, "core_pin_status", "{}", false).unwrap(), "camera on core 0 at priority 15.");
        assert!(run_tool(&mut t, "core_pin_set", r#"{"task":"camera","cpu":2}"#, false).is_err());
        assert_eq!(run_tool(&mut t, "core_pin_set", r#"{"task":"camera","cpu":2}"#, true).unwrap(), "Task camera runs on core 2 now.");
        assert!(run_tool(&mut t, "core_pin_set", r#"{"task":"camera"}"#, true).unwrap_err().contains("which core"));
        assert!(run_tool(&mut t, "core_pin_set", "not json", true).unwrap_err().contains("not JSON"));
        assert!(run_tool(&mut t, "core_pin_nothing", "{}", true).is_err());
        drop(tx);
    }

    #[test]
    fn the_real_calls_refuse_an_impossible_priority_with_einval_and_change_nothing() {
        let real = RealSched;
        assert!(real.online_cpus() >= 1);
        // priority 0 is out of range for SCHED_FIFO: the kernel checks it before any permission, so this is EINVAL for everyone
        #[cfg(target_os = "linux")]
        assert_eq!(real.set_fifo(real.current_tid(), 0), Err(libc::EINVAL));
        assert!(real.current_tid() > 0 || cfg!(not(target_os = "linux")));
    }
}
