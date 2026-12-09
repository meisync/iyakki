//! A server of the Remote files port (SFTP, FTPS) as a place of the one Files app (F-SDK-5903, tests first): browsing only, never blocking, a pinned server only.

use crate::places::{PlaceConnector, PlaceError, PlaceKind, PlaceState};
use crate::remotefiles::{Job, MemRemote, RemoteFilesPort};
use crate::remoteplace::RemotePlace;

fn rig() -> (MemRemote, RemotePlace) {
    let m = MemRemote::new().with_saved();
    let p = RemotePlace::new(Box::new(m.clone()), "nas");
    (m, p)
}

/// Ask until the place answers something other than "still working" (at most `n` asks).
fn settle(p: &mut RemotePlace, dir: &str, n: usize) -> Result<crate::files::DirListing, PlaceError> {
    for _ in 0..n {
        match p.list(dir) {
            Err(PlaceError::Busy(_)) => {}
            other => return other,
        }
    }
    panic!("still busy after {n} asks");
}

#[test]
fn the_place_is_a_remote_one_named_by_the_saved_connection_and_asks_before_anything_is_listed() {
    let (m, mut p) = rig();
    let pl = p.place();
    assert_eq!((pl.kind, pl.name.as_str(), pl.id.as_str()), (PlaceKind::Remote, "nas", "remote:nas"));
    assert!(matches!(pl.state, PlaceState::NeedsConsent(_)));
    let card = p.consent_card();
    assert!(card.contains("nas") && card.contains("SFTP") && card.contains("read") && card.contains("pinned"), "{card}");
    assert!(matches!(p.list(""), Err(PlaceError::NotAllowed)));
    assert!(m.jobs().is_empty(), "nothing reached the server before the yes");
    p.grant().unwrap();
    assert_eq!(p.place().state, PlaceState::Ready);
    p.sign_out();
    assert!(matches!(p.list(""), Err(PlaceError::NotAllowed)));
}

#[test]
fn a_listing_never_blocks_the_first_ask_says_busy_then_the_folders_come_sorted_and_each_new_ask_asks_the_server_again() {
    let (m, mut p) = rig();
    m.pin(Some("SHA256:abc"));
    p.grant().unwrap();
    assert!(matches!(p.list(""), Err(PlaceError::Busy(w)) if w.contains("nas")), "the first ask returns at once");
    let l = settle(&mut p, "", 6).unwrap();
    assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), vec![("docs", true), ("alpha.bin", false), ("Beta.txt", false), ("zeta.txt", false)]);
    let l = settle(&mut p, "docs", 6).unwrap();
    assert_eq!(l.entries[0].name, "readme.md");
    assert!(m.jobs().iter().any(|j| matches!(j, Job::List(_, d) if d == "/docs")), "{:?}", m.jobs());
    // a second look at the root asks again (a fresh listing, never a stale one)
    let asked = m.jobs().len();
    settle(&mut p, "", 6).unwrap();
    assert!(m.jobs().len() > asked);
}

#[test]
fn a_slow_server_stays_busy_and_a_failure_is_a_sentence_and_the_next_ask_tries_again() {
    let (m, mut p) = rig();
    m.pin(Some("SHA256:abc"));
    p.grant().unwrap();
    m.hold(true);
    for _ in 0..5 {
        assert!(matches!(p.list(""), Err(PlaceError::Busy(_))), "a held answer is never turned into an empty folder");
    }
    m.hold(false);
    assert!(settle(&mut p, "", 6).is_ok());
    let e = settle(&mut p, "nowhere", 6).unwrap_err();
    assert!(matches!(&e, PlaceError::Refused(s) if s.contains("no such folder")), "{e:?}");
    assert!(settle(&mut p, "docs", 6).is_ok(), "the next ask tries again");
}

#[test]
fn a_server_not_pinned_or_changed_is_refused_in_words_with_its_fingerprint_and_nothing_is_listed() {
    let (m, mut p) = rig();
    p.grant().unwrap();
    let e = settle(&mut p, "", 6).unwrap_err().sentence();
    assert!(e.contains("not pinned") && e.contains("SHA256:abc") && e.contains("Remote files"), "{e}");
    m.pin(Some("SHA256:old"));
    let e = settle(&mut p, "", 6).unwrap_err().sentence();
    assert!(e.contains("changed") && e.contains("SHA256:abc") && e.contains("SHA256:old"), "{e}");
    assert!(!m.jobs().iter().any(|j| matches!(j, Job::List(..))), "no listing was asked of an unknown server");
}

