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
