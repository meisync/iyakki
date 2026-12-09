//! Tests of the host door (F-SDK-9900): an in-process connector over an in-memory folder and in-memory own files. Nothing here touches a disk or a network.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::files::{FileChange, FileEntry, Files, Listing};
use crate::hostdoor::*;
use crate::hostdoor_engine::HostDoor;

/// The person's own files, in memory.
#[derive(Default)]
struct MemFiles {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    dirs: Mutex<BTreeSet<String>>,
    writes: AtomicUsize,
}

impl MemFiles {
    fn with(files: &[(&str, &str)]) -> MemFiles {
        let m = MemFiles::default();
        for (p, c) in files {
            m.files.lock().unwrap().insert((*p).into(), c.as_bytes().to_vec());
            let mut d = String::new();
            for part in p.split('/').rev().skip(1).collect::<Vec<_>>().into_iter().rev() {
                d = if d.is_empty() { part.into() } else { format!("{d}/{part}") };
                m.dirs.lock().unwrap().insert(d.clone());
            }
        }
        m
    }
    fn get(&self, p: &str) -> Option<String> {
        self.files.lock().unwrap().get(p).map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

impl Files for MemFiles {
    fn list(&self, _user: &str, dir: &str) -> Result<Listing, String> {
        let mut entries = Vec::new();
        let pre = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        for d in self.dirs.lock().unwrap().iter() {
            if let Some(n) = d.strip_prefix(&pre) {
                if !n.contains('/') && !n.is_empty() {
                    entries.push(FileEntry { name: n.into(), is_dir: true, size: 0, modified: None });
                }
            }
        }
        for (p, b) in self.files.lock().unwrap().iter() {
            if let Some(n) = p.strip_prefix(&pre) {
                if !n.contains('/') {
                    entries.push(FileEntry { name: n.into(), is_dir: false, size: b.len() as u64, modified: None });
                }
            }
        }
        Ok(Listing { dir: dir.into(), entries, truncated: false })
    }
    fn read_bytes(&self, _user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        let b = self.files.lock().unwrap().get(path).cloned().ok_or("no such file")?;
        if b.len() > max {
            return Err("too large".into());
        }
        Ok(b)
    }
    fn apply(&self, _user: &str, c: &FileChange) -> Result<String, String> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        match c {
            FileChange::MakeDir { dir, name } => {
                self.dirs.lock().unwrap().insert(crate::files::join(dir, name));
                Ok("made".into())
            }
            FileChange::SaveBytes { path, bytes } => {
                self.files.lock().unwrap().insert(path.clone(), bytes.clone());
                Ok("saved".into())
            }
            _ => Err("not in the test".into()),
        }
    }
}

/// The offered folder of the window's computer, in memory. Counts every call (the "no background reading" test) and can be slow to nothing.
#[derive(Default)]
struct MemConn {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    dirs: Mutex<BTreeSet<String>>,
    calls: AtomicUsize,
    released: AtomicBool,
    evil_names: Mutex<Vec<String>>,
}

impl MemConn {
    fn with(files: &[(&str, &str)]) -> Arc<MemConn> {
        let m = MemConn::default();
        for (p, c) in files {
            m.files.lock().unwrap().insert((*p).into(), c.as_bytes().to_vec());
            let mut d = String::new();
            for part in p.split('/').rev().skip(1).collect::<Vec<_>>().into_iter().rev() {
                d = if d.is_empty() { part.into() } else { format!("{d}/{part}") };
                m.dirs.lock().unwrap().insert(d.clone());
            }
        }
        Arc::new(m)
    }
    fn get(&self, p: &str) -> Option<String> {
        self.files.lock().unwrap().get(p).map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

impl DoorConnector for MemConn {
    fn list(&self, dir: &str) -> Result<Vec<DoorEntry>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let pre = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut v = Vec::new();
        for d in self.dirs.lock().unwrap().iter() {
            if let Some(n) = d.strip_prefix(&pre) {
                if !n.contains('/') && !n.is_empty() {
                    v.push(DoorEntry { name: n.into(), is_dir: true, size: 0 });
                }
            }
        }
        for (p, b) in self.files.lock().unwrap().iter() {
            if let Some(n) = p.strip_prefix(&pre) {
                if !n.contains('/') {
                    v.push(DoorEntry { name: n.into(), is_dir: false, size: b.len() as u64 });
                }
            }
        }
        for n in self.evil_names.lock().unwrap().iter() {
            v.push(DoorEntry { name: n.clone(), is_dir: false, size: 1 });
        }
        Ok(v)
    }
    fn read(&self, path: &str, max: usize) -> Result<Vec<u8>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let b = self.files.lock().unwrap().get(path).cloned().ok_or("no such file")?;
        let _ = max;
        Ok(b)
    }
    fn exists(&self, path: &str) -> Result<bool, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.files.lock().unwrap().contains_key(path) || self.dirs.lock().unwrap().contains(path))
    }
    fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut f = self.files.lock().unwrap();
        if f.contains_key(path) && !replace {
            return Err("that name already exists".into());
        }
        f.insert(path.into(), bytes.to_vec());
        Ok(())
    }
    fn mkdir(&self, path: &str) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.dirs.lock().unwrap().insert(path.into());
        Ok(())
    }
    fn append(&self, path: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut f = self.files.lock().unwrap();
        let have = f.get(path).map_or(0, |b| b.len() as u64);
        if have != offset {
            return Err(format!("the file holds {have} bytes, not {offset}"));
        }
        f.entry(path.to_string()).or_default().extend_from_slice(bytes);
        Ok(())
    }
    fn rename_new(&self, from: &str, to: &str) -> Result<(), String> {
        let mut f = self.files.lock().unwrap();
        if f.contains_key(to) {
            return Err("that name already exists".into());
        }
        let b = f.remove(from).ok_or("no such file")?;
        f.insert(to.to_string(), b);
        Ok(())
    }
    fn remove(&self, path: &str) -> Result<(), String> {
        self.files.lock().unwrap().remove(path).map(|_| ()).ok_or_else(|| "no such file".to_string())
    }
    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