#[test]
fn a_port_without_the_manager_a_connection_that_is_gone_and_every_change_say_so_in_words() {
    let m = MemRemote::unavailable();
    let mut p = RemotePlace::new(Box::new(m), "nas");
    p.grant().unwrap();
    assert!(matches!(settle(&mut p, "", 6), Err(PlaceError::Refused(s)) if s.contains("not available")));
    let (_m, mut p) = rig();
    let mut gone = RemotePlace::new(Box::new(MemRemote::new().with_saved()), "ghost");
    gone.grant().unwrap();
    assert!(matches!(gone.list(""), Err(PlaceError::Refused(s)) if s.contains("ghost") && s.contains("saved")));
    p.grant().unwrap();
    assert!(matches!(p.read("zeta.txt"), Err(PlaceError::Refused(s)) if s.contains("Remote files")));
    for r in [p.write("a", b"x", false), p.make_dir("d"), p.delete("a")] {
        assert!(matches!(r, Err(PlaceError::Refused(s)) if s.contains("read only")));
    }
    assert!(matches!(p.list("../x"), Err(PlaceError::Refused(_))), "a dotted path never reaches the server");
}

// ---- F-SDK-5903a (tests first): the READ side of a copy: a file of the server into the person's folder through the core's transfer queue --------------

use crate::places::Fetch;
use crate::remotefiles::{State, TransferInfo};

fn open_rig() -> (MemRemote, RemotePlace) {
    let (m, mut p) = rig();
    m.pin(Some("SHA256:abc"));
    p.grant().unwrap();
    settle(&mut p, "", 6).unwrap();
    (m, p)
}

#[test]
fn a_file_of_the_server_is_fetched_through_the_transfer_queue_after_a_card_that_names_host_file_size_and_folder() {
    let (m, mut p) = open_rig();
    assert!(p.fetches());
    let card = p.fetch_card("alpha.bin", 5000).unwrap();
    for w in ["alpha.bin", "nas.lan", "nas", "Downloads", "4 KB"] {
        assert!(card.contains(w), "{w} in {card}");
    }
    assert!(m.started().is_empty(), "the card queues nothing");
    let id = p.fetch_start("alpha.bin").unwrap();
    let t = m.started();
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].download, t[0].remote.as_str(), t[0].local.as_str(), t[0].overwrite), (true, "/alpha.bin", "Downloads/alpha.bin", false));
    assert_eq!(id, 1);
    let p2 = p.fetch_card("docs/readme.md", 12).unwrap();
    assert!(p2.contains("readme.md"), "{p2}");
    p.fetch_start("docs/readme.md").unwrap();
    assert_eq!(m.started()[1].remote, "/docs/readme.md");
    assert_eq!(m.started()[1].local, "Downloads/readme.md", "only the name lands in the folder");
}

#[test]
fn a_fetch_is_refused_in_words_before_the_yes_when_the_place_is_closed_not_open_a_path_is_odd_or_the_name_is_there() {
    let (m, mut p) = rig();
    assert!(matches!(p.fetch_card("alpha.bin", 5), Err(PlaceError::NotAllowed)));
    m.pin(Some("SHA256:abc"));
    p.grant().unwrap();
    assert!(matches!(p.fetch_start("alpha.bin"), Err(PlaceError::Refused(w)) if w.contains("Open the server")), "no session yet");
    settle(&mut p, "", 6).unwrap();
    assert!(matches!(p.fetch_card("../x", 5), Err(PlaceError::Refused(_))));
    assert!(matches!(p.fetch_start("a/../x"), Err(PlaceError::Refused(_))));
    assert!(matches!(p.fetch_card("", 5), Err(PlaceError::Refused(_))));
    m.put_local("Downloads/alpha.bin", "x");
    let e = p.fetch_card("alpha.bin", 5000).unwrap_err();
    assert!(matches!(&e, PlaceError::Refused(w) if w.contains("already in") && w.contains("Downloads")), "{e:?}");
    assert!(m.started().is_empty(), "nothing was queued by any refusal");
    p.sign_out();
    assert!(matches!(p.fetch_start("beta.txt"), Err(PlaceError::NotAllowed)));
}

#[test]
fn the_progress_and_the_end_of_a_fetch_come_from_the_cores_queue_and_a_failure_is_said() {
    let (m, mut p) = open_rig();
    let id = p.fetch_start("alpha.bin").unwrap();
    assert_eq!(p.fetch_state(id + 7), None, "an id the queue does not know");
    let row = |state: State, done: u64, note: &str| TransferInfo { id, download: true, remote: "/alpha.bin".into(), local: "Downloads/alpha.bin".into(), done, total: 5000, state, note: note.into(), rate: 0, resumed: false };
    m.set_transfers(vec![row(State::Running, 1200, "")]);
    assert_eq!(p.fetch_state(id), Some(Fetch { done: 1200, total: 5000, end: None }));
    m.set_transfers(vec![row(State::Done, 5000, "")]);
    let f = p.fetch_state(id).unwrap();
    assert!(matches!(&f.end, Some(Ok(w)) if w.contains("Downloads/alpha.bin")), "{f:?}");
    m.set_transfers(vec![row(State::Failed, 100, "The disk is full.")]);
    assert!(matches!(p.fetch_state(id).unwrap().end, Some(Err(w)) if w.contains("The disk is full.")));
    m.set_transfers(vec![row(State::Cancelled, 100, "")]);
    assert!(matches!(p.fetch_state(id).unwrap().end, Some(Err(w)) if w.contains("cancel")));
}

