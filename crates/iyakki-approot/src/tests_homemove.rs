//! F-SDK-9940, written before the code (TDD-RULE.md): the default folders of the apps and the move of `Recordings` into `Audio` with a snapshot. To remove: delete this file, its
//! `mod` line, `homemove.rs` and the `StandardUse` part of `homedirs.rs`.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn home(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-approot-hm-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

#[test]
fn every_default_folder_of_an_app_is_a_standard_folder_and_recording_goes_to_audio() {
    use StandardUse::*;
    for u in [MediaVideo, MediaMusic, CameraPhoto, CameraClip, BrowserDownload, Recording, LabPicture, LabVideo] {
        assert!(standard_folders_in_order().contains(&default_folder_of(u)), "{u:?}");
    }
    assert_eq!(default_folder_of(Recording), "Audio");
    assert_eq!(default_folder_of(CameraPhoto), "Pictures");
    assert_eq!(default_folder_of(CameraClip), "Videos");
    assert_eq!(default_folder_of(MediaVideo), "Videos");
    assert_eq!(default_folder_of(MediaMusic), "Audio");
    assert_eq!(default_folder_of(BrowserDownload), "Downloads");
    assert_eq!((default_folder_of(LabPicture), default_folder_of(LabVideo)), ("Pictures", "Videos"));
}

#[test]
fn old_recordings_move_into_audio_after_a_snapshot_and_a_rollback_puts_every_file_back() {
    let h = home("move");
    put(&h.join("Recordings/a.wav"), b"aaaa");
    put(&h.join("Recordings/sub/b.wav"), b"bb");
    put(&h.join("Audio/music.mp3"), b"keep");
    assert_eq!(old_home_folders(&h), vec![("Recordings", "Audio", 6)]);
    let m = move_home_folder(&h, "Recordings").unwrap();
    assert_eq!((m.files, m.bytes), (2, 6));
    assert_eq!(std::fs::read(h.join("Audio/a.wav")).unwrap(), b"aaaa");
    assert_eq!(std::fs::read(h.join("Audio/sub/b.wav")).unwrap(), b"bb");
    assert_eq!(std::fs::read(h.join("Audio/music.mp3")).unwrap(), b"keep", "what was in Audio stays");
    assert!(!h.join("Recordings").exists(), "the empty old folder goes");
    assert!(home_move_exists(&h, "Recordings"));
    assert!(move_home_folder(&h, "Recordings").is_err(), "a second move waits for the first to be answered");
    rollback_home_move(&h, "Recordings").unwrap();
    assert_eq!(std::fs::read(h.join("Recordings/a.wav")).unwrap(), b"aaaa");
    assert_eq!(std::fs::read(h.join("Recordings/sub/b.wav")).unwrap(), b"bb");
    assert!(!h.join("Audio/a.wav").exists() && h.join("Audio/music.mp3").exists());
    assert!(!home_move_exists(&h, "Recordings"));
    assert!(old_home_folders(&h).len() == 1, "listed again after the rollback");
}

#[test]
fn a_confirmed_move_drops_its_snapshot_and_a_name_clash_or_a_link_changes_nothing() {
    let h = home("confirm");
    put(&h.join("Recordings/a.wav"), b"new");
    move_home_folder(&h, "Recordings").unwrap();
    confirm_home_move(&h, "Recordings").unwrap();
    assert!(!home_move_exists(&h, "Recordings") && rollback_home_move(&h, "Recordings").is_err());
    assert_eq!(std::fs::read(h.join("Audio/a.wav")).unwrap(), b"new");
    // a clash stops the move with nothing changed and no snapshot left
    put(&h.join("Recordings/a.wav"), b"other");
    let e = move_home_folder(&h, "Recordings").unwrap_err().to_string();
    assert!(e.contains("already"), "{e}");
    assert_eq!(std::fs::read(h.join("Recordings/a.wav")).unwrap(), b"other");
    assert_eq!(std::fs::read(h.join("Audio/a.wav")).unwrap(), b"new");
    assert!(!home_move_exists(&h, "Recordings"));
    // a link is never followed or moved
    std::fs::remove_file(h.join("Recordings/a.wav")).unwrap();
    let outside = home("outside");
    put(&outside.join("secret.txt"), b"s");
    std::os::unix::fs::symlink(outside.join("secret.txt"), h.join("Recordings/link.wav")).unwrap();
    let m = move_home_folder(&h, "Recordings").unwrap();
    assert_eq!(m.files, 0);
    assert!(!h.join("Audio/link.wav").exists());
    assert!(outside.join("secret.txt").exists());
}

#[test]
fn only_the_listed_old_folders_move_and_a_missing_one_is_refused() {
    let h = home("names");
    for bad in ["Documents", "../x", "", "recordings"] {
        assert!(move_home_folder(&h, bad).is_err(), "{bad:?}");
    }
    assert!(move_home_folder(&h, "Recordings").is_err(), "no old folder");
    assert!(old_home_folders(&h).is_empty());
}