const H1: &str = "handle-0000000001-aaaa";
const H2: &str = "handle-0000000002-bbbb";

fn call(d: &HostDoor, f: &MemFiles, req: DoorReq) -> Result<DoorReply, String> {
    d.call(f, "ann", "files", &req)
}

fn card_call(r: Result<DoorReply, String>) -> String {
    match r.unwrap() {
        DoorReply::Card { call, .. } => call,
        other => panic!("not a card: {other:?}"),
    }
}

fn words(r: Result<DoorReply, String>) -> String {
    match r.unwrap() {
        DoorReply::Card { words, .. } | DoorReply::Done { words } => words,
        other => panic!("no words: {other:?}"),
    }
}

/// A door with an offered and accepted folder.
fn open(conn: &Arc<MemConn>) -> HostDoor {
    let d = HostDoor::new();
    let c = card_call(d.offer("ann", "Ann's laptop", "Photos", H1, conn.clone()));
    assert!(matches!(call(&d, &MemFiles::default(), DoorReq::OfferAnswer { call: c, approve: true }).unwrap(), DoorReply::Done { .. }));
    d
}

fn jobs(d: &HostDoor, f: &MemFiles) -> Vec<DoorJob> {
    match call(d, f, DoorReq::Queue).unwrap() {
        DoorReply::Queue { jobs } => jobs,
        o => panic!("{o:?}"),
    }
}

fn state(d: &HostDoor, f: &MemFiles, id: u64) -> JobState {
    jobs(d, f).into_iter().find(|j| j.id == id).unwrap().state
}

fn ask_in(d: &HostDoor, f: &MemFiles, paths: &[&str], exists: Exists) -> String {
    card_call(call(d, f, DoorReq::CopyAsk { direction: Direction::In, paths: paths.iter().map(|s| s.to_string()).collect(), dest: "Uploads".into(), exists }))
}

fn yes(d: &HostDoor, f: &MemFiles, c: String) -> u64 {
    match call(d, f, DoorReq::CopyAnswer { call: c, approve: true }).unwrap() {
        DoorReply::Done { words } => words.split_whitespace().find_map(|w| w.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().ok()).unwrap_or_else(|| panic!("no job number in {words}")),
        o => panic!("{o:?}"),
    }
}

fn steps(d: &HostDoor, f: &MemFiles, n: usize) {
    for _ in 0..n {
        call(d, f, DoorReq::Step).unwrap();
    }
}

// ---- the offer and the grant ----

#[test]
fn an_offered_folder_is_closed_until_the_person_says_yes_and_the_card_names_the_computer_and_the_folder() {
    let conn = MemConn::with(&[("a.txt", "hello")]);
    let d = HostDoor::new();
    let f = MemFiles::default();
    let r = d.offer("ann", "Ann's laptop", "Photos", H1, conn.clone()).unwrap();
    let DoorReply::Card { call: c, words } = r else { panic!() };
    assert!(words.contains("Ann's laptop") && words.contains("Photos"), "{words}");
    assert!(words.contains("only that folder"), "{words}");
    let DoorReply::Status(s) = call(&d, &f, DoorReq::Status).unwrap() else { panic!() };
    assert!(s.offered && !s.active && s.waiting_card.as_deref() == Some(c.as_str()));
    assert!(call(&d, &f, DoorReq::List { dir: String::new() }).unwrap_err().contains("yes"));
    call(&d, &f, DoorReq::OfferAnswer { call: c, approve: true }).unwrap();
    let DoorReply::Listing { entries, .. } = call(&d, &f, DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "a.txt");
}

