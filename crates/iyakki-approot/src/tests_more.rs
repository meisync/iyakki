//! F-APPFS-03, 04 and 05, written before the code (TDD-RULE.md): quotas and the gathered views, the migration with a snapshot and its rollback, the person's
//! standard home folders. To remove: delete this file, the `mod tests_more;` line, `quota.rs`, `migrate.rs` and `homedirs.rs`.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn home(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-approot-more-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ------------------------------------------------------------------------------------------------------------ F-APPFS-03: quotas and views

#[test]
fn a_size_limit_per_app_and_per_folder_refuses_the_write_that_would_pass_it_and_a_rewrite_counts_the_old_size_out() {
    let h = home("quota");
    let r = Roots::new(&h);
    let root = r.ensure("notes").unwrap();
    r.set_quota("notes", &Quota { total: Some(100), folders: vec![("photo".into(), 40)] }).unwrap();
    assert_eq!(r.quota("notes").unwrap().total, Some(100));
    // a folder limit of its own: 41 bytes pass the folder limit of 40 although the total of 100 is not reached
    assert!(matches!(root.write("photo/p.jpg", &[1u8; 41]), Err(RootError::OverQuota(_))), "the folder limit");
    root.write("document/a.txt", &[1u8; 60]).unwrap();
    // 60 + 50 would pass the total of 100
    assert!(matches!(root.write("document/b.txt", &[1u8; 50]), Err(RootError::OverQuota(_))), "the app total");
    assert!(!root.dir().join("document/b.txt").exists(), "nothing was written");
    root.write("photo/p.jpg", &[1u8; 40]).unwrap();
    // writing the same file again counts the old size out: 65 would make 105, 55 makes 95
    assert!(matches!(root.write("document/a.txt", &[2u8; 65]), Err(RootError::OverQuota(_))));
    root.write("document/a.txt", &[2u8; 55]).unwrap();
    assert_eq!(r.usage("notes").unwrap().total(), 95, "55 + 40");
    // the quota file is not inside the root: the app cannot see or change its own limit
    assert!(root.resolve("/.quota").map(|p| !p.exists()).unwrap_or(true));
    assert!(!root.dir().join(".quota").exists());
    // no quota set: no limit; a bad quota is refused
    r.ensure("free").unwrap().write("document/big.bin", &vec![0u8; 5000]).unwrap();
    assert_eq!(r.set_quota("../x", &Quota::default()).err(), Some(RootError::BadId));
    assert_eq!(r.set_quota("nobody", &Quota { total: Some(1), folders: vec![] }).err(), Some(RootError::NoRoot));
    assert!(r.set_quota("notes", &Quota { total: Some(1), folders: vec![("../x".into(), 1)] }).is_err(), "a folder that is not a standard one");
}

#[test]
fn the_usage_page_lists_every_app_biggest_first_with_its_limit() {
    let h = home("report");
    let r = Roots::new(&h);
    r.ensure("small").unwrap().write("document/a", &[0u8; 10]).unwrap();
    r.ensure("big").unwrap().write("photo/a", &[0u8; 500]).unwrap();
    r.set_quota("big", &Quota { total: Some(1000), folders: vec![] }).unwrap();
    let rep = r.report();
    assert_eq!(rep.iter().map(|x| x.app.as_str()).collect::<Vec<_>>(), ["big", "small"]);
    assert_eq!((rep[0].used, rep[0].limit), (500, Some(1000)));
    assert_eq!((rep[1].used, rep[1].limit), (10, None));
}

