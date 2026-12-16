//! Google Drive, the second round of F-SDK-9950 against the FAKE Google (lane drive2, 2026-12-06), written before the code (docs/development/TDD-RULE.md):
//! F-SDK-9950a rename and move (`files.update` with the name, or with `addParents` and `removeParents`, never the same parent twice; a read-only drive refuses in words) and
//! F-SDK-9950b a read of any size in ranges (`ReadOpen`, `ReadRange`: a `Range` header each, a bounded body each, the md5 of the whole checked at the last range, a resume that hashes
//! the bytes already held). No real Google call, no real key.

use iyakki_core_api::clouddrive::{DriveReply, DriveReq, GOOGLE, MAX_RANGE_BYTES, SWITCH_READONLY};

use crate::gdrive::Poll;
use crate::gdrive_fake_tests::FOLDER;
use crate::gdrive_sa_tests::sa_rig;
use crate::gdrive_tests::{connected, http_get, wait_poll};

fn big_bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 7 + i / 251) % 256) as u8).collect()
}

// ---- F-SDK-9950a: rename and move

#[test]
fn a_rename_in_the_same_folder_changes_only_the_name_and_sends_no_parent_at_all() {
    let r = connected("rename-same");
    r.fake.with(|f| {
        let dir = f.add_file("root", "Docs", FOLDER, b"");
        f.add_file(&dir, "old.txt", "text/plain", b"x");
    });
    let words = r.c.move_to("Docs/old.txt", "Docs/new.txt").unwrap();
    assert!(words.contains("new.txt"), "{words}");
    assert!(r.fake.with(|f| f.find("new.txt").is_some() && f.find("old.txt").is_none()));
    assert!(r.fake.with(|f| f.parent_calls.is_empty()), "a rename adds and removes no parent: {:?}", r.fake.with(|f| f.parent_calls.clone()));
    // a name that is already there is refused and nothing changes
    r.fake.with(|f| {
        let dir = f.find("Docs").unwrap().id.clone();
        f.add_file(&dir, "taken.txt", "text/plain", b"y");
    });
    assert!(r.c.move_to("Docs/new.txt", "Docs/taken.txt").is_err());
    assert!(r.fake.with(|f| f.find("new.txt").is_some()));
}

#[test]
fn a_move_to_another_folder_changes_the_parent_once_and_a_move_with_a_new_name_does_both() {
    let r = connected("move-other");
    let (docs, arch) = r.fake.with(|f| {
        let docs = f.add_file("root", "Docs", FOLDER, b"");
        let arch = f.add_file("root", "Archive", FOLDER, b"");
        f.add_file(&docs, "a.txt", "text/plain", b"x");
        (docs, arch)
    });
    r.c.move_to("Docs/a.txt", "Archive/a.txt").unwrap();
    assert_eq!(r.fake.with(|f| f.parent_calls.clone()), [(arch.clone(), docs.clone())], "one add and one remove");
    assert_eq!(r.fake.with(|f| f.find("a.txt").unwrap().parent.clone()), arch);
    r.c.move_to("Archive/a.txt", "Docs/b.txt").unwrap();
    let f = r.fake.with(|f| f.find("b.txt").cloned()).unwrap();
    assert_eq!(f.parent, docs);
}

#[test]
fn a_drive_connected_read_only_or_a_read_only_service_account_refuses_rename_and_move_in_words() {
    let r = connected("rename-ro");
    r.fake.with(|f| {
        f.add_file("root", "a.txt", "text/plain", b"x");
    });
    r.c.set_switch(SWITCH_READONLY, true).unwrap();
    let (addr, _) = r.c.connect_begin().unwrap();
    let (redirect, _) = r.fake.consent(&addr);
    http_get(&redirect);
    assert!(matches!(wait_poll(&r.c), Poll::Done(_)));
    let e = r.c.move_to("a.txt", "b.txt").unwrap_err();
    assert!(e.contains("read only") && !e.contains('{'), "{e}");
    assert!(r.fake.with(|f| f.find("a.txt").is_some()), "nothing changed at Google");
    let s = sa_rig("rename-sa", "work");
    s.fake.with(|f| {
        f.add_file("sharedWithMe", "Plans", FOLDER, b"");
    });
    let e = s.c.move_to("Plans/a", "Plans/b").unwrap_err();
    assert!(e.contains("read only"), "{e}");
}

// ---- F-SDK-9950b: a read in ranges