#[test]
fn a_no_drops_the_offer_and_lets_the_connector_know() {
    let conn = MemConn::with(&[]);
    let d = HostDoor::new();
    let f = MemFiles::default();
    let c = card_call(d.offer("ann", "Mac", "Docs", H1, conn.clone()));
    call(&d, &f, DoorReq::OfferAnswer { call: c, approve: false }).unwrap();
    assert!(conn.released.load(Ordering::SeqCst));
    let DoorReply::Status(s) = call(&d, &f, DoorReq::Status).unwrap() else { panic!() };
    assert!(!s.offered && !s.active);
    assert!(call(&d, &f, DoorReq::List { dir: String::new() }).is_err());
}

#[test]
fn a_handle_is_one_time_and_must_be_long_enough() {
    let d = HostDoor::new();
    assert!(d.offer("ann", "Mac", "Docs", "short", MemConn::with(&[])).unwrap_err().contains("handle"));
    d.offer("ann", "Mac", "Docs", H1, MemConn::with(&[])).unwrap();
    // the same handle again (also for another person) is refused
    assert!(d.offer("ann", "Mac", "Docs", H1, MemConn::with(&[])).unwrap_err().contains("handle"));
    assert!(d.offer("gus", "Mac", "Docs", H1, MemConn::with(&[])).unwrap_err().contains("handle"));
    d.offer("ann", "Mac", "Docs", H2, MemConn::with(&[])).unwrap();
}

#[test]
fn one_folder_at_a_time_a_new_offer_lets_the_old_one_go_at_once() {
    let first = MemConn::with(&[("one.txt", "1")]);
    let d = open(&first);
    let f = MemFiles::default();
    let second = MemConn::with(&[("two.txt", "2")]);
    let c = card_call(d.offer("ann", "Mac", "Other", H2, second.clone()));
    assert!(first.released.load(Ordering::SeqCst), "the old grant must be let go when another folder is offered");
    // until the yes there is no open door at all
    assert!(call(&d, &f, DoorReq::List { dir: String::new() }).is_err());
    call(&d, &f, DoorReq::OfferAnswer { call: c, approve: true }).unwrap();
    let DoorReply::Listing { entries, .. } = call(&d, &f, DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    assert_eq!(entries[0].name, "two.txt");
}

#[test]
fn revoke_closes_the_door_and_cancels_the_copies_that_wait() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let id = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    call(&d, &f, DoorReq::Revoke).unwrap();
    assert!(conn.released.load(Ordering::SeqCst));
    assert!(call(&d, &f, DoorReq::List { dir: String::new() }).is_err());
    assert_eq!(state(&d, &f, id), JobState::Cancelled);
    steps(&d, &f, 3);
    assert!(f.get("Uploads/a.txt").is_none());
}

#[test]
fn only_the_files_app_and_only_the_person_who_was_asked_can_use_the_door() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let d = open(&conn);
    let f = MemFiles::default();
    assert_eq!(d.call(&f, "ann", "chat", &DoorReq::Status).unwrap_err(), "Only the Files app can use the computer's folder.");
    // another person sees no offer and cannot answer ann's cards
    let DoorReply::Status(s) = d.call(&f, "gus", "files", &DoorReq::Status).unwrap() else { panic!() };
    assert!(!s.offered);
    assert!(d.call(&f, "gus", "files", &DoorReq::List { dir: String::new() }).is_err());
    let c = ask_in(&d, &f, &["a.txt"], Exists::Fail);
    assert!(d.call(&f, "gus", "files", &DoorReq::CopyAnswer { call: c.clone(), approve: true }).is_err());
    // ann's own answer still works afterwards
    assert!(call(&d, &f, DoorReq::CopyAnswer { call: c, approve: true }).is_ok());
}

// ---- reading ----

#[test]
fn no_background_reading_the_connector_is_asked_nothing_until_a_call_needs_it() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let d = open(&conn);
    let f = MemFiles::default();
    call(&d, &f, DoorReq::Status).unwrap();
    call(&d, &f, DoorReq::Queue).unwrap();
    call(&d, &f, DoorReq::Step).unwrap();
    assert_eq!(conn.calls.load(Ordering::SeqCst), 0, "a session with no clicks must make zero connector calls");
    call(&d, &f, DoorReq::List { dir: String::new() }).unwrap();
    assert_eq!(conn.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn secret_kind_names_and_names_that_try_to_leave_the_folder_are_skipped_in_a_listing_and_refused_to_read() {
    let conn = MemConn::with(&[("notes.txt", "n"), ("id_rsa", "k"), ("site.pem", "p"), (".ssh/config", "c")]);
    conn.evil_names.lock().unwrap().extend(["../outside".to_string(), "a/b".to_string()]);
    let d = open(&conn);
    let f = MemFiles::default();
    let DoorReply::Listing { entries, skipped, .. } = call(&d, &f, DoorReq::List { dir: String::new() }).unwrap() else { panic!() };
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["notes.txt"]);
    assert_eq!(skipped, 5, "id_rsa, site.pem, .ssh and the two evil names are counted, never shown");
    assert!(call(&d, &f, DoorReq::Read { path: "id_rsa".into(), max: 100 }).unwrap_err().contains("never sent"));
    assert!(call(&d, &f, DoorReq::Read { path: "../etc/passwd".into(), max: 100 }).is_err());
    let DoorReply::Data { b64 } = call(&d, &f, DoorReq::Read { path: "notes.txt".into(), max: 100 }).unwrap() else { panic!() };
    assert_eq!(b64_decode(&b64).unwrap(), b"n");
}

