//! F-SYS-05 across real process deaths: every "boot" is its own process (this test binary started again), the way a session and the next
//! one are separate programs on a machine. A session that is killed with SIGKILL (no destructor, no clean marker: a power cut, a hang
//! and a reset button look the same to the files) is found by the next start, which names the day file that holds its end, the last
//! kernel line and how long it had been up; the audit line comes once; a session that ends through `mark_clean_boot` is not reported.
//! Real files, a real clock, real fsync. Linux only (a signal and /proc).
#![cfg(target_os = "linux")]

use iyakki_storage::crashlog::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

fn tmp(tag: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("crashlog-proc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn real_env() -> DayEnv {
    DayEnv::real(Path::new("/nonexistent-data-dir"), Arc::new(|_| 0))
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// One session in its own process: `die` ends it with SIGKILL, `clean` with the marker and a normal exit.
fn session(dir: &Path, boot: &str, how: &str) -> std::process::ExitStatus {
    Command::new(std::env::current_exe().unwrap()).args(["--exact", "child_session", "--nocapture", "--test-threads=1"]).env("CRASHLOG_DIR", dir).env("CRASHLOG_BOOT", boot).env("CRASHLOG_HOW", how).status().unwrap()
}

/// Not a test of its own: it lives one session when the parent started it with CRASHLOG_HOW set.
#[test]
fn child_session() {
    let Ok(how) = std::env::var("CRASHLOG_HOW") else { return };
    let dir = PathBuf::from(std::env::var("CRASHLOG_DIR").unwrap());
    let boot = std::env::var("CRASHLOG_BOOT").unwrap();
    let env = real_env();
    let s = Session { boot_id: boot.clone(), started: now(), cmdline: "quiet iyakki.ssh=1".into(), clean: false };
    let _ = begin_session_with(&dir, &s, &env);
    let sh = Shared::for_days(dir.clone(), &boot, env);
    sh.feed("6,1,1000000,-;usb 1-2: new high-speed USB device", Some(now()), 1_000_000);
    sh.feed("6,2,42000000,-;usb 1-2: reset high-speed USB device number 4", Some(now()), 42_000_000);
    assert!(sh.round(Duration::from_millis(1), &|| true, &|p, t| append_synced(p, t)), "the lines reach the day file");
    match how.as_str() {
        "die" => {
            // SAFETY: killing this very process with a signal it cannot catch; nothing runs after it.
            unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
            loop {
                std::thread::park();
            }
        }
        "clean" => mark_clean_boot(&dir, &boot),
        _ => panic!("unknown way {how}"),
    }
}

#[test]
fn a_session_killed_in_its_own_process_is_found_by_the_next_start_and_reported_once_and_a_clean_one_is_not() {
    let d = tmp("kill");
    // boot 1 lives and is killed
    let st = session(&d, "aaaa0001", "die");
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&st), Some(libc::SIGKILL), "the session ended by the signal, not by itself");
    assert!(d.join(SESSION_FILE).exists() && !d.join(CLEAN_FILE).exists(), "it left a session record and no clean marker");
    // boot 2 starts (a third process, the real clock)
    let s2 = Session { boot_id: "bbbb0002".into(), started: now(), cmdline: String::new(), clean: false };
    let u = begin_session_with(&d, &s2, &real_env()).expect("the killed session is reported");
    assert_eq!(u.boot_id, "aaaa0001");
    assert!(u.file.starts_with("system-") && u.file.ends_with(".log") && d.join(&u.file).exists(), "the day file that holds its end: {}", u.file);
    assert!(u.last_line.contains("reset high-speed USB device number 4"), "{}", u.last_line);
    assert_eq!(u.uptime_s, 42, "from the kernel time of its last line");
    let seen = std::cell::RefCell::new(Vec::new());
    audit_pending(&d, &|e, t| seen.borrow_mut().push((e.to_string(), t.to_string())));
    audit_pending(&d, &|e, t| seen.borrow_mut().push((e.to_string(), t.to_string())));
    assert_eq!(seen.borrow().len(), 1, "one audit line");
    assert_eq!(seen.borrow()[0].0, "system.unclean-shutdown");
    assert!(sessions_text(&d, Some(&s2)).contains("unclean"));
    mark_seen(&d);
    assert!(read_unclean(&d).unwrap().seen);
    // boot 2 as a real process that ends cleanly, then boot 3 finds nothing to report
    let _ = std::fs::remove_file(d.join(SESSION_FILE));
    assert!(session(&d, "cccc0003", "clean").success());
    assert!(d.join(CLEAN_FILE).exists(), "the clean marker is on disk");
    let s4 = Session { boot_id: "dddd0004".into(), started: now(), cmdline: String::new(), clean: false };
    assert_eq!(begin_session_with(&d, &s4, &real_env()), None, "a clean end is not reported");
    let hist = std::fs::read_to_string(d.join(SESSIONS_FILE)).unwrap();
    assert!(hist.contains("aaaa0001") && hist.contains("unclean") && hist.contains("cccc0003") && hist.contains("clean"), "{hist}");
    let _ = std::fs::remove_dir_all(&d);
}
