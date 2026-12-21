//! Two-phase migration across real process restarts and real file system failures (F-CORE-20, F-CORE-20b).
//! Every step of the story runs in its own process (this test binary started again), the way a start of the old version, a start of the new
//! version and a start of the old version again are separate processes on a machine. A real crash (SIGABRT) in the middle of staging and a real
//! file system refusal (a folder without write permission) in the middle of the commit are survived.
//! Linux only: the permission failure needs a user who is not root; the test says so and stops when it runs as root.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use iyakki_shared::twophase::{self, Phase};

fn tmp(tag: &str) -> PathBuf {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("twophase-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn upper(_: &str, old: &[u8]) -> Result<Vec<u8>, String> {
    Ok(old.iter().map(|b| b.to_ascii_uppercase()).collect())
}

/// Re-runs this binary as `step` in its own process; the result is the exit status.
fn step(name: &str, dir: &Path, arg: &str) -> std::process::ExitStatus {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_step", "--nocapture", "--test-threads=1"])
        .env("TWOPHASE_STEP", name)
        .env("TWOPHASE_DIR", dir)
        .env("TWOPHASE_ARG", arg)
        .status()
        .unwrap()
}

/// Not a test of its own: it does the work of one step when the parent started it with TWOPHASE_STEP set.
#[test]
fn child_step() {
    let Ok(name) = std::env::var("TWOPHASE_STEP") else { return };
    let dir = PathBuf::from(std::env::var("TWOPHASE_DIR").unwrap());
    let arg = std::env::var("TWOPHASE_ARG").unwrap_or_default();
    match name.as_str() {
        // a crash of the whole process while the second file is converted
        "stage_then_abort" => {
            let _ = twophase::stage(&dir, "m1", "1.0", "2.0", &["a.json", "b.json"], 100, &|f, old| if f == "b.json" { std::process::abort() } else { upper(f, old) });
        }
        "stage" => {
            twophase::stage(&dir, "m1", "1.0", "2.0", &["a.json", "sub/b.json"], 100, &upper).unwrap();
        }
        "reconcile" => {
            let now: i64 = 200;
            let out = twophase::reconcile(&dir, &arg, now);
            println!("RECONCILE {out:?}");
        }
        "commit" => {
            let r = twophase::commit(&dir, "m1", 1_000_000, 3 * 86400);
            println!("COMMIT {r:?}");
            if r.is_err() {
                std::process::exit(3);
            }
        }
        _ => panic!("unknown step"),
    }
}

#[test]
fn a_real_crash_while_staging_leaves_the_old_data_and_the_next_start_stages_again() {
    let d = tmp("abort");
    std::fs::write(d.join("a.json"), b"alpha").unwrap();
    std::fs::write(d.join("b.json"), b"beta").unwrap();
    let st = step("stage_then_abort", &d, "");
    assert!(!st.success(), "the child must have died: {st:?}");
    // no state was written, the old files are what they were, so every version still reads the old files
    assert!(twophase::load(&d, "m1").is_none());
    assert_eq!(std::fs::read(d.join("a.json")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(d.join("b.json")).unwrap(), b"beta");
    assert_eq!(twophase::path_to_read(&d, "m1", "a.json", "2.0"), d.join("a.json"));
    // the next process stages again over the leftover file and finishes
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("sub/b.json"), b"beta").unwrap();
    assert!(step("stage", &d, "").success());
    assert_eq!(twophase::load(&d, "m1").unwrap().phase, Phase::Staged);
    assert_eq!(std::fs::read(d.join("a.json.next")).unwrap(), b"ALPHA");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn stage_confirm_and_commit_in_separate_processes_keep_the_old_bytes() {
    let d = tmp("commit");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("a.json"), b"alpha").unwrap();
    std::fs::write(d.join("sub/b.json"), b"beta").unwrap();
    assert!(step("stage", &d, "").success());
    // the new version is not running yet: the old version still reads its own file
    assert_eq!(twophase::path_to_read(&d, "m1", "a.json", "1.0"), d.join("a.json"));
    assert_eq!(twophase::path_to_read(&d, "m1", "a.json", "2.0"), d.join("a.json.next"));
    // a commit before the confirm is refused by a separate process
    assert_eq!(step("commit", &d, "").code(), Some(3));
    assert_eq!(std::fs::read(d.join("a.json")).unwrap(), b"alpha");
    // the new version boots (own process) and confirms
    assert!(step("reconcile", &d, "2.0").success());
    assert_eq!(twophase::load(&d, "m1").unwrap().phase, Phase::Confirmed);
    // the grace period is over (the step passes a far later time): commit moves the files
    assert!(step("commit", &d, "").success());
    assert_eq!(twophase::load(&d, "m1").unwrap().phase, Phase::Committed);
    assert_eq!(std::fs::read(d.join("a.json")).unwrap(), b"ALPHA");
    assert_eq!(std::fs::read(d.join("sub/b.json")).unwrap(), b"BETA");
    assert_eq!(std::fs::read(d.join("a.json.pre-m1")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(d.join("sub/b.json.pre-m1")).unwrap(), b"beta");
    assert!(!d.join("a.json.next").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_old_version_starting_again_in_a_new_process_rolls_back_and_loses_nothing() {
    let d = tmp("rollback");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("a.json"), b"alpha").unwrap();
    std::fs::write(d.join("sub/b.json"), b"beta").unwrap();
    assert!(step("stage", &d, "").success());
    assert!(step("reconcile", &d, "1.0").success());
    assert_eq!(twophase::load(&d, "m1").unwrap().phase, Phase::RolledBack);
    assert_eq!(std::fs::read(d.join("a.json")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(d.join("a.json.next.rolled-back")).unwrap(), b"ALPHA");
    assert!(!d.join("a.json.next").exists());
    // a commit of a rolled back migration is refused
    assert_eq!(step("commit", &d, "").code(), Some(3));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_commit_stopped_by_the_file_system_in_the_middle_is_finished_by_the_next_call() {
    let d = tmp("halfway");
    if std::fs::metadata(&d).map(|m| m.permissions().mode()).is_err() || unsafe_is_root() {
        eprintln!("running as root: the permission failure cannot be made; test not meaningful here");
        panic!("run this test as a normal user");
    }
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("a.json"), b"alpha").unwrap();
    std::fs::write(d.join("sub/b.json"), b"beta").unwrap();
    assert!(step("stage", &d, "").success());
    assert!(step("reconcile", &d, "2.0").success());
    // the second file's folder refuses new names: a.json is moved, sub/b.json fails
    std::fs::set_permissions(d.join("sub"), std::fs::Permissions::from_mode(0o500)).unwrap();
    assert_eq!(step("commit", &d, "").code(), Some(3), "the commit must fail in the middle");
    let s = twophase::load(&d, "m1").unwrap();
    assert_eq!(s.phase, Phase::Committing);
    assert_eq!(std::fs::read(d.join("a.json")).unwrap(), b"ALPHA");
    assert_eq!(std::fs::read(d.join("sub/b.json")).unwrap(), b"beta", "the old second file is still there");
    // the version that is running is the new one and still reads the right data: nothing is lost either way
    std::fs::set_permissions(d.join("sub"), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(step("commit", &d, "").success());
    assert_eq!(twophase::load(&d, "m1").unwrap().phase, Phase::Committed);
    assert_eq!(std::fs::read(d.join("sub/b.json")).unwrap(), b"BETA");
    assert_eq!(std::fs::read(d.join("sub/b.json.pre-m1")).unwrap(), b"beta");
    assert_eq!(std::fs::read(d.join("a.json.pre-m1")).unwrap(), b"alpha");
    let _ = std::fs::remove_dir_all(&d);
}

fn unsafe_is_root() -> bool {
    std::fs::read_to_string("/proc/self/status").map(|s| s.lines().any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(2) == Some("0"))).unwrap_or(false)
}