// ---- the copy card and the queue ----

#[test]
fn a_copy_card_says_what_how_many_files_how_many_bytes_and_which_way_and_nothing_starts_before_the_yes() {
    let conn = MemConn::with(&[("pics/a.jpg", "12345"), ("pics/b.jpg", "123"), ("note.txt", "hi")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let r = call(&d, &f, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["pics".into(), "note.txt".into()], dest: "Uploads".into(), exists: Exists::Fail });
    let w = words(r);
    for part in ["Ann's laptop", "Photos", "3 files", "10 B", "to your files", "Uploads", "Nothing starts"] {
        assert!(w.contains(part), "{part} missing from: {w}");
    }
    assert_eq!(f.writes.load(Ordering::SeqCst), 0);
    assert!(jobs(&d, &f).is_empty());
}

#[test]
fn a_no_on_a_copy_card_writes_nothing_and_a_call_answers_once() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let c = ask_in(&d, &f, &["a.txt"], Exists::Fail);
    let w = words(call(&d, &f, DoorReq::CopyAnswer { call: c.clone(), approve: false }));
    assert!(w.contains("you said no"), "{w}");
    assert!(call(&d, &f, DoorReq::CopyAnswer { call: c, approve: true }).unwrap_err().contains("no such question"));
    steps(&d, &f, 3);
    assert_eq!(f.writes.load(Ordering::SeqCst), 0);
    assert!(jobs(&d, &f).is_empty());
}

