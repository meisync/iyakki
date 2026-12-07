//! Google Drive, two more pieces against the FAKE Google (lane plan-b, 2026-12-06), written before the code (docs/development/TDD-RULE.md):
//! F-SDK-9978 shared drives for a service account (`supportsAllDrives` on every files call, the drives listed at the top) and
//! F-SDK-9950 the md5 check of a resumable upload and the sign-in again after the read-only switch changes. No real Google call, no real key.

use iyakki_core_api::clouddrive::{SWITCH_FULL, SWITCH_READONLY};

use crate::gdrive::Poll;
use crate::gdrive_fake_tests::FOLDER;
use crate::gdrive_sa::{self};
use crate::gdrive_sa_tests::{sa_rig, SaRig};
use crate::gdrive_tests::{connected, http_get, wait_poll};

fn names(r: &SaRig, dir: &str) -> Vec<String> {
    r.c.list(dir).unwrap().0.into_iter().map(|e| e.name).collect()
}

/// An account that was shared a folder and is a member of one shared drive that holds a folder and a file.
fn with_drive(tag: &str) -> SaRig {
    let r = sa_rig(tag, "work");
    r.fake.with(|f| {
        f.shared_drives = vec![("drv1".into(), "Team".into())];
        f.all_drives_required = true;
        f.add_file("sharedWithMe", "Plans", FOLDER, b"");
        f.add_file("drv1", "plan.txt", "text/plain", b"the plan");
        f.add_file("drv1", "Sub", FOLDER, b"");
    });
    r
}

#[test]
fn the_shared_drives_the_account_belongs_to_are_listed_at_the_top_beside_what_was_shared_and_open_like_folders() {
    let r = with_drive("drives-top");
    assert_eq!(names(&r, ""), ["Plans", "Team"]);
    assert!(r.c.list("").unwrap().0.iter().all(|e| e.is_dir), "a drive is shown as a folder");
    assert_eq!(names(&r, "Team"), ["Sub", "plan.txt"]);
    let (bytes, _) = r.c.read("Team/plan.txt", 1 << 20).unwrap();
    assert_eq!(bytes, b"the plan");
    assert!(r.c.status().note.is_empty(), "a drive is something shared: {}", r.c.status().note);
}

#[test]
fn every_files_call_of_a_service_account_says_supports_all_drives_and_a_personal_grant_does_not() {
    let r = with_drive("drives-flag");
    r.c.set_switch(SWITCH_FULL, true).unwrap();
    r.c.list("Team").unwrap();
    r.c.read("Team/plan.txt", 1 << 20).unwrap();
    r.c.write("Team/new.txt", b"n", false).unwrap();
    r.c.make_dir("Team/Made").unwrap();
    r.c.move_to("Team/new.txt", "Team/Sub/new.txt").unwrap();
    r.c.copy("Team/plan.txt", "Team/copy.txt").unwrap();
    r.c.delete("Team/copy.txt").unwrap();
    let s = r.c.upload_begin("Team/big.bin", 5, false).unwrap();
    r.c.upload_chunk(&s, 0, b"12345").unwrap();
    r.c.upload_finish(&s).unwrap();
    assert!(r.fake.with(|f| f.unflagged.is_empty()), "calls without the flag: {:?}", r.fake.with(|f| f.unflagged.clone()));
    assert!(r.fake.with(|f| f.flagged) >= 10);
    // the sign-in way is the account's own drive and keeps its calls exactly as they were
    let p = connected("drives-personal");
    p.c.list("").unwrap();
    assert_eq!(p.fake.with(|f| f.flagged), 0, "{:?}", p.fake.with(|f| f.unflagged.clone()));
}

#[test]
fn a_drive_is_a_place_to_write_in_but_nothing_is_made_beside_the_drives_at_the_top() {
    let r = with_drive("drives-write");
    r.c.set_switch(SWITCH_FULL, true).unwrap();
    r.c.write("Team/in-the-drive.txt", b"x", false).unwrap();
    assert!(r.fake.with(|f| f.files.iter().any(|x| x.name == "in-the-drive.txt" && x.parent == "drv1")));
    for e in [r.c.write("top.txt", b"x", false).unwrap_err(), r.c.make_dir("Top").unwrap_err()] {
        assert!(e.contains("Open a shared folder first"), "{e}");
    }
}