fn open(r: &crate::gdrive_tests::Rig, path: &str, resume: u64) -> (String, u64, Option<String>) {
    let o = r.c.read_open(path, resume).unwrap();
    (o.session, o.size, o.md5)
}

#[test]
fn a_big_file_is_read_in_ranges_each_with_a_bounded_body_and_the_whole_equals_the_original() {
    let r = connected("range-big");
    let data = big_bytes(9 * (1 << 20) + 12_345);
    r.fake.with(|f| {
        f.add_file("root", "big.bin", "application/octet-stream", &data);
    });
    assert!(r.c.read("big.bin", 8 << 20).unwrap_err().contains("bigger than a read here allows"), "the one-piece read keeps its limit");
    let (s, size, md5) = open(&r, "big.bin", 0);
    assert_eq!(size, data.len() as u64);
    assert!(md5.is_some());
    let mut got = Vec::new();
    let mut off = 0u64;
    while off < size {
        let piece = r.c.read_range(&s, off, MAX_RANGE_BYTES).unwrap();
        assert!(!piece.is_empty() && piece.len() <= MAX_RANGE_BYTES);
        off += piece.len() as u64;
        got.extend_from_slice(&piece);
    }
    assert!(got == data, "the bytes arrive intact");
    assert!(r.fake.with(|f| f.widest_body) <= MAX_RANGE_BYTES, "no answer was bigger than one range");
    let ranges = r.fake.with(|f| f.ranges.clone());
    assert_eq!(ranges.len(), 3, "{ranges:?}");
    assert!(ranges.windows(2).all(|w| w[1].0 == w[0].1 + 1), "the ranges follow each other: {ranges:?}");
    assert!(r.c.read_range(&s, off, 1).is_err(), "the session ended with the last range");
}

#[test]
fn a_range_out_of_order_is_refused_with_the_right_offset_and_a_session_that_is_not_there_says_so() {
    let r = connected("range-order");
    r.fake.with(|f| {
        f.add_file("root", "f.bin", "application/octet-stream", &big_bytes(3000));
    });
    let (s, _, _) = open(&r, "f.bin", 0);
    let e = r.c.read_range(&s, 1000, 100).unwrap_err();
    assert!(e.contains("continues from byte 0"), "{e}");
    assert_eq!(r.c.read_range(&s, 0, 100).unwrap().len(), 100);
    assert!(r.c.read_range("nope", 0, 10).unwrap_err().contains("not"), "a session that is not there");
}

#[test]
fn a_wrong_md5_is_refused_at_the_last_range_in_words() {
    let r = connected("range-md5");
    r.fake.with(|f| {
        f.add_file("root", "f.bin", "application/octet-stream", &big_bytes(5000));
        f.corrupt_md5 = true;
    });
    let (s, size, _) = open(&r, "f.bin", 0);
    assert!(r.c.read_range(&s, 0, 2000).is_ok());
    let e = r.c.read_range(&s, 2000, (size - 2000) as usize).unwrap_err();
    assert!(e.contains("did not arrive intact") && e.contains("checksum"), "{e}");
}

#[test]
fn a_resumed_read_hashes_the_bytes_already_held_so_the_whole_is_still_checked() {
    let r = connected("range-resume");
    let data = big_bytes(6 << 20);
    r.fake.with(|f| {
        f.add_file("root", "f.bin", "application/octet-stream", &data);
    });
    let held = 5 << 20;
    let (s, size, _) = open(&r, "f.bin", held);
    assert!(r.fake.with(|f| f.widest_body) <= MAX_RANGE_BYTES, "the held part is hashed in pieces too");
    let tail = r.c.read_range(&s, held, (size - held) as usize).unwrap();
    assert_eq!(tail, data[held as usize..]);
    // a resume past the end is refused
    assert!(r.c.read_open("f.bin", size + 1).is_err());
}

#[test]
fn a_folder_and_a_google_document_are_not_read_in_ranges_and_an_empty_file_has_nothing_to_read() {
    let r = connected("range-kinds");
    r.fake.with(|f| {
        f.add_file("root", "Dir", FOLDER, b"");
        f.add_file("root", "Doc", crate::gdrive_fake_tests::DOC, b"d");
        f.add_file("root", "empty.bin", "application/octet-stream", b"");
    });
    assert!(r.c.read_open("Dir", 0).unwrap_err().contains("folder"));
    assert!(r.c.read_open("Doc.docx", 0).unwrap_err().contains("Google document"));
    let o = r.c.read_open("empty.bin", 0).unwrap();
    assert_eq!(o.size, 0);
}

