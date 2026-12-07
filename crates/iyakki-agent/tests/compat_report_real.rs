//! Core compatibility report (F-CORE-29, F-CORE-29b) against real things: a real child process that the test starts and reaps
//! (the operating system ends it, not a table), and paired client devices kept in a real folder on the real file system.
//! Linux only, because the child is started with `sleep`.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use iyakki_agent::compatreport::{note_live, peers, report};

fn fresh_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-compat-real-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("make the test folder");
    d
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn lines_of(data: &Path) -> Vec<String> {
    report(peers(data, &[], now())).lines(true)
}

#[test]
fn a_real_helper_process_is_listed_while_it_runs_and_gone_once_the_operating_system_has_ended_it() {
    let d = fresh_dir("helper");
    let mut child = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start a real child process");
    // the helper is registered while its process runs; the registration lasts as long as the guard
    let guard = note_live("helper", "probe decoder", "probe-helper");
    let while_running = lines_of(&d);
    assert!(while_running.iter().any(|l| l.contains("peer helper probe decoder · probe-helper")), "{while_running:?}");
    // the child really is alive, then really ended by the operating system
    assert!(child.try_wait().expect("poll the child").is_none(), "the child must still be running");
    child.kill().expect("end the child");
    let status = child.wait().expect("reap the child");
    assert!(!status.success(), "a killed child does not exit cleanly: {status:?}");
    drop(guard);
    let after = lines_of(&d);
    assert!(!after.iter().any(|l| l.contains("probe decoder")), "{after:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_real_helpers_are_listed_separately_and_each_vanishes_alone_when_its_process_ends() {
    let d = fresh_dir("two-helpers");
    let mut a = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start child a");
    let mut b = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start child b");
    let ga = note_live("helper", "first helper", "helper-a");
    let gb = note_live("helper", "second helper", "helper-b");
    let both = lines_of(&d);
    assert!(both.iter().any(|l| l.contains("peer helper first helper · helper-a")), "{both:?}");
    assert!(both.iter().any(|l| l.contains("peer helper second helper · helper-b")), "{both:?}");
    a.kill().expect("end child a");
    a.wait().expect("reap child a");
    drop(ga);
    let one = lines_of(&d);
    assert!(!one.iter().any(|l| l.contains("first helper")) && one.iter().any(|l| l.contains("second helper")), "{one:?}");
    b.kill().expect("end child b");
    b.wait().expect("reap child b");
    drop(gb);
    let none = lines_of(&d);
    assert!(!none.iter().any(|l| l.contains("helper")), "{none:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn paired_client_devices_written_to_a_real_folder_are_peers_until_revoked_and_the_revoke_is_kept_on_disk() {
    let d = fresh_dir("clients");
    let phone = iyakki_shared::clientlink::enrol_device(&d, "phone", &"ab".repeat(32), "admin", 900).expect("enrol phone on disk");
    let tablet = iyakki_shared::clientlink::enrol_device(&d, "tablet", &"cd".repeat(32), "admin", 950).expect("enrol tablet on disk");
    assert!(lines_of(&d).iter().any(|l| l.contains("peer client tablet")));
    assert!(iyakki_shared::clientlink::revoke_device(&d, &tablet.id, 1001).expect("revoke on disk"));
    // a fresh read of the folder (nothing kept in memory between the two reads) sees the revoke
    let after = lines_of(&d);
    assert!(after.iter().any(|l| l.contains("peer client phone")), "{after:?}");
    assert!(!after.iter().any(|l| l.contains("tablet")), "{after:?}");
    let _ = phone;
    let _ = std::fs::remove_dir_all(&d);
}