#[test]
fn an_account_with_only_a_shared_drive_is_not_an_empty_top_and_one_with_nothing_still_says_what_to_do_in_both_ways() {
    let r = sa_rig("drives-only", "work");
    r.fake.with(|f| f.shared_drives = vec![("drv1".into(), "Team".into())]);
    assert_eq!(names(&r, ""), ["Team"]);
    let r = sa_rig("drives-none", "work");
    let e = r.c.list("").unwrap_err();
    assert_eq!(e, gdrive_sa::NOT_SHARED);
    assert!(e.contains("Share") && e.contains("email") && e.contains("shared drive"), "{e}");
}

// ---- F-SDK-9950

#[test]
fn a_resumable_upload_is_checked_against_the_md5_google_reports_also_after_a_resume() {
    let r = connected("md5-resumable");
    let data: Vec<u8> = (0..(900 * 1024)).map(|i| (i % 249) as u8).collect();
    let s = r.c.upload_begin("sum.bin", data.len() as u64, false).unwrap();
    r.fake.with(|f| f.fail_put_with_503 = 1);
    let mut off = 0u64;
    for piece in data.chunks(300_000) {
        off = r.c.upload_chunk(&s, off, piece).unwrap();
    }
    r.c.upload_finish(&s).unwrap();
    assert_eq!(r.fake.with(|f| f.find("sum.bin").unwrap().bytes.clone()), data, "the intact upload passes the check");
}

#[test]
fn a_resumable_upload_whose_md5_differs_is_refused_in_words_and_nothing_is_deleted() {
    let r = connected("md5-bad");
    let data = vec![7u8; 600 * 1024];
    let s = r.c.upload_begin("bad.bin", data.len() as u64, false).unwrap();
    r.fake.with(|f| f.corrupt_md5 = true);
    let mut off = 0u64;
    let mut said = String::new();
    for piece in data.chunks(256 * 1024) {
        match r.c.upload_chunk(&s, off, piece) {
            Ok(n) => off = n,
            Err(e) => {
                said = e;
                break;
            }
        }
    }
    if said.is_empty() {
        said = r.c.upload_finish(&s).unwrap_err();
    }
    assert!(said.contains("checksum") && said.contains("did not arrive intact") && !said.contains('{'), "{said}");
    assert!(r.fake.with(|f| f.files.iter().filter(|x| x.name == "bad.bin").all(|x| !x.trashed)), "the file at Google is left as it is for the person to look at");
}

#[test]
fn changing_the_read_only_switch_of_a_connected_drive_says_to_sign_in_again_and_the_sign_in_replaces_the_grant() {
    let r = connected("resign");
    assert!(r.c.status().note.is_empty());
    let words = r.c.set_switch(SWITCH_READONLY, true).unwrap();
    assert!(words.contains("sign in again"), "{words}");
    let st = r.c.status();
    assert!(st.connected && st.note.contains("sign in again") && st.note.contains("read-only"), "{}", st.note);
    // the old grant still works until the new one is made
    r.c.write("still.txt", b"x", false).unwrap();
    // Connect is allowed on a connected drive while the switch and the grant differ
    let (addr, card) = r.c.connect_begin().unwrap();
    assert!(card.contains("read") && card.contains("cannot change"), "{card}");
    let (redirect, _) = r.fake.consent(&addr);
    http_get(&redirect);
    assert!(matches!(wait_poll(&r.c), Poll::Done(_)));
    assert_eq!(r.fake.with(|f| f.scope_seen.last().cloned()), Some("https://www.googleapis.com/auth/drive.readonly".to_string()));
    assert_eq!(r.fake.with(|f| f.revoked.clone()), ["rt-1"], "the grant of the old access is revoked once the new one is in");
    let st = r.c.status();
    assert!(st.note.is_empty() && st.scope_words.contains("read"), "{} / {}", st.note, st.scope_words);
    assert!(r.c.write("now.txt", b"x", false).unwrap_err().contains("read only"));
    // a switch set to what it already is says nothing, and a connected drive that matches still refuses Connect
    assert!(!r.c.set_switch(SWITCH_READONLY, true).unwrap().contains("sign in again"));
    assert!(r.c.connect_begin().unwrap_err().contains("already connected"));
}

#[test]
fn a_change_of_the_switch_back_before_signing_in_again_asks_for_nothing() {
    let r = connected("resign-back");
    r.c.set_switch(SWITCH_READONLY, true).unwrap();
    r.c.set_switch(SWITCH_READONLY, false).unwrap();
    assert!(r.c.status().note.is_empty(), "{}", r.c.status().note);
    assert!(r.c.connect_begin().unwrap_err().contains("already connected"));
}