#[test]
fn a_copy_in_runs_after_the_yes_and_makes_the_folders_and_files() {
    let conn = MemConn::with(&[("pics/a.jpg", "AAA"), ("pics/sub/b.jpg", "BB"), ("note.txt", "hi")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let id = yes(&d, &f, ask_in(&d, &f, &["pics", "note.txt"], Exists::Fail));
    assert_eq!(state(&d, &f, id), JobState::Running);
    steps(&d, &f, 20);
    assert_eq!(state(&d, &f, id), JobState::Done);
    assert_eq!(f.get("Uploads/pics/a.jpg").as_deref(), Some("AAA"));
    assert_eq!(f.get("Uploads/pics/sub/b.jpg").as_deref(), Some("BB"));
    assert_eq!(f.get("Uploads/note.txt").as_deref(), Some("hi"));
    let j = jobs(&d, &f).remove(0);
    assert_eq!((j.files, j.done_files, j.bytes, j.done_bytes), (3, 3, 7, 7));
}

#[test]
fn a_copy_out_reads_the_persons_files_and_writes_into_the_offered_folder() {
    let conn = MemConn::with(&[]);
    let d = open(&conn);
    let f = MemFiles::with(&[("Docs/report.txt", "RRR"), ("Docs/img/p.png", "PP")]);
    let c = card_call(call(&d, &f, DoorReq::CopyAsk { direction: Direction::Out, paths: vec!["Docs".into()], dest: "backup".into(), exists: Exists::Fail }));
    let id = yes(&d, &f, c);
    steps(&d, &f, 20);
    assert_eq!(state(&d, &f, id), JobState::Done);
    assert_eq!(conn.get("backup/Docs/report.txt").as_deref(), Some("RRR"));
    assert_eq!(conn.get("backup/Docs/img/p.png").as_deref(), Some("PP"));
}

#[test]
fn a_second_copy_waits_in_the_queue_and_starts_when_the_first_is_done() {
    let conn = MemConn::with(&[("a.txt", "A"), ("b.txt", "B")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let one = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    let two = yes(&d, &f, ask_in(&d, &f, &["b.txt"], Exists::Fail));
    assert_eq!((state(&d, &f, one), state(&d, &f, two)), (JobState::Running, JobState::Queued));
    steps(&d, &f, 1);
    assert!(f.get("Uploads/b.txt").is_none(), "a queued copy must not start before its turn");
    steps(&d, &f, 10);
    assert_eq!((state(&d, &f, one), state(&d, &f, two)), (JobState::Done, JobState::Done));
    assert_eq!(f.get("Uploads/b.txt").as_deref(), Some("B"));
}

#[test]
fn run_now_starts_a_queued_copy_even_while_another_runs() {
    let conn = MemConn::with(&[("a.txt", "A"), ("b.txt", "B")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let one = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    let two = yes(&d, &f, ask_in(&d, &f, &["b.txt"], Exists::Fail));
    call(&d, &f, DoorReq::RunNow { job: two }).unwrap();
    assert_eq!((state(&d, &f, one), state(&d, &f, two)), (JobState::Running, JobState::Running));
    steps(&d, &f, 3);
    assert_eq!(f.get("Uploads/b.txt").as_deref(), Some("B"));
    assert!(call(&d, &f, DoorReq::RunNow { job: 999 }).is_err());
}

#[test]
fn pause_stops_a_copy_between_files_the_next_one_takes_its_place_and_resume_goes_on_where_it_stopped() {
    let conn = MemConn::with(&[("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let one = yes(&d, &f, ask_in(&d, &f, &["a.txt", "b.txt"], Exists::Fail));
    let two = yes(&d, &f, ask_in(&d, &f, &["c.txt"], Exists::Fail));
    steps(&d, &f, 2); // the Uploads folder, then a.txt
    assert_eq!(f.get("Uploads/a.txt").as_deref(), Some("A"));
    call(&d, &f, DoorReq::Pause { job: one }).unwrap();
    assert_eq!((state(&d, &f, one), state(&d, &f, two)), (JobState::Paused, JobState::Running));
    steps(&d, &f, 6);
    assert!(f.get("Uploads/b.txt").is_none(), "a paused copy must not move on");
    assert_eq!(state(&d, &f, two), JobState::Done);
    call(&d, &f, DoorReq::Resume { job: one }).unwrap();
    steps(&d, &f, 6);
    assert_eq!(state(&d, &f, one), JobState::Done);
    assert_eq!(f.get("Uploads/b.txt").as_deref(), Some("B"));
    assert!(call(&d, &f, DoorReq::Pause { job: one }).unwrap_err().contains("already"));
}

#[test]
fn cancel_stops_a_running_or_waiting_copy_and_says_what_was_already_copied() {
    let conn = MemConn::with(&[("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let one = yes(&d, &f, ask_in(&d, &f, &["a.txt", "b.txt"], Exists::Fail));
    let two = yes(&d, &f, ask_in(&d, &f, &["c.txt"], Exists::Fail));
    steps(&d, &f, 2);
    let w = words(call(&d, &f, DoorReq::Cancel { job: one }));
    assert!(w.contains("1 file") && w.contains("stay"), "{w}");
    call(&d, &f, DoorReq::Cancel { job: two }).unwrap();
    steps(&d, &f, 8);
    assert_eq!((state(&d, &f, one), state(&d, &f, two)), (JobState::Cancelled, JobState::Cancelled));
    assert!(f.get("Uploads/b.txt").is_none() && f.get("Uploads/c.txt").is_none());
    assert!(call(&d, &f, DoorReq::Cancel { job: one }).is_err());
}

#[test]
fn a_name_that_exists_follows_the_choice_fail_keep_both_or_replace() {
    let conn = MemConn::with(&[("a.txt", "NEW")]);
    let d = open(&conn);
    let f = MemFiles::with(&[("Uploads/a.txt", "OLD")]);
    let fail = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    steps(&d, &f, 5);
    assert_eq!(state(&d, &f, fail), JobState::Failed);
    assert_eq!(f.get("Uploads/a.txt").as_deref(), Some("OLD"));
    let w = jobs(&d, &f).into_iter().find(|j| j.id == fail).unwrap().words;
    assert!(w.contains("already") && w.contains("a.txt"), "{w}");
    yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::KeepBoth));
    steps(&d, &f, 5);
    assert_eq!(f.get("Uploads/a (2).txt").as_deref(), Some("NEW"));
    assert_eq!(f.get("Uploads/a.txt").as_deref(), Some("OLD"));
    yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Replace));
    steps(&d, &f, 5);
    assert_eq!(f.get("Uploads/a.txt").as_deref(), Some("NEW"));
}

#[test]
fn a_file_over_the_limit_and_secret_files_are_left_out_of_the_plan_in_words() {
    let conn = MemConn::with(&[("ok.txt", "ok"), ("id_ed25519", "k"), ("dir/server.key", "k"), ("dir/fine.txt", "f")]);
    conn.files.lock().unwrap().insert("huge.bin".into(), vec![0u8; MAX_DOOR_FILE + 1]);
    let d = open(&conn);
    let f = MemFiles::default();
    let w = words(call(&d, &f, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["ok.txt".into(), "dir".into(), "huge.bin".into()], dest: "Uploads".into(), exists: Exists::Fail }));
    assert!(w.contains("2 files"), "{w}");
    assert!(w.contains("never sent") && w.contains("too big"), "{w}");
    let err = call(&d, &f, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["id_ed25519".into()], dest: String::new(), exists: Exists::Fail }).unwrap_err();
    assert!(err.contains("never sent"), "{err}");
}

#[test]
fn at_most_four_copies_wait_for_an_answer() {
    let conn = MemConn::with(&[("a.txt", "A")]);
    let d = open(&conn);
    let f = MemFiles::default();
    for _ in 0..MAX_PENDING_COPIES {
        ask_in(&d, &f, &["a.txt"], Exists::Fail);
    }
    let e = call(&d, &f, DoorReq::CopyAsk { direction: Direction::In, paths: vec!["a.txt".into()], dest: String::new(), exists: Exists::Fail }).unwrap_err();
    assert!(e.contains("waiting"), "{e}");
}

#[test]
fn every_step_is_audited_by_names_and_sizes_and_never_by_content() {
    let conn = MemConn::with(&[("a.txt", "TOP-SECRET-CONTENT")]);
    let d = HostDoor::new();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    d.set_audit(Arc::new(move |u, l| s2.lock().unwrap().push(format!("{u}: {l}"))));
    let f = MemFiles::default();
    let c = card_call(d.offer("ann", "Ann's laptop", "Photos", H1, conn.clone()));
    call(&d, &f, DoorReq::OfferAnswer { call: c, approve: true }).unwrap();
    let id = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    call(&d, &f, DoorReq::Pause { job: id }).unwrap();
    call(&d, &f, DoorReq::Resume { job: id }).unwrap();
    let two = yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Replace));
    call(&d, &f, DoorReq::RunNow { job: two }).unwrap();
    steps(&d, &f, 8);
    call(&d, &f, DoorReq::Revoke).unwrap();
    let all = seen.lock().unwrap().join("\n");
    for part in ["door.offer", "door.granted", "copy.asked", "copy.answered", "job.queued", "job.pause", "job.resume", "job.run_now", "job.done", "door.revoke", "a.txt", "Ann's laptop"] {
        assert!(all.contains(part), "{part} missing:\n{all}");
    }
    assert!(!all.contains("TOP-SECRET-CONTENT"), "contents must never reach the audit:\n{all}");
    assert_eq!(d.audit_lines().len(), seen.lock().unwrap().len());
}

// ---- F-SDK-9950e: bytes in pieces into a file of the offered folder (Append, AppendAnswer, Finish, Discard) ----

fn append(path: &str, offset: u64, total: u64, bytes: &[u8]) -> DoorReq {
    DoorReq::Append { path: path.into(), offset, total, b64: b64_encode(bytes) }
}

/// The first piece's question and the person's yes.
fn allow_append(d: &HostDoor, f: &MemFiles, path: &str, total: u64) {
    let c = card_call(call(d, f, append(path, 0, total, b"")));
    assert!(matches!(call(d, f, DoorReq::AppendAnswer { call: c, approve: true }).unwrap(), DoorReply::Done { .. }));
}

#[test]
fn a_save_in_pieces_asks_first_nothing_reaches_the_folder_before_the_yes_and_a_no_ends_it() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let (d, f) = (open(&conn), MemFiles::default());
    let DoorReply::Card { call: c1, words } = call(&d, &f, append("big.bin", 0, 10, b"abcd")).unwrap() else { panic!() };
    assert!(words.contains("big.bin") && words.contains("Ann's laptop") && words.contains("Photos") && words.contains("10 B"), "{words}");
    assert!(conn.files.lock().unwrap().keys().all(|k| !k.starts_with("big.bin")), "nothing written before the yes");
    // asked again before the answer: the same question, not a second one
    assert_eq!(card_call(call(&d, &f, append("big.bin", 0, 10, b"abcd"))), c1);
    assert!(call(&d, &f, DoorReq::AppendAnswer { call: "nope".into(), approve: true }).is_err());
    let w = words_of(call(&d, &f, DoorReq::AppendAnswer { call: c1, approve: false }));
    assert!(w.contains("Not saved"), "{w}");
    assert!(conn.files.lock().unwrap().keys().all(|k| !k.starts_with("big.bin")));
    // after a no the next piece asks again with a new question
    assert!(matches!(call(&d, &f, append("big.bin", 0, 10, b"abcd")).unwrap(), DoorReply::Card { .. }));
}

fn words_of(r: Result<DoorReply, String>) -> String {
    words(r)
}

#[test]
fn pieces_in_order_make_a_part_file_and_finish_gives_it_its_name_without_replacing_anything() {
    let conn = MemConn::with(&[("a.txt", "x"), ("big.bin", "OLD")]);
    let (d, f) = (open(&conn), MemFiles::default());
    allow_append(&d, &f, "big.bin", 6);
    call(&d, &f, append("big.bin", 0, 6, b"abc")).unwrap();
    assert_eq!(conn.get("big.bin.part").as_deref(), Some("abc"));
    call(&d, &f, append("big.bin", 3, 6, b"def")).unwrap();
    let w = words_of(call(&d, &f, DoorReq::Finish { path: "big.bin".into() }));
    assert!(w.contains("big (2).bin"), "{w}");
    assert_eq!(conn.get("big.bin").as_deref(), Some("OLD"), "the file that was there stays");
    assert_eq!(conn.get("big (2).bin").as_deref(), Some("abcdef"));
    assert!(conn.get("big.bin.part").is_none());
    // a finished file needs a new question
    assert!(matches!(call(&d, &f, append("big.bin", 0, 6, b"abc")).unwrap(), DoorReply::Card { .. }));
}

#[test]
fn a_piece_out_of_order_a_short_finish_and_a_too_big_piece_are_refused_in_words() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let (d, f) = (open(&conn), MemFiles::default());
    allow_append(&d, &f, "n.bin", 8);
    call(&d, &f, append("n.bin", 0, 8, b"abc")).unwrap();
    let e = call(&d, &f, append("n.bin", 5, 8, b"zz")).unwrap_err();
    assert!(e.contains("holds 3 bytes"), "{e}");
    let e = call(&d, &f, append("n.bin", 0, 8, b"zz")).unwrap_err();
    assert!(e.contains("holds 3 bytes"), "{e}");
    let e = call(&d, &f, DoorReq::Finish { path: "n.bin".into() }).unwrap_err();
    assert!(e.contains("3 of 8"), "{e}");
    assert!(conn.get("n.bin").is_none(), "a short file is never given its name");
    let e = call(&d, &f, append("n.bin", 3, 8, b"123456")).unwrap_err();
    assert!(e.contains("more than"), "{e}");
    let big = DoorReq::Append { path: "n.bin".into(), offset: 3, total: 8, b64: b64_encode(&vec![0u8; MAX_APPEND_PIECE + 1]) };
    assert!(check_door_req(&big).unwrap_err().contains("4 MB"));
    assert!(check_door_req(&append("huge", 0, MAX_APPEND_TOTAL + 1, b"")).unwrap_err().contains("GB"));
    assert!(check_door_req(&DoorReq::Append { path: "n.bin".into(), offset: 0, total: 1, b64: "!!!".into() }).is_err());
}

#[test]
fn only_a_plain_name_of_the_offered_folder_is_saved_never_a_key_a_part_name_or_a_way_out() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let (d, f) = (open(&conn), MemFiles::default());
    for p in ["../x", "/etc/x", "a/../b", "id_rsa", "d/.ssh/x", "k.pem", "", "x.part", "dir/y.PART"] {
        assert!(call(&d, &f, append(p, 0, 1, b"a")).is_err(), "{p}");
        assert!(call(&d, &f, DoorReq::Finish { path: p.into() }).is_err(), "{p}");
        assert!(call(&d, &f, DoorReq::Discard { path: p.into() }).is_err(), "{p}");
    }
    assert!(conn.files.lock().unwrap().len() == 1);
    // another app, and a door nobody opened
    assert!(d.call(&f, "ann", "chat", &append("a.bin", 0, 1, b"a")).unwrap_err().contains("Only the Files app"));
    let shut = HostDoor::new();
    assert!(call(&shut, &f, append("a.bin", 0, 1, b"a")).unwrap_err().contains("No folder"));
    // a connector that cannot save in pieces says so
    struct Old;
    impl DoorConnector for Old {
        fn list(&self, _: &str) -> Result<Vec<DoorEntry>, String> {
            Ok(Vec::new())
        }
        fn read(&self, _: &str, _: usize) -> Result<Vec<u8>, String> {
            Err("x".into())
        }
        fn exists(&self, _: &str) -> Result<bool, String> {
            Ok(false)
        }
        fn write(&self, _: &str, _: &[u8], _: bool) -> Result<(), String> {
            Ok(())
        }
        fn mkdir(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }
    let o = HostDoor::new();
    let c = card_call(o.offer("ann", "L", "F", H2, Arc::new(Old)));
    call(&o, &f, DoorReq::OfferAnswer { call: c, approve: true }).unwrap();
    allow_append(&o, &f, "a.bin", 1);
    assert!(call(&o, &f, append("a.bin", 0, 1, b"a")).unwrap_err().contains("cannot save in pieces"));
}

#[test]
fn discard_throws_the_part_away_and_letting_the_folder_go_forgets_the_yes() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let (d, f) = (open(&conn), MemFiles::default());
    allow_append(&d, &f, "n.bin", 4);
    call(&d, &f, append("n.bin", 0, 4, b"ab")).unwrap();
    call(&d, &f, DoorReq::Discard { path: "n.bin".into() }).unwrap();
    assert!(conn.get("n.bin.part").is_none());
    assert!(matches!(call(&d, &f, append("n.bin", 0, 4, b"ab")).unwrap(), DoorReply::Card { .. }), "a discarded save asks again");
    allow_append(&d, &f, "n.bin", 4);
    call(&d, &f, DoorReq::Revoke).unwrap();
    let c = card_call(d.offer("ann", "Ann's laptop", "Photos", H2, conn.clone()));
    call(&d, &f, DoorReq::OfferAnswer { call: c, approve: true }).unwrap();
    assert!(matches!(call(&d, &f, append("n.bin", 0, 4, b"cd")).unwrap(), DoorReply::Card { .. }), "the yes does not outlive the grant");
}

#[test]
fn a_save_in_pieces_is_audited_once_per_file_by_name_and_size_never_by_content() {
    let conn = MemConn::with(&[("a.txt", "x")]);
    let (d, f) = (open(&conn), MemFiles::default());
    allow_append(&d, &f, "secret-plan.txt", 6);
    call(&d, &f, append("secret-plan.txt", 0, 6, b"TOPSEC")).unwrap();
    call(&d, &f, DoorReq::Finish { path: "secret-plan.txt".into() }).unwrap();
    let a = d.audit_lines().join("\n");
    assert!(a.contains("door.append.asked secret-plan.txt 6 bytes") && a.contains("door.append.yes secret-plan.txt") && a.contains("door.append.done secret-plan.txt 6 bytes"), "{a}");
    assert_eq!(a.matches("door.append.done").count(), 1);
    assert!(!a.contains("TOPSEC") && !a.contains("VE9QU0VD"), "{a}");
}

#[test]
fn the_new_requests_are_plain_json_and_come_back_the_same() {
    for r in [append("a.bin", 4, 9, b"xy"), DoorReq::AppendAnswer { call: "c".into(), approve: true }, DoorReq::Finish { path: "a".into() }, DoorReq::Discard { path: "a".into() }] {
        let t = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<DoorReq>(&t).unwrap(), r);
    }
    assert!(serde_json::to_string(&append("a", 0, 1, b"")).unwrap().contains("\"op\":\"append\""));
}