// ---- the door: audit and the same request types

#[test]
fn the_door_audits_a_rename_a_move_and_a_ranged_read_by_names_and_never_a_token() {
    let (s, d) = crate::gdrive_door_tests::svc_for_drive2("audit2");
    let _ = d;
    let fake = crate::gdrive_fake_tests::FakeGoogle::start();
    let door = crate::gdrive_door_tests::door_for_drive2(&s, &fake);
    crate::gdrive_door_tests::connect_for_drive2(&s, &door, &fake);
    let call = |q: DriveReq| door.call("pat", "files", &q);
    fake.with(|f| {
        f.add_file("root", "Archive", FOLDER, b"");
        f.add_file("root", "a.txt", "text/plain", b"hi");
        f.add_file("root", "big.bin", "application/octet-stream", &big_bytes(300_000));
    });
    call(DriveReq::Move { provider: GOOGLE.into(), from: "a.txt".into(), to: "b.txt".into() }).unwrap();
    call(DriveReq::Move { provider: GOOGLE.into(), from: "b.txt".into(), to: "Archive/b.txt".into() }).unwrap();
    let DriveReply::ReadInfo { session, size, .. } = call(DriveReq::ReadOpen { provider: GOOGLE.into(), path: "big.bin".into(), resume_at: 0 }).unwrap() else { panic!() };
    let DriveReply::Data { b64, .. } = call(DriveReq::ReadRange { provider: GOOGLE.into(), session: session.clone(), offset: 0, len: 200_000 }).unwrap() else { panic!() };
    assert_eq!(iyakki_core_api::clouddrive::b64_decode(&b64).unwrap().len(), 200_000);
    call(DriveReq::ReadRange { provider: GOOGLE.into(), session, offset: 200_000, len: (size - 200_000) as usize }).unwrap();
    let log = door.audit_lines().join("\n");
    assert!(log.contains("rename a.txt to b.txt") && log.contains("move b.txt to Archive/b.txt") && log.contains("read big.bin 300000 bytes in ranges"), "{log}");
    for needle in ["at-1", "rt-1", crate::gdrive_fake_tests::CLIENT_SECRET, "127.0.0.1", "Bearer"] {
        assert!(!log.contains(needle), "{needle} in the audit:\n{log}");
    }
    // a read range that is too big is refused before anything goes out
    let n = fake.with(|f| f.log.len());
    assert!(call(DriveReq::ReadRange { provider: GOOGLE.into(), session: "x".into(), offset: 0, len: MAX_RANGE_BYTES + 1 }).is_err());
    assert_eq!(fake.with(|f| f.log.len()), n);
}

/// F-SDK-9950 through the REAL door (real services, the person's real vault, the real HTTP client over a socket on this computer to the made-up Google): a file
/// whose checksum Google reports differently is refused in words at the last range, the earlier ranges are handed over, and the audit and the data folder
/// hold no token.
#[test]
fn a_wrong_md5_is_refused_at_the_last_range_through_the_real_door_and_no_token_is_left_in_the_audit() {
    let (s, _d) = crate::gdrive_door_tests::svc_for_drive2("md5-door");
    let fake = crate::gdrive_fake_tests::FakeGoogle::start();
    let door = crate::gdrive_door_tests::door_for_drive2(&s, &fake);
    crate::gdrive_door_tests::connect_for_drive2(&s, &door, &fake);
    let call = |q: DriveReq| door.call("pat", "files", &q);
    fake.with(|f| {
        f.add_file("root", "f.bin", "application/octet-stream", &big_bytes(5000));
        f.corrupt_md5 = true;
    });
    let DriveReply::ReadInfo { session, size, .. } = call(DriveReq::ReadOpen { provider: GOOGLE.into(), path: "f.bin".into(), resume_at: 0 }).unwrap() else { panic!() };
    assert!(call(DriveReq::ReadRange { provider: GOOGLE.into(), session: session.clone(), offset: 0, len: 2000 }).is_ok());
    let e = call(DriveReq::ReadRange { provider: GOOGLE.into(), session, offset: 2000, len: (size - 2000) as usize }).unwrap_err();
    assert!(e.contains("did not arrive intact") && e.contains("checksum"), "{e}");
    let log = door.audit_lines().join("\n");
    for needle in ["at-1", "rt-1", crate::gdrive_fake_tests::CLIENT_SECRET, "Bearer"] {
        assert!(!log.contains(needle) && !e.contains(needle), "{needle} leaked:\n{log}\n{e}");
    }
}