#[test]
fn pictures_videos_audio_and_documents_are_gathered_across_apps_by_the_apps_own_paths() {
    let h = home("gather");
    let r = Roots::new(&h);
    r.ensure("camera").unwrap().write("photo/2026/a.jpg", b"jpg").unwrap();
    r.ensure("notes").unwrap().write("photo/b.png", b"png").unwrap();
    r.ensure("notes").unwrap().write("document/n.txt", b"text").unwrap();
    r.ensure("player").unwrap().write("audio/s.wav", b"wav").unwrap();
    let pics = r.gather(View::Pictures);
    assert_eq!(pics.iter().map(|g| (g.app.as_str(), g.path.as_str(), g.size)).collect::<Vec<_>>(), [("camera", "photo/2026/a.jpg", 3), ("notes", "photo/b.png", 3)]);
    assert_eq!(r.gather(View::Documents).len(), 1);
    assert_eq!(r.gather(View::Audio)[0].app, "player");
    assert!(r.gather(View::Videos).is_empty());
    // no real path is given, and a link that points out of a root is not followed
    std::os::unix::fs::symlink("/etc/hostname", r.root_of("notes").unwrap().dir().join("photo/link.png")).unwrap();
    assert!(r.gather(View::Pictures).iter().all(|g| !g.path.contains("link.png") && !g.path.starts_with('/')));
    // a kept (removed) app's data is not in the views
    r.remove("camera", &RemoveData::Keep).unwrap();
    assert_eq!(r.gather(View::Pictures).len(), 1);
}

// ------------------------------------------------------------------------------------------------------------ F-APPFS-04: migration

#[test]
fn old_app_data_is_moved_into_the_root_after_a_snapshot_and_rolled_back_in_full() {
    let h = home("migrate");
    let r = Roots::new(&h);
    let old = h.join("old-notes");
    std::fs::create_dir_all(old.join("sub")).unwrap();
    std::fs::write(old.join("a.txt"), b"alpha").unwrap();
    std::fs::write(old.join("sub/b.txt"), b"beta").unwrap();
    let rep = r.migrate("notes", &old, "document").unwrap();
    assert_eq!((rep.files, rep.bytes), (2, 9));
    let root = r.root_of("notes").unwrap();
    assert_eq!(root.read("document/a.txt").unwrap(), b"alpha");
    assert_eq!(root.read("document/sub/b.txt").unwrap(), b"beta");
    assert!(!old.join("a.txt").exists(), "moved, not copied twice");
    assert!(r.snapshot_exists("notes"), "the snapshot is kept until the person says it is fine");
    // rollback: the old place is as it was, the root has none of the moved files, the snapshot goes
    r.rollback("notes").unwrap();
    assert_eq!(std::fs::read(old.join("a.txt")).unwrap(), b"alpha");
    assert_eq!(std::fs::read(old.join("sub/b.txt")).unwrap(), b"beta");
    assert!(root.read("document/a.txt").is_err());
    assert!(!r.snapshot_exists("notes"));
    assert_eq!(r.rollback("notes").err(), Some(RootError::NoRoot), "nothing to roll back twice");
}