// ---- F-SDK-9977: the pump, a copy advances without any request from a Files window ----

#[test]
fn the_pump_moves_a_running_copy_on_with_no_request_and_leaves_a_paused_or_let_go_one_alone() {
    let conn = MemConn::with(&[("a.txt", "A"), ("b.txt", "B"), ("c.txt", "C")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let one = yes(&d, &f, ask_in(&d, &f, &["a.txt", "b.txt"], Exists::Fail));
    // nobody asks anything now: only the pump runs (the Uploads folder, then a.txt, then b.txt)
    assert_eq!(d.pump(&f), 1, "one running copy was moved one step");
    assert_eq!(d.pump(&f), 1);
    assert_eq!(f.get("Uploads/a.txt").as_deref(), Some("A"));
    assert_eq!(d.pump(&f), 1);
    assert_eq!(f.get("Uploads/b.txt").as_deref(), Some("B"));
    assert_eq!(state(&d, &f, one), JobState::Done);
    assert_eq!(d.pump(&f), 0, "nothing runs: the pump does nothing and opens nothing");
    // a paused copy stays where it is
    let two = yes(&d, &f, ask_in(&d, &f, &["c.txt"], Exists::Fail));
    call(&d, &f, DoorReq::Pause { job: two }).unwrap();
    assert_eq!(d.pump(&f), 0);
    assert!(f.get("Uploads/c.txt").is_none());
    // resumed, then the folder is let go: the pump moves nothing and the copy is cancelled
    call(&d, &f, DoorReq::Resume { job: two }).unwrap();
    call(&d, &f, DoorReq::Revoke).unwrap();
    assert_eq!(d.pump(&f), 0);
    assert!(f.get("Uploads/c.txt").is_none());
}

#[test]
fn the_pump_writes_the_same_audit_lines_as_a_window_would_and_never_reads_for_a_folder_nobody_copies() {
    let conn = MemConn::with(&[("a.txt", "A")]);
    let d = open(&conn);
    let f = MemFiles::default();
    let reads = conn.calls.load(Ordering::SeqCst);
    assert_eq!(d.pump(&f), 0);
    assert_eq!(conn.calls.load(Ordering::SeqCst), reads, "no copy waits, so the connector is asked nothing");
    yes(&d, &f, ask_in(&d, &f, &["a.txt"], Exists::Fail));
    while d.pump(&f) > 0 {}
    assert!(d.audit_lines().iter().any(|l| l.contains("job.done")), "{:?}", d.audit_lines());
}
