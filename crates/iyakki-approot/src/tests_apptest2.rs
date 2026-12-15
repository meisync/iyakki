//! F-APPFS-01 and F-APPFS-02, more edges (lane testapps2, 2026-12-07): real files in a temp folder, no hardware.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn home(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-approot-t2-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_link_inside_the_root_that_points_out_refuses_reads_and_writes_and_a_delete_leaves_the_target() {
    let h = home("link");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    let outside = h.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), b"mine").unwrap();
    std::os::unix::fs::symlink(&outside, a.dir().join("document").join("escape")).unwrap();
    assert_eq!(a.write("document/escape/new.txt", b"x").err(), Some(RootError::Outside));
    assert_eq!(a.read("document/escape/keep.txt").err(), Some(RootError::Outside));
    assert!(!outside.join("new.txt").exists());
    r.remove("alpha", &RemoveData::Delete { typed: "alpha".into() }).unwrap();
    assert!(!h.join(DATA_DIR).join("alpha").exists());
    assert_eq!(std::fs::read(outside.join("keep.txt")).unwrap(), b"mine", "the link was not followed");
}

#[test]
fn a_link_named_like_an_app_is_not_a_root() {
    let h = home("applink");
    let r = Roots::new(&h);
    r.ensure("real").unwrap();
    std::os::unix::fs::symlink(h.join(DATA_DIR).join("real"), h.join(DATA_DIR).join("fake")).unwrap();
    assert_eq!(r.root_of("fake").err(), Some(RootError::NoRoot));
    let names: Vec<String> = r.live_roots().into_iter().map(|x| x.app).collect();
    assert_eq!(names, vec!["real".to_string()]);
}

#[test]
fn keeping_twice_replaces_the_older_kept_copy_and_the_reinstall_gets_the_newest() {
    let h = home("keep2");
    let r = Roots::new(&h);
    r.ensure("notes").unwrap().write("document/v.txt", b"one").unwrap();
    r.remove("notes", &RemoveData::Keep).unwrap();
    assert!(r.root_of("notes").is_err());
    r.ensure("notes").unwrap().write("document/v.txt", b"two").unwrap();
    r.remove("notes", &RemoveData::Keep).unwrap();
    assert_eq!(r.retained().len(), 1, "one kept copy, never merged");
    assert_eq!(r.ensure("notes").unwrap().read("document/v.txt").unwrap(), b"two");
    assert!(r.retained().is_empty(), "a reinstall takes it out of the list");
}

#[test]
fn a_wrong_typed_name_deletes_nothing_and_missing_roots_and_bad_ids_are_told_apart() {
    let h = home("typed");
    let r = Roots::new(&h);
    r.ensure("alpha").unwrap().write("document/a.txt", b"a").unwrap();
    assert_eq!(r.remove("alpha", &RemoveData::Delete { typed: "Alpha".into() }).err(), Some(RootError::NotConfirmed));
    assert_eq!(r.remove("alpha", &RemoveData::Delete { typed: String::new() }).err(), Some(RootError::NotConfirmed));
    assert_eq!(r.root_of("alpha").unwrap().read("document/a.txt").unwrap(), b"a");
    assert_eq!(r.remove("ghost", &RemoveData::Keep).err(), Some(RootError::NoRoot));
    assert_eq!(r.remove("../x", &RemoveData::Keep).err(), Some(RootError::BadId));
    r.remove("alpha", &RemoveData::Keep).unwrap();
    assert_eq!(r.delete_retained("alpha", "nope").err(), Some(RootError::NotConfirmed));
    assert_eq!(r.delete_retained("ghost", "ghost").err(), Some(RootError::NoRoot));
    assert_eq!(r.delete_retained("../alpha", "../alpha").err(), Some(RootError::BadId));
    assert_eq!(r.retained().len(), 1, "still kept");
    r.delete_retained("alpha", "alpha").unwrap();
    assert!(r.retained().is_empty());
}

#[test]
fn removing_one_app_leaves_the_other_and_the_retention_list_is_sorted_with_sizes() {
    let h = home("two");
    let r = Roots::new(&h);
    r.ensure("zeta").unwrap().write("photo/p.bin", &[7u8; 100]).unwrap();
    r.ensure("beta").unwrap().write("cache/c.bin", &[1u8; 10]).unwrap();
    r.ensure("keepme").unwrap().write("document/d.txt", b"d").unwrap();
    r.remove("zeta", &RemoveData::Keep).unwrap();
    r.remove("beta", &RemoveData::Keep).unwrap();
    let kept = r.retained();
    assert_eq!(kept.iter().map(|k| k.app.as_str()).collect::<Vec<_>>(), vec!["beta", "zeta"]);
    assert_eq!(kept[1].usage.folders.iter().find(|f| f.0 == "photo").unwrap().1, 100);
    assert_eq!(kept[0].usage.total(), 10);
    assert_eq!(r.root_of("keepme").unwrap().read("document/d.txt").unwrap(), b"d");
}

#[test]
fn ensure_makes_a_loosened_folder_private_again_and_a_live_root_wins_over_a_kept_copy() {
    use std::os::unix::fs::PermissionsExt;
    let h = home("mode");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    std::fs::set_permissions(a.dir().join("photo"), std::fs::Permissions::from_mode(0o755)).unwrap();
    r.ensure("alpha").unwrap();
    assert_eq!(std::fs::metadata(a.dir().join("photo")).unwrap().permissions().mode() & 0o777, 0o700);
    // an old kept copy beside a live root is left alone, not moved over it
    a.write("document/live.txt", b"live").unwrap();
    let kept = h.join(DATA_DIR).join(".retained").join("alpha");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("old.txt"), b"old").unwrap();
    let again = r.ensure("alpha").unwrap();
    assert_eq!(again.read("document/live.txt").unwrap(), b"live");
    assert!(kept.join("old.txt").exists());
}