#[test]
fn a_migration_that_cannot_finish_leaves_the_old_data_where_it_was_and_links_are_never_followed() {
    let h = home("migrate-fail");
    let r = Roots::new(&h);
    let old = h.join("old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("a.txt"), b"alpha").unwrap();
    std::os::unix::fs::symlink("/etc/hostname", old.join("link")).unwrap();
    // a quota too small: the move stops and the old data is untouched
    r.ensure("notes").unwrap();
    r.set_quota("notes", &Quota { total: Some(2), folders: vec![] }).unwrap();
    assert!(r.migrate("notes", &old, "document").is_err());
    assert_eq!(std::fs::read(old.join("a.txt")).unwrap(), b"alpha");
    assert!(r.root_of("notes").unwrap().read("document/a.txt").is_err());
    // not a standard folder, a bad app, a source that is not a folder
    r.set_quota("notes", &Quota::default()).unwrap();
    assert!(r.migrate("notes", &old, "../x").is_err());
    assert_eq!(r.migrate("../x", &old, "document").err(), Some(RootError::BadId));
    assert!(r.migrate("notes", &h.join("nope"), "document").is_err());
    // a link in the old data is left in place and not copied (what it points at is not read)
    r.migrate("notes", &old, "document").unwrap();
    assert!(r.snapshot_exists("notes"));
    assert!(r.migrate("notes", &old, "document").is_err(), "an unconfirmed snapshot is not overwritten by a second migration");
    r.confirm("notes").unwrap();
    assert!(!r.snapshot_exists("notes") && r.rollback("notes").is_err(), "once confirmed it cannot be rolled back");
    assert!(r.root_of("notes").unwrap().read("document/link").is_err());
    assert!(std::fs::symlink_metadata(old.join("link")).is_ok(), "the link stays where it was");
}

#[test]
fn the_apps_that_keep_data_elsewhere_are_listed_with_what_they_hold() {
    let h = home("elsewhere");
    let r = Roots::new(&h);
    let a = h.join("legacy-a");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::write(a.join("x"), [0u8; 7]).unwrap();
    let table = [Legacy { app: "alpha", folder: "document", path: a.clone(), need: "the app writes there itself" }, Legacy { app: "beta", folder: "photo", path: h.join("missing"), need: "none" }];
    let found = r.elsewhere(&table);
    assert_eq!(found.len(), 1, "only an app that has data there is listed");
    assert_eq!((found[0].app, found[0].bytes, found[0].need), ("alpha", 7, "the app writes there itself"));
}

// ------------------------------------------------------------------------------------------------------------ F-APPFS-05: the person's standard home folders

#[test]
fn the_standard_home_folders_are_made_checked_and_never_followed_when_they_are_links() {
    use std::os::unix::fs::PermissionsExt;
    let h = home("homedirs");
    let me = std::fs::metadata(&h).unwrap();
    use std::os::unix::fs::MetadataExt;
    let uid = me.uid();
    let first = ensure_home_folders(&h, Some(uid)).unwrap();
    assert_eq!(first.made.len(), HOME_FOLDERS.len(), "made at the first sign-in: {first:?}");
    for f in ["Documents", "Pictures", "Videos", "Audio", "Downloads", "Stories", "Workspaces"] {
        let m = std::fs::metadata(h.join(f)).unwrap();
        assert!(m.is_dir() && m.permissions().mode() & 0o777 == 0o700 && m.uid() == uid, "{f}");
    }
    // every later sign-in: nothing is made again, a loosened mode is tightened, and it is said
    std::fs::set_permissions(h.join("Pictures"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(h.join("Pictures/keep.jpg"), b"x").unwrap();
    let again = ensure_home_folders(&h, Some(uid)).unwrap();
    assert!(again.made.is_empty() && again.tightened == ["Pictures"], "{again:?}");
    assert_eq!(std::fs::metadata(h.join("Pictures")).unwrap().permissions().mode() & 0o777, 0o700);
    assert!(h.join("Pictures/keep.jpg").exists(), "nothing is renamed, moved or deleted");
    // a link where a folder belongs is reported and left alone, never followed or replaced
    std::fs::remove_dir(h.join("Videos")).unwrap();
    std::os::unix::fs::symlink("/tmp", h.join("Videos")).unwrap();
    let third = ensure_home_folders(&h, Some(uid)).unwrap();
    assert_eq!(third.refused, ["Videos"]);
    assert!(std::fs::symlink_metadata(h.join("Videos")).unwrap().file_type().is_symlink());
    // a file where a folder belongs is reported too; a home that is not there is an error
    std::fs::remove_dir(h.join("Audio")).unwrap();
    std::fs::write(h.join("Audio"), b"a file").unwrap();
    assert!(ensure_home_folders(&h, Some(uid)).unwrap().refused.contains(&"Audio".to_string()));
    assert!(ensure_home_folders(&h.join("no-home"), Some(uid)).is_err());
    // the apps' own roots use the same names for their kinds
    assert_eq!(home_folder_of(View::Pictures), "Pictures");
    assert_eq!(home_folder_of(View::Documents), "Documents");
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-2465: the Desktop folder

#[test]
fn the_desktop_folder_is_made_at_the_first_sign_in_with_the_others() {
    use std::os::unix::fs::MetadataExt;
    let h = home("desktop");
    let uid = std::fs::metadata(&h).unwrap().uid();
    let first = ensure_home_folders(&h, Some(uid)).unwrap();
    assert!(first.made.contains(&"Desktop".to_string()), "Desktop is made at the first sign-in: {first:?}");
    assert!(h.join("Desktop").is_dir(), "the Desktop folder is there");
}

#[test]
fn the_files_view_lists_the_standard_folders_in_one_fixed_order_and_each_is_a_home_folder() {
    assert_eq!(standard_folders_in_order(), &["Documents", "Pictures", "Videos", "Audio", "Downloads", "Desktop"]);
    for f in standard_folders_in_order() {
        assert!(HOME_FOLDERS.contains(f), "{f} is made at the first sign-in");
    }
}

// ------------------------------------------------------------------------------------------------------------ F-APPFS-06: the storage mode of an app's folder

#[test]
fn the_storage_mode_of_an_app_is_read_from_its_manifest_and_a_container_is_planned_from_its_size_limit() {
    for (text, mode, enc, zip) in [("plain", StorageMode::Plain, false, false), ("encrypted", StorageMode::Encrypted, true, false), ("compressed", StorageMode::Compressed, false, true), ("encrypted+compressed", StorageMode::EncryptedCompressed, true, true), (" Both ", StorageMode::EncryptedCompressed, true, true)] {
        let m = StorageMode::parse(text).unwrap();
        assert_eq!((m, m.encrypted(), m.compressed()), (mode, enc, zip), "{text}");
    }
    assert_eq!(StorageMode::parse("encrypted+compressed").unwrap().id(), "encrypted+compressed");
    for bad in ["", "zip", "encrypted,compressed", "plain\nencrypted"] {
        assert!(StorageMode::parse(bad).is_err(), "{bad:?}");
    }
    let h = home("mode");
    let r = Roots::new(&h);
    r.ensure("vault-app").unwrap();
    // a plain folder needs no container
    assert_eq!(r.container_plan("vault-app", StorageMode::Plain).unwrap(), None);
    // a container's size is the app's quota; without one the plan is refused in words
    let e = r.container_plan("vault-app", StorageMode::Encrypted).unwrap_err();
    assert!(e.to_string().contains("size limit"), "{e}");
    r.set_quota("vault-app", &Quota { total: Some(64 << 20), folders: vec![] }).unwrap();
    let plan = r.container_plan("vault-app", StorageMode::EncryptedCompressed).unwrap().unwrap();
    assert_eq!(plan.size, 64 << 20);
    assert_eq!(plan.fs, "btrfs");
    assert!(plan.mount_options.contains("compress=zstd"), "{}", plan.mount_options);
    assert!(plan.file.starts_with(h.join(DATA_DIR).join(".containers")) && plan.file.ends_with("vault-app.img"), "{:?}", plan.file);
    assert_eq!(plan.mount_point, r.root_of("vault-app").unwrap().dir());
    assert_eq!(r.container_plan("vault-app", StorageMode::Encrypted).unwrap().unwrap().fs, "ext4");
    // too small a size is refused (a file system needs room), a bad app is refused
    r.set_quota("vault-app", &Quota { total: Some(1 << 20), folders: vec![] }).unwrap();
    assert!(r.container_plan("vault-app", StorageMode::Compressed).is_err());
    assert_eq!(r.container_plan("../x", StorageMode::Encrypted).err(), Some(RootError::BadId));
    // remove with data deletes the container file after the name is typed; remove and keep moves it to the retention list; another app's container is never touched
    r.set_quota("vault-app", &Quota { total: Some(64 << 20), folders: vec![] }).unwrap();
    let file = r.container_plan("vault-app", StorageMode::Encrypted).unwrap().unwrap().file;
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"container").unwrap();
    std::fs::write(file.parent().unwrap().join("other.img"), b"other").unwrap();
    assert_eq!(r.remove_container("vault-app", &RemoveData::Delete { typed: "nope".into() }).err(), Some(RootError::NotConfirmed));
    assert!(file.exists());
    r.remove_container("vault-app", &RemoveData::Keep).unwrap();
    assert!(!file.exists() && h.join(DATA_DIR).join(".retained").join("vault-app.img").exists());
    std::fs::write(&file, b"container").unwrap();
    r.remove_container("vault-app", &RemoveData::Delete { typed: "vault-app".into() }).unwrap();
    assert!(!file.exists() && file.parent().unwrap().join("other.img").exists());
    assert_eq!(r.remove_container("vault-app", &RemoveData::Keep).err(), Some(RootError::NoRoot), "nothing left to remove");
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-9104: which roots are in use

/// F-SDK-9104 (test first): the roots of apps that are in use now, with their sizes, never the retention list, the limits or a plain file. To remove: delete this test and
/// `Roots::live`.
#[test]
fn the_live_roots_are_listed_by_name_with_their_size_and_nothing_else_is() {
    let h = home("live");
    let r = Roots::new(&h);
    assert!(r.live_roots().is_empty());
    r.ensure("notes").unwrap().write("document/a.txt", &[1u8; 30]).unwrap();
    r.ensure("mail").unwrap();
    r.set_quota("mail", &Quota { total: Some(10), folders: vec![] }).unwrap();
    r.ensure("old").unwrap();
    r.remove("old", &RemoveData::Keep).unwrap();
    std::fs::write(h.join(DATA_DIR).join("stray.txt"), b"x").unwrap();
    let live = r.live_roots();
    assert_eq!(live.iter().map(|l| l.app.as_str()).collect::<Vec<_>>(), vec!["mail", "notes"], "sorted, kept and hidden entries left out");
    assert_eq!(live[1].usage.total(), 30);
    let _ = std::fs::remove_dir_all(&h);
}

/// F-SDK-9987 (test first): what a manifest says about storage is applied: the size limit becomes the app's quota and the container is planned from it.
#[test]
fn the_manifest_storage_word_and_limit_set_the_quota_and_plan_the_container() {
    let h = home("manifest-storage");
    let r = Roots::new(&h);
    r.ensure("vault-app").unwrap();
    assert_eq!(r.apply_manifest_storage("vault-app", "", 0).unwrap(), None, "no word and no limit: a plain folder, nothing set");
    assert!(r.quota("vault-app").is_none());
    assert_eq!(r.apply_manifest_storage("vault-app", "plain", 20).unwrap(), None);
    assert_eq!(r.quota("vault-app").and_then(|q| q.total), Some(20 << 20), "a plain folder takes the limit as its quota");
    let plan = r.apply_manifest_storage("vault-app", "Encrypted+Compressed", 64).unwrap().unwrap();
    assert_eq!((plan.size, plan.fs, plan.mode), (64 << 20, "btrfs", StorageMode::EncryptedCompressed));
    assert_eq!(r.quota("vault-app").and_then(|q| q.total), Some(64 << 20));
    // a limit already set stays when the manifest gives none
    let again = r.apply_manifest_storage("vault-app", "encrypted", 0).unwrap().unwrap();
    assert_eq!((again.size, again.fs), (64 << 20, "ext4"));
    // refused in words: a bad word, a bad app, an app with no root, a limit under 16 MB
    assert!(r.apply_manifest_storage("vault-app", "zip", 64).is_err());
    assert!(r.apply_manifest_storage("../x", "plain", 0).is_err());
    assert!(r.apply_manifest_storage("no-root", "encrypted", 64).is_err());
    assert!(r.apply_manifest_storage("vault-app", "compressed", 8).is_err());
}