#[test]
fn what_the_place_still_does_not_do_stays_refused_in_words_the_write_side_waits_for_the_owner() {
    let (_m, mut p) = open_rig();
    assert!(matches!(p.write("a.txt", b"x", false), Err(PlaceError::Refused(w)) if w.contains("read only")));
    assert!(matches!(p.upload_begin("a.txt", 1, false), Err(PlaceError::Refused(_))));
    assert!(matches!(p.delete("zeta.txt"), Err(PlaceError::Refused(_))));
    assert!(p.consent_card().contains("card"), "the consent card says each file asks again: {}", p.consent_card());
}

// ---- F-SDK-5903a write side (D-BULKCOPY-1, tests first): ONE warning card per copy into a server, replaced files named, one Allow, the core's log ----------

use crate::places::SendFile;

fn sf(name: &str, size: u64) -> SendFile {
    SendFile { local: format!("Documents/{name}"), name: name.into(), size }
}

#[test]
fn a_copy_into_a_server_asks_one_warning_card_with_host_folder_count_bytes_and_the_replaced_files_and_queues_nothing() {
    let (m, mut p) = open_rig();
    assert!(p.sends());
    let files = [sf("zeta.txt", 1000), sf("new.txt", 2000), sf("sub/deep.txt", 500)];
    let card = p.send_card("", &files).unwrap();
    for w in ["nas", "nas.lan", "3 files", "3 KB", "WILL BE REPLACED", "1 file"] {
        assert!(card.contains(w), "{w} in {card}");
    }
    assert!(card.contains("only this copy") && card.contains("1 file is"), "{card}");
    assert!(m.started().is_empty() && m.audit().is_empty(), "the card queues and logs nothing");
}

#[test]
fn one_yes_queues_every_file_as_an_upload_that_replaces_and_the_core_logs_the_approval_and_then_the_one_result() {
    let (m, mut p) = open_rig();
    let files = [sf("zeta.txt", 1000), sf("new.txt", 2000)];
    p.send_card("docs", &files).unwrap();
    let ids = p.send_start("docs", &files).unwrap();
    assert_eq!(ids.len(), 2);
    let s = m.started();
    assert_eq!((s[0].download, s[0].remote.as_str(), s[0].local.as_str(), s[0].overwrite), (false, "/docs/zeta.txt", "Documents/zeta.txt", true));
    assert_eq!(s[1].remote, "/docs/new.txt");
    assert!(m.audit().len() == 1 && m.audit()[0].contains("approved") && m.audit()[0].contains("nas") && m.audit()[0].contains("2 files"), "{:?}", m.audit());
    let row = |id: u64, state: State, done: u64, note: &str| TransferInfo { id, download: false, remote: "/docs/x".into(), local: "Documents/x".into(), done, total: 1000, state, note: note.into(), rate: 0, resumed: false };
    m.set_transfers(vec![row(ids[0], State::Running, 400, ""), row(ids[1], State::Queued, 0, "")]);
    let f = p.send_state(&ids).unwrap();
    assert!(f.end.is_none() && f.done == 400 && f.total == 2000, "{f:?}");
    assert_eq!(m.audit().len(), 1, "no result yet");
    m.set_transfers(vec![row(ids[0], State::Done, 1000, ""), row(ids[1], State::Done, 1000, "")]);
    let f = p.send_state(&ids).unwrap();
    assert!(matches!(&f.end, Some(Ok(w)) if w.contains("2 files")), "{f:?}");
    p.send_state(&ids);
    assert_eq!(m.audit().len(), 2, "the result is logged once: {:?}", m.audit());
    assert!(m.audit()[1].contains("done"));
}