#[test]
fn the_sign_in_move_takes_the_old_folders_with_files_once_and_leaves_the_snapshot_for_the_person() {
    let h = home("auto");
    assert!(move_old_home_folders(&h).is_empty(), "nothing old, nothing done");
    put(&h.join("Recordings/a.wav"), b"aa");
    let done = move_old_home_folders(&h);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0, "Recordings");
    assert_eq!(done[0].1.as_ref().unwrap().files, 1);
    assert!(home_move_exists(&h, "Recordings"), "the snapshot waits for the person");
    assert!(move_old_home_folders(&h).is_empty(), "the next sign-in does nothing");
    // new recordings written into the old place after the move are moved at the next sign-in, after the first answer
    confirm_home_move(&h, "Recordings").unwrap();
    put(&h.join("Recordings/b.wav"), b"bb");
    assert!(move_old_home_folders(&h)[0].1.is_ok());
    assert_eq!(std::fs::read(h.join("Audio/b.wav")).unwrap(), b"bb");
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-9989: single files and the run by itself

fn data_with_old_files(tag: &str) -> PathBuf {
    let d = home(tag);
    put(&d.join("calendar/ann.json"), b"events");
    put(&d.join("radio-ann.json"), b"stations");
    put(&d.join("firewall.json"), b"machine");
    d
}

#[test]
fn an_old_single_file_moves_into_the_apps_folder_after_a_snapshot_and_rolls_back() {
    let (h, d) = (home("sf-h"), data_with_old_files("sf-d"));
    let r = Roots::new(&h);
    let m = r.migrate("radio", &d.join("radio-ann.json"), "settings").unwrap();
    assert_eq!((m.files, m.bytes), (1, 8));
    assert!(!d.join("radio-ann.json").exists());
    assert_eq!(r.root_of("radio").unwrap().read("/settings/radio-ann.json").unwrap(), b"stations");
    assert!(r.snapshot_exists("radio"));
    r.rollback("radio").unwrap();
    assert_eq!(std::fs::read(d.join("radio-ann.json")).unwrap(), b"stations", "the file is back where it was");
    assert!(r.root_of("radio").unwrap().read("/settings/radio-ann.json").is_err());
    // a file that is a link is refused, never followed
    std::os::unix::fs::symlink(d.join("firewall.json"), d.join("radio-link.json")).unwrap();
    assert!(r.migrate("radio", &d.join("radio-link.json"), "settings").is_err());
    assert!(d.join("firewall.json").exists());
}

#[test]
fn the_run_by_itself_moves_only_the_ready_apps_one_place_each_keeps_the_snapshot_and_never_a_machine_file() {
    let (h, d) = (home("auto-h"), data_with_old_files("auto-d"));
    let r = Roots::new(&h);
    let table = legacy_places(&d, &h, "ann");
    // an app that is not ready is never touched, and neither is a machine file even when its app is named
    let none = r.migrate_ready(&table, &[]);
    assert!(none.is_empty());
    assert!(d.join("radio-ann.json").exists() && d.join("calendar/ann.json").exists());
    let done = r.migrate_ready(&table, &["radio", "calendar", "firewall"]);
    let names: Vec<_> = done.iter().map(|(a, _)| *a).collect();
    assert_eq!(names, ["radio", "calendar"], "table order, the machine file left out: {done:?}");
    assert!(done.iter().all(|(_, m)| m.is_ok()));
    assert!(d.join("firewall.json").exists());
    assert!(r.snapshot_exists("radio") && r.snapshot_exists("calendar"), "the snapshots wait for the person");
    // a second run changes nothing while the answers are open; after a confirm the next place would follow
    assert!(r.migrate_ready(&table, &["radio", "calendar"]).is_empty());
    r.confirm("radio").unwrap();
    assert!(r.migrate_ready(&table, &["radio"]).is_empty(), "nothing is left in an old place of radio");
    r.rollback("calendar").unwrap();
    assert!(d.join("calendar/ann.json").exists());
}

/// F-SDK-9574 (test first): Media, the browser downloads and LAB take their folder from `default_folder_of`, so the code of those places names no standard folder by hand. Each file is read up to its first column-0
/// `#[cfg(test)]`, comment lines are skipped, and a quoted folder name there fails the test (name the folder by the core's answer instead).
#[test]
fn media_browser_downloads_and_lab_name_no_standard_folder_by_hand() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let places: [(&str, &[&str]); 5] = [
        ("iyakki-shared/src/media.rs", &["/Music\"", "/Videos\""]),
        ("iyakki-chatrun/src/apps/browser_downloads.rs", &["/Downloads\"", "\"Downloads\""]),
        ("iyakki-remote/src/frameenv.rs", &["\"Downloads\""]),
        ("iyakki-tile-lab/src/app.rs", &["\"Pictures\"", "\"Videos\""]),
        ("iyakki-apps/src/apps/lab_sdk.rs", &["\"Pictures\"", "\"Videos\""]),
    ];
    for (file, words) in places {
        let text = std::fs::read_to_string(crates.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let code = text.split("\n#[cfg(test)]").next().unwrap();
        for (n, line) in code.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for w in words {
                assert!(!line.contains(w), "{file}:{}: names a standard folder by hand ({w}); use default_folder_of: {line}", n + 1);
            }
        }
    }
}
