//! The host's copy of a finished job's log is kept on disk (F-FLEET-43), written first: it survives a restart of the host (a new `HostLogs` over the same
//! folder), goes when the master has it, is bounded (the oldest go first), never keeps a log that looks like a credential or is over the limit, is
//! per folder (one per account), and is a private file.
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code
#[cfg(test)]
use super::*;

fn dir(tag: &str) -> std::path::PathBuf {
    crate::testdir::outside_project("iyakki-hl", tag)
}

fn w(n: u32) -> WorkId {
    WorkId::new(&format!("item-{n}"))
}

#[test]
fn a_kept_log_survives_a_restart_of_the_host_and_goes_when_the_master_has_it() {
    let d = dir("restart");
    let a = HostLogs::on_disk(&d);
    assert!(a.keep(&w(1), "line one\nline two\n"));
    assert_eq!(a.get(&w(1)).as_deref(), Some("line one\nline two\n"));
    // the host restarted: a new object over the same folder
    let b = HostLogs::on_disk(&d);
    assert_eq!(b.get(&w(1)).as_deref(), Some("line one\nline two\n"), "the log was not lost between the result and the last chunk");
    assert_eq!(b.get(&w(2)), None);
    b.forget(&w(1));
    assert_eq!(HostLogs::on_disk(&d).get(&w(1)), None, "the master has all of it: the copy is gone from the disk too");
    assert!(std::fs::read_dir(&d).map(|r| r.count()).unwrap_or(0) == 0, "nothing is left behind");
}

#[test]
fn the_kept_logs_are_bounded_and_the_oldest_go_first_also_over_restarts() {
    let d = dir("bounded");
    let a = HostLogs::on_disk(&d);
    for n in 0..KEPT_LOGS as u32 {
        assert!(a.keep(&w(n), &format!("log {n}")));
    }
    let b = HostLogs::on_disk(&d);
    assert!(b.keep(&w(100), "newest"));
    assert_eq!(b.get(&w(0)), None, "the oldest went");
    assert_eq!(b.get(&w(1)).as_deref(), Some("log 1"));
    assert_eq!(b.get(&w(100)).as_deref(), Some("newest"));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), KEPT_LOGS);
    // the same item again replaces its copy and does not take a second place
    assert!(b.keep(&w(100), "newest again"));
    assert_eq!(b.get(&w(100)).as_deref(), Some("newest again"));
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), KEPT_LOGS);
}

#[test]
fn a_log_that_looks_like_a_credential_or_is_over_the_limit_is_never_kept_on_disk_or_in_memory() {
    let d = dir("never");
    let a = HostLogs::on_disk(&d);
    assert!(!a.keep(&w(1), "token sk-abcdefghijklmnopqrstuvwxyz0123456789 was used"));
    assert!(!a.keep(&w(2), "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----"));
    assert!(!a.keep(&w(3), &"x".repeat(iyakki_work_model::MAX_LOG_BYTES as usize + 1)));
    assert_eq!(a.get(&w(1)), None);
    assert_eq!(std::fs::read_dir(&d).map(|r| r.count()).unwrap_or(0), 0, "no file was written");
    // a plain log of the limit's size is fine
    assert!(a.keep(&w(4), &"y".repeat(iyakki_work_model::MAX_LOG_BYTES as usize)));
}

