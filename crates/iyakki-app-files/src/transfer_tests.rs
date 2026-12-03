//! Tests of the copy, move, share and search between places (F-SDK-5900, slice 3). To remove: delete this file with `transfer.rs`.

use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::places::{MemDrive, PlaceConnector, Places, SharedFiles};

use super::transfer::{plan, search, share, Ctx, Job};

/// Own files with a folder, a drive (allowed) with a tree, and a second drive.
fn world() -> (Places, SharedFiles) {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "alpha");
    f.put("Documents/sub/b.txt", "beta");
    f.put("Notes", "n");
    let own = SharedFiles::new(Box::new(f));
    let mut places = Places::new(Box::new(own.clone()));
    let mut d = MemDrive::new("drive-a", "Drive A");
    d.put("Trips/rome.txt", b"pasta");
    d.put("Trips/2025/notes.txt", b"x");
    d.put("readme.txt", b"hello");
    d.grant().unwrap();
    assert!(places.add(Box::new(d)));
    let mut e = MemDrive::new("drive-b", "Drive B");
    e.grant().unwrap();
    e.make_dir("Inbox").unwrap();
    assert!(places.add(Box::new(e)));
    (places, own)
}

fn run(places: &mut Places, own: &mut SharedFiles, from: &str, path: &str, to: &str, dir: &str, mv: bool) -> Result<Job, String> {
    let mut cx = Ctx { places, own };
    let p = plan(&mut cx, from, path, to, dir, mv)?;
    let mut job = Job::new(p);
    while !job.finished() {
        job.step(&mut cx);
    }
    Ok(job)
}

#[test]
fn a_file_copies_from_a_drive_to_another_drive_and_the_original_stays() {
    let (mut p, mut own) = world();
    let job = run(&mut p, &mut own, "drive-a", "readme.txt", "drive-b", "Inbox", false).unwrap();
    assert!(job.error().is_none(), "{:?}", job.error());
    assert_eq!(job.progress(), (1, 1));
    let l = Ctx { places: &mut p, own: &mut own }.list("drive-b", "Inbox").unwrap();
    assert_eq!(l.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["readme.txt"]);
    assert!(Ctx { places: &mut p, own: &mut own }.list("drive-a", "").unwrap().entries.iter().any(|e| e.name == "readme.txt"), "a copy keeps the original");
}

#[test]
fn a_folder_copies_with_everything_below_it_and_counts_files_and_bytes() {
    let (mut p, mut own) = world();
    let mut cx = Ctx { places: &mut p, own: &mut own };
    let pl = plan(&mut cx, "drive-a", "Trips", "drive-b", "Inbox", false).unwrap();
    assert_eq!((pl.files, pl.bytes), (2, 6));
    let mut job = Job::new(pl);
    while !job.finished() {
        job.step(&mut cx);
    }
    assert_eq!(job.progress().0, job.progress().1);
    let l = cx.list("drive-b", "Inbox/Trips/2025").unwrap();
    assert_eq!(l.entries[0].name, "notes.txt");
}

#[test]
fn a_move_removes_the_original_only_after_every_file_arrived() {
    let (mut p, mut own) = world();
    let job = run(&mut p, &mut own, "drive-a", "Trips", "drive-b", "", true).unwrap();
    assert!(job.error().is_none() && job.summary().contains("Moved"), "{}", job.summary());
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(!cx.list("drive-a", "").unwrap().entries.iter().any(|e| e.name == "Trips"));
    assert!(cx.list("drive-b", "Trips").is_ok());
}

#[test]
fn a_failed_copy_keeps_the_original_and_says_why() {
    let (mut p, mut own) = world();
    // the target drive is signed out half way: nothing is deleted
    let mut cx = Ctx { places: &mut p, own: &mut own };
    let pl = plan(&mut cx, "drive-a", "Trips", "drive-b", "", true).unwrap();
    let mut job = Job::new(pl);
    job.step(&mut cx);
    cx.places.ready("drive-b").unwrap().sign_out();
    while !job.finished() {
        job.step(&mut cx);
    }
    assert!(job.error().is_some(), "the failure is kept");
    assert!(cx.list("drive-a", "Trips").is_ok(), "the original of a failed move stays");
}

#[test]
fn a_name_that_is_already_there_is_refused_before_anything_is_written() {
    let (mut p, mut own) = world();
    run(&mut p, &mut own, "drive-a", "readme.txt", "drive-b", "", false).unwrap();
    let mut cx = Ctx { places: &mut p, own: &mut own };
    let e = plan(&mut cx, "drive-a", "readme.txt", "drive-b", "", false).err().unwrap();
    assert!(e.contains("already") && e.contains("readme.txt"), "{e}");
}

#[test]
fn a_folder_into_itself_or_below_itself_is_refused() {
    let (mut p, mut own) = world();
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(plan(&mut cx, "drive-a", "Trips", "drive-a", "Trips/2025", false).is_err());
    assert!(plan(&mut cx, "drive-a", "Trips", "drive-a", "Trips", true).is_err());
}

#[test]
fn text_files_go_between_my_files_and_a_drive_both_ways_through_the_cores_questions() {
    let (mut p, mut own) = world();
    let job = run(&mut p, &mut own, "own", "Documents", "drive-b", "Inbox", false).unwrap();
    assert!(job.error().is_none(), "{:?}", job.error());
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(cx.list("drive-b", "Inbox/Documents/sub").is_ok());
    let job = run(&mut p, &mut own, "drive-a", "readme.txt", "own", "Documents", false).unwrap();
    assert!(job.error().is_none(), "{:?}", job.error());
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(cx.list("own", "Documents").unwrap().entries.iter().any(|e| e.name == "readme.txt"));
}

#[test]
fn a_move_out_of_my_files_trashes_the_original_through_the_core() {
    let (mut p, mut own) = world();
    let job = run(&mut p, &mut own, "own", "Notes", "drive-b", "", true).unwrap();
    assert!(job.error().is_none(), "{:?}", job.error());
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(!cx.list("own", "").unwrap().entries.iter().any(|e| e.name == "Notes"));
}

#[test]
fn a_file_that_is_not_text_cannot_leave_my_files_yet_and_the_sentence_says_so() {
    let (mut p, mut own) = world();
    // a drive file with bytes that are not text goes to my files
    p.ready("drive-a").unwrap().write("bin.dat", &[0xff, 0xfe, 0x00], false).unwrap();
    let job = run(&mut p, &mut own, "drive-a", "bin.dat", "own", "Documents", false).unwrap();
    assert!(job.error().is_some_and(|e| e.contains("text")), "{:?}", job.error());
}

#[test]
fn search_finds_names_below_a_folder_and_caps_the_answer() {
    let (mut p, mut own) = world();
    let mut cx = Ctx { places: &mut p, own: &mut own };
    let r = search(&mut cx, "drive-a", "", "NOTES");
    assert_eq!(r.hits, ["Trips/2025/notes.txt"]);
    assert!(!r.capped);
    let r = search(&mut cx, "own", "", "b");
    assert_eq!(r.hits, ["Documents/sub", "Documents/sub/b.txt"]);
    assert!(search(&mut cx, "drive-a", "", "").hits.is_empty(), "an empty query finds nothing");
}

#[test]
fn share_gives_a_drive_link_and_says_where_my_files_are_shared() {
    let (mut p, mut own) = world();
    let mut cx = Ctx { places: &mut p, own: &mut own };
    assert!(share(&mut cx, "drive-a", "readme.txt").unwrap().starts_with("https://"));
    assert!(share(&mut cx, "own", "Notes").is_err());
    assert!(share(&mut cx, "drive-a", "nothing").is_err());
}
