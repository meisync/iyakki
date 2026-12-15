//! F-APPFS-01 and F-APPFS-02, written before the code (TDD-RULE.md): the root, what an app can reach, remove with or without data.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn home(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-approot-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn an_app_id_is_a_plain_name_and_nothing_that_walks_out() {
    for ok in ["notes", "my-app_2", "com.example.app", "a"] {
        assert!(id_ok(ok), "{ok}");
    }
    for bad in ["", ".", "..", ".hidden", "a/b", "a\\b", "../x", "A", "a b", "a\0b", "retained/..", &"x".repeat(MAX_ID + 1)] {
        assert!(!id_ok(bad), "{bad:?}");
    }
    let h = home("ids");
    assert_eq!(Roots::new(&h).ensure("../evil").err(), Some(RootError::BadId));
    assert!(!h.join("evil").exists() && !h.join(DATA_DIR).join("..").join("evil").exists());
}

#[test]
fn a_root_has_the_standard_folders_mode_0700_and_is_made_once() {
    let h = home("make");
    let r = Roots::new(&h);
    assert_eq!(r.root_of("notes").err(), Some(RootError::NoRoot), "nothing is made by asking");
    let root = r.ensure("notes").unwrap();
    for f in FOLDERS {
        assert!(root.dir().join(f).is_dir(), "{f}");
    }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(root.dir()).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(root.dir().join("photo")).unwrap().permissions().mode() & 0o777, 0o700);
    root.write("document/a.txt", b"hello").unwrap();
    let again = r.ensure("notes").unwrap();
    assert_eq!(again.read("document/a.txt").unwrap(), b"hello", "ensure again keeps what is there");
    assert!(r.root_of("notes").is_ok());
}

#[test]
fn the_app_sees_the_root_as_slash_and_cannot_leave_it() {
    let h = home("confine");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    let b = r.ensure("beta").unwrap();
    b.write("document/secret.txt", b"beta only").unwrap();
    std::fs::write(h.join("outside.txt"), b"home file").unwrap();
    // the app's "/" is its root: a leading slash does not mean the machine's root
    a.write("/document/x.txt", b"x").unwrap();
    assert_eq!(a.read("document/x.txt").unwrap(), b"x");
    assert!(a.resolve("/document/x.txt").unwrap().starts_with(a.dir()));
    for evil in ["../beta/document/secret.txt", "document/../../beta/document/secret.txt", "/../beta", "document/\0x", "..", "document/../.."] {
        assert_eq!(a.resolve(evil).err(), Some(RootError::Outside), "{evil:?}");
        assert!(a.read(evil).is_err(), "{evil:?}");
    }
    // `.` and doubled slashes are plain; a path that stays inside after `..` is allowed
    assert!(a.resolve("document/./y//z.txt").is_ok());
    assert!(a.resolve("document/sub/../y.txt").is_ok());
    // a link inside the root that points out is not followed, for reading or writing
    std::os::unix::fs::symlink(h.join("outside.txt"), a.dir().join("document/link.txt")).unwrap();
    std::os::unix::fs::symlink(&h, a.dir().join("document/dirlink")).unwrap();
    std::os::unix::fs::symlink(b.dir(), a.dir().join("document/otherapp")).unwrap();
    assert_eq!(a.read("document/link.txt").err(), Some(RootError::Outside));
    assert_eq!(a.write("document/dirlink/new.txt", b"no").err(), Some(RootError::Outside));
    assert_eq!(a.read("document/otherapp/document/secret.txt").err(), Some(RootError::Outside));
    assert!(!h.join("new.txt").exists());
    // a link that stays inside the root is fine
    std::os::unix::fs::symlink(a.dir().join("document/x.txt"), a.dir().join("document/inside")).unwrap();
    assert_eq!(a.read("document/inside").unwrap(), b"x");
}

#[test]
fn usage_is_counted_per_folder_and_what_is_outside_the_folders_is_counted_too() {
    let h = home("usage");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    a.write("photo/a.jpg", &[0u8; 1000]).unwrap();
    a.write("photo/deep/b.jpg", &[0u8; 500]).unwrap();
    a.write("cache/c", &[0u8; 20]).unwrap();
    a.write("loose.bin", &[0u8; 7]).unwrap();
    let u = r.usage("alpha").unwrap();
    assert_eq!(u.folders.iter().find(|f| f.0 == "photo").unwrap().1, 1500);
    assert_eq!(u.folders.iter().find(|f| f.0 == "cache").unwrap().1, 20);
    assert_eq!(u.other, 7);
    assert_eq!(u.total(), 1527);
    assert_eq!(r.usage("nobody").err(), Some(RootError::NoRoot));
}

#[test]
fn remove_and_keep_my_data_moves_the_root_to_the_retention_list_and_a_reinstall_gets_it_back() {
    let h = home("keep");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    a.write("document/a.txt", b"mine").unwrap();
    r.ensure("beta").unwrap();
    r.remove("alpha", &RemoveData::Keep).unwrap();
    assert_eq!(r.root_of("alpha").err(), Some(RootError::NoRoot), "the app has no live root");
    assert!(r.root_of("beta").is_ok(), "another app is untouched");
    let kept = r.retained();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].app, "alpha");
    assert_eq!(kept[0].usage.total(), 4);
    // the retention list is not an app's root: nobody can name it as an app id
    assert_eq!(r.ensure(".retained").err(), Some(RootError::BadId));
    // reinstall: the same folders come back
    let again = r.ensure("alpha").unwrap();
    assert_eq!(again.read("document/a.txt").unwrap(), b"mine");
    assert!(r.retained().is_empty());
    // removing what has no root is said, not silently done
    assert_eq!(r.remove("ghost", &RemoveData::Keep).err(), Some(RootError::NoRoot));
}

#[test]
fn remove_and_delete_my_data_needs_the_name_typed_and_leaves_nothing_behind_and_follows_no_link() {
    let h = home("delete");
    let r = Roots::new(&h);
    let a = r.ensure("alpha").unwrap();
    a.write("document/a.txt", b"mine").unwrap();
    std::fs::write(h.join("precious.txt"), b"not the app's").unwrap();
    std::os::unix::fs::symlink(&h, a.dir().join("document/out")).unwrap();
    assert_eq!(r.remove("alpha", &RemoveData::Delete { typed: "alph".into() }).err(), Some(RootError::NotConfirmed));
    assert_eq!(r.remove("alpha", &RemoveData::Delete { typed: String::new() }).err(), Some(RootError::NotConfirmed));
    assert!(r.root_of("alpha").is_ok(), "a refused delete changed nothing");
    r.remove("alpha", &RemoveData::Delete { typed: "alpha".into() }).unwrap();
    assert!(r.root_of("alpha").is_err() && r.retained().is_empty());
    assert!(!h.join(DATA_DIR).join("alpha").exists());
    assert!(h.join("precious.txt").exists(), "a link inside the root was not followed");
    // a kept root can be deleted later from the retention list, with the name typed
    let b = r.ensure("beta").unwrap();
    b.write("audio/x", b"1").unwrap();
    r.remove("beta", &RemoveData::Keep).unwrap();
    assert_eq!(r.delete_retained("beta", "bet").err(), Some(RootError::NotConfirmed));
    assert_eq!(r.retained().len(), 1);
    r.delete_retained("beta", "beta").unwrap();
    assert!(r.retained().is_empty());
    assert_eq!(r.delete_retained("beta", "beta").err(), Some(RootError::NoRoot));
}