#[test]
fn two_accounts_have_their_own_folders_and_the_file_is_private_and_named_by_a_hash_not_by_the_item() {
    let (d1, d2) = (dir("acc1"), dir("acc2"));
    let (a, b) = (HostLogs::on_disk(&d1), HostLogs::on_disk(&d2));
    assert!(a.keep(&w(1), "mine"));
    assert_eq!(b.get(&w(1)), None, "another account's folder does not hold it");
    let f = std::fs::read_dir(&d1).unwrap().next().unwrap().unwrap();
    let name = f.file_name().to_string_lossy().into_owned();
    assert!(!name.contains("item-1") && name.ends_with(".log"), "{name}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn without_a_folder_the_copy_lives_in_memory_as_before() {
    let a = HostLogs::in_memory();
    assert!(a.keep(&w(1), "x"));
    assert_eq!(a.get(&w(1)).as_deref(), Some("x"));
    a.forget(&w(1));
    assert_eq!(a.get(&w(1)), None);
    for n in 0..(KEPT_LOGS as u32 + 3) {
        a.keep(&w(n), "y");
    }
    assert_eq!(a.get(&w(0)), None);
    assert!(a.get(&w(KEPT_LOGS as u32 + 2)).is_some());
}

#[test]
fn a_kept_log_remembers_the_fence_of_the_result_and_is_offered_again_after_a_restart_only_when_it_has_one() {
    use iyakki_work_model::Fence;
    let d = dir("offers");
    let a = HostLogs::on_disk(&d);
    assert!(a.keep(&w(1), "one"));
    assert!(a.keep(&w(2), "two"));
    assert!(a.offers().is_empty(), "no result was acknowledged yet: nothing to offer");
    a.note_fence(&w(1), Fence { term: 3, n: 9 });
    let b = HostLogs::on_disk(&d);
    assert_eq!(b.offers(), vec![(w(1), Fence { term: 3, n: 9 })], "after a restart the acknowledged one is offered");
    assert_eq!(b.get(&w(1)).as_deref(), Some("one"), "the text is the log, not the bookkeeping");
    b.forget(&w(1));
    assert!(HostLogs::on_disk(&d).offers().is_empty());
    // a kept again log (the same item) starts without a fence: it is not offered on an old one
    b.note_fence(&w(2), Fence { term: 3, n: 10 });
    assert!(b.keep(&w(2), "two again"));
    assert!(b.offers().is_empty());
}

#[test]
fn the_newest_kept_log_is_read_by_its_last_lines_for_collect_logs() {
    let d = dir("tail");
    assert!(newest_log_tail(&d, 3).is_empty(), "no folder, no lines");
    let a = HostLogs::on_disk(&d.join("fleet-a"));
    a.keep(&w(1), "old one\nold two\n");
    a.keep(&w(2), "l1\nl2\nl3\nl4\n");
    assert_eq!(newest_log_tail(&d, 2), vec!["l3".to_string(), "l4".to_string()]);
    assert_eq!(newest_log_tail(&d, 99).len(), 4);
}

/// D-SECR-13 (R-13): `collect_logs` reads the folder of the fleet that asked, not every fleet's.
#[test]
fn collect_logs_reads_only_the_folder_of_its_own_fleet() {
    let base = dir("fleets");
    HostLogs::on_disk(&fleet_log_dir(&base, "fleet-A")).keep(&w(1), "secret of A\nmore of A\n");
    HostLogs::on_disk(&fleet_log_dir(&base, "fleet-B")).keep(&w(2), "line of B\n");
    assert_eq!(newest_log_tail(&fleet_log_dir(&base, "fleet-B"), 5), vec!["line of B".to_string()]);
    assert_eq!(newest_log_tail(&fleet_log_dir(&base, "fleet-A"), 5), vec!["secret of A".to_string(), "more of A".to_string()]);
    assert!(newest_log_tail(&fleet_log_dir(&base, "fleet-C"), 5).is_empty(), "a fleet with no log gets nothing of the others");
    assert_ne!(fleet_log_dir(&base, "fleet-A"), fleet_log_dir(&base, "fleet-B"));
}

/// test-e 2026-12-10 (F-FLEET-43): a folder that cannot be written (a plain file sits where the folder should be) does not lose the result's log: it is kept
/// in memory for this run, and nothing is offered after a restart because nothing reached the disk.
#[test]
fn a_folder_that_cannot_be_written_keeps_the_copy_in_memory_for_this_run_only() {
    let base = dir("blocked");
    let blocked = base.join("hostlogs");
    std::fs::write(&blocked, "i am a file, not a folder").unwrap();
    let a = HostLogs::on_disk(&blocked);
    assert!(a.keep(&w(1), "the result of the job\n"), "the job's log is not lost by a disk that cannot be written");
    assert_eq!(a.get(&w(1)).as_deref(), Some("the result of the job\n"));
    assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "i am a file, not a folder", "the blocking file was not touched");
    assert_eq!(HostLogs::on_disk(&blocked).get(&w(1)), None, "after a restart nothing is there: it was never on the disk");
    a.forget(&w(1));
    assert_eq!(a.get(&w(1)), None);
}

/// test-e 2026-12-10 (F-FLEET-45): a damaged copy, a stranger's file and a copy that never got a fence are not offered, and the good copy still is.
#[test]
fn a_damaged_file_in_the_folder_does_not_stop_the_good_copy_from_being_offered_again() {
    use iyakki_work_model::Fence;
    let d = dir("damaged");
    let a = HostLogs::on_disk(&d);
    assert!(a.keep(&w(1), "good"));
    a.note_fence(&w(1), Fence { term: 2, n: 5 });
    std::fs::write(d.join("0000000099-deadbeef.log"), "{this is not json").unwrap();
    std::fs::write(d.join("notes.txt"), "a stranger's file").unwrap();
    std::fs::write(d.join("x-y.log"), "{}").unwrap();
    let b = HostLogs::on_disk(&d);
    assert_eq!(b.offers(), vec![(w(1), Fence { term: 2, n: 5 })]);
    assert_eq!(b.get(&w(1)).as_deref(), Some("good"));
    assert_eq!(b.get(&w(7)), None);
    // keeping more goes on after the damaged one: the sequence number comes after the highest one on the disk
    assert!(b.keep(&w(2), "next"));
    assert_eq!(b.get(&w(2)).as_deref(), Some("next"));
    assert!(std::fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("0000000100-")), "the new copy follows the highest number");
}