#[test]
fn a_failed_copy_is_said_and_logged_and_every_refusal_comes_in_words_before_the_yes_with_nothing_queued() {
    let (m, mut p) = open_rig();
    let files = [sf("a.txt", 10)];
    let ids = p.send_start("", &files).unwrap();
    let row = TransferInfo { id: ids[0], download: false, remote: "/a.txt".into(), local: "Documents/a.txt".into(), done: 1, total: 10, state: State::Failed, note: "The server is full.".into(), rate: 0, resumed: false };
    m.set_transfers(vec![row]);
    assert!(matches!(p.send_state(&ids).unwrap().end, Some(Err(w)) if w.contains("The server is full.")));
    assert!(m.audit().last().unwrap().contains("failed") && m.audit().last().unwrap().contains("The server is full."));
    let before = m.started().len();
    assert!(matches!(p.send_card("", &[]), Err(PlaceError::Refused(w)) if w.contains("Nothing to copy")));
    assert!(matches!(p.send_card("../x", &files), Err(PlaceError::Refused(_))));
    assert!(matches!(p.send_start("", &[sf("../evil", 1)]), Err(PlaceError::Refused(_))));
    p.sign_out();
    assert!(matches!(p.send_card("", &files), Err(PlaceError::NotAllowed)));
    assert!(matches!(p.send_start("", &files), Err(PlaceError::NotAllowed)));
    let (_m2, mut q) = rig();
    q.grant().unwrap();
    assert!(matches!(q.send_start("", &files), Err(PlaceError::Refused(w)) if w.contains("Open the server")));
    assert_eq!(m.started().len(), before);
}

#[test]
fn a_copy_into_the_top_folder_names_one_slash_not_two() {
    let (m, mut p) = open_rig();
    let files = [sf("zeta.txt", 10), sf("sub/deep.txt", 5)];
    p.send_start("", &files).unwrap();
    let r: Vec<String> = m.started().into_iter().map(|s| s.remote).collect();
    assert_eq!(r, vec!["/zeta.txt".to_string(), "/sub/deep.txt".to_string()]);
}

fn row_of(id: u64, state: State, note: &str) -> TransferInfo {
    TransferInfo { id, download: false, remote: "/x".into(), local: "Documents/x".into(), done: 1, total: 10, state, note: note.into(), rate: 0, resumed: false }
}

#[test]
fn a_cancelled_copy_a_failure_without_a_note_and_a_failure_among_done_rows_each_end_in_words_and_are_logged_once() {
    let (m, mut p) = open_rig();
    let files = [sf("a.txt", 10), sf("b.txt", 10)];
    let ids = p.send_start("", &files).unwrap();
    // one done, one cancelled: the copy is cancelled, said once, logged once
    m.set_transfers(vec![row_of(ids[0], State::Done, ""), row_of(ids[1], State::Cancelled, "")]);
    assert!(matches!(p.send_state(&ids).unwrap().end, Some(Err(w)) if w == "The copy was cancelled."));
    p.send_state(&ids);
    let logged = m.audit().iter().filter(|l| l.contains("failed: The copy was cancelled.")).count();
    assert_eq!(logged, 1, "{:?}", m.audit());
    // a failure with no note of its own gets a plain sentence, and a failure beats a done row
    let (m, mut p) = open_rig();
    let ids = p.send_start("", &files).unwrap();
    m.set_transfers(vec![row_of(ids[0], State::Done, ""), row_of(ids[1], State::Failed, "")]);
    assert!(matches!(p.send_state(&ids).unwrap().end, Some(Err(w)) if w == "The copy failed."));
}

#[test]
fn a_copy_with_rows_missing_from_the_queue_is_not_done_and_no_ids_or_unknown_ids_say_nothing() {
    let (m, mut p) = open_rig();
    let files = [sf("a.txt", 10), sf("b.txt", 10)];
    let ids = p.send_start("", &files).unwrap();
    assert!(p.send_state(&[]).is_none(), "no ids, no state");
    assert!(p.send_state(&[999]).is_none(), "an id the queue does not hold");
    // only one of the two rows is in the queue yet and it is done: not finished, no result in the log
    m.set_transfers(vec![row_of(ids[0], State::Done, "")]);
    let f = p.send_state(&ids).unwrap();
    assert!(f.end.is_none(), "{f:?}");
    assert_eq!(m.audit().len(), 1, "only the approval is logged: {:?}", m.audit());
}

#[test]
fn the_copy_card_counts_one_file_in_the_singular_and_says_how_many_are_replaced_or_that_it_is_not_known() {
    let (_m, mut p) = open_rig();
    // the top folder was listed (zeta.txt is there): a new name replaces nothing
    let card = p.send_card("", &[sf("brand-new.txt", 1024)]).unwrap();
    assert!(card.contains("Copy 1 file (1 KB)") && card.contains("0 files are in that folder now"), "{card}");
    let card = p.send_card("", &[sf("zeta.txt", 1024)]).unwrap();
    assert!(card.contains("1 file is in that folder now"), "{card}");
    // a folder that was never listed: said as not known, never as zero
    let card = p.send_card("docs", &[sf("zeta.txt", 1024)]).unwrap();
    assert!(card.contains("not known") && !card.contains("0 files are"), "{card}");
}
