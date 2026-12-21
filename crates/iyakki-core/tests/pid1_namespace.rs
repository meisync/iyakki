//! The real PID 1 reaper with the real readers (F-CORE-06): the test binary is started again as PID 1 of a new PID namespace
//! (`unshare --user --map-root-user --pid --fork --mount-proc`, no root needed), where it runs `iyakki_core::reap_children` in a loop exactly as the
//! agent does as PID 1, and watches real children with `iyakki_core_api::child_status`. Rules checked: a child the reaper took is `Gone` (never
//! `Running` for ever), a supervised child keeps its real exit status, an orphan that is re-parented to PID 1 is reaped (no zombie stays), and a
//! command whose status was taken still has its whole output. Linux only; the test stops with a clear message when user namespaces are forbidden.
#![cfg(target_os = "linux")]

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

use iyakki_core_api::childstate::ChildState;

fn zombies() -> Vec<String> {
    let mut v = vec![];
    for e in std::fs::read_dir("/proc").unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.parse::<u32>().is_err() {
            continue;
        }
        if let Ok(s) = std::fs::read_to_string(format!("/proc/{n}/stat")) {
            if s.rsplit_once(')').map(|(_, r)| r.trim_start().starts_with('Z')).unwrap_or(false) {
                v.push(n);
            }
        }
    }
    v
}

/// Runs inside the namespace, as PID 1. Started by `the_reaper_as_a_real_pid_one_...`.
#[test]
fn inside_the_namespace() {
    if std::env::var("IYAKKI_PID1_CHILD").is_err() {
        return;
    }
    assert_eq!(std::process::id(), 1, "this must run as PID 1 of the new namespace");
    // the agent's loop: reap whatever ended, over and over
    std::thread::spawn(|| loop {
        iyakki_core::reap_children();
        std::thread::sleep(Duration::from_millis(1)); // flaky-ok: this is the agent's own PID 1 loop imitated, not a wait for something
    });
    // 1. a plain child: its status is taken by the reaper or read by us; it is never reported as Running after it ended
    let mut plain = Command::new("sh").args(["-c", "exit 7"]).stdin(Stdio::null()).spawn().unwrap();
    // (a blocking wait: it ends when the child has ended, whether the reaper or this wait takes the status)
    let st = child_wait_quiet(&mut plain);
    assert!(st.is_over(), "the dead child was never noticed: {st:?}");
    assert!(matches!(st, ChildState::Gone | ChildState::Exited(Some(7))), "{st:?}");
    // 2. a supervised child keeps its real status
    let mut sup = Command::new("sh").args(["-c", "exit 9"]).stdin(Stdio::null()).spawn().unwrap();
    iyakki_core::keep_supervised(sup.id());
    // a supervised child is left alone by the reaper, so the wait sees its real status
    assert_eq!(child_wait_quiet(&mut sup), ChildState::Exited(Some(9)));
    iyakki_core::release_supervised(sup.id());
    // 3. a command whose status the reaper takes keeps all its output (the pipe is read after the wait)
    let mut out = Command::new("sh").args(["-c", "echo first; echo second"]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
    let mut pipe = out.stdout.take().unwrap();
    // the pipe reports hang-up when the child has ended and closed it: that is the event (no pause), and the reaper may take the status from now on
    // (events 0: only the hang-up is asked for, the output stays in the pipe)
    let mut pfd = libc::pollfd { fd: std::os::fd::AsRawFd::as_raw_fd(&pipe), events: 0, revents: 0 };
    // SAFETY: poll on one valid descriptor owned by this test, bounded to 10 s.
    let n = unsafe { libc::poll(&mut pfd, 1, 10_000) };
    assert!(n == 1 && pfd.revents & libc::POLLHUP != 0, "the command never closed its output: {n} {}", pfd.revents);
    let st = iyakki_core_api::childstate::child_wait(&mut out);
    assert!(st.is_over());
    let mut text = String::new();
    pipe.read_to_string(&mut text).unwrap();
    assert_eq!(text, "first\nsecond\n");
    // 4. an orphan: the shell exits at once, its background child is re-parented to PID 1 and reaped when it ends
    let mut parent = Command::new("sh").args(["-c", "sleep 0.3 & exit 0"]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap(); // flaky-ok: the orphan that outlives its parent IS the subject; the test waits for its end through the pipe
    let _ = child_wait_quiet(&mut parent);
    // the orphan holds the other end of the pipe: reading to the end returns when it has ended
    let mut held = String::new();
    parent.stdout.take().unwrap().read_to_string(&mut held).unwrap();
    iyakki_testkit::wait_until(Duration::from_secs(10), || zombies().is_empty());
    println!("PID1-OK");
}

fn child_wait_quiet(c: &mut std::process::Child) -> ChildState {
    iyakki_core_api::childstate::child_wait(c)
}

#[test]
fn the_reaper_as_a_real_pid_one_keeps_the_rules_of_the_readers() {
    if std::env::var("IYAKKI_PID1_CHILD").is_ok() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let run = Command::new("unshare")
        .args(["--user", "--map-root-user", "--pid", "--fork", "--mount-proc"])
        .arg(&exe)
        .args(["--exact", "inside_the_namespace", "--nocapture", "--test-threads=1"])
        .env("IYAKKI_PID1_CHILD", "1")
        .output()
        .expect("unshare is needed for this test");
    let out = String::from_utf8_lossy(&run.stdout).to_string() + &String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success() && out.contains("PID1-OK"), "the run as PID 1 failed (user namespaces forbidden?): {out}");
}
