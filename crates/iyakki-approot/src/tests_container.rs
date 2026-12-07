//! F-SDK-9401 (the table of old places) and F-SDK-9902 / F-SDK-9403 (open and close an app's container), written before the code (TDD-RULE.md). The kernel steps are
//! a made-up kernel that records them in order; the real steps (loop device, dm-crypt, mkfs, mount) need a device run and are the row's Manual. To remove: delete this
//! file, the `mod tests_container;` line, `legacy.rs` and `container.rs`.

use super::*;
use crate::container::{ContainerKernel, Containers, OpenError};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

fn home(tag: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-approot-cont-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-9401: the table of old places

#[test]
fn the_table_of_old_places_names_each_built_in_app_and_a_standard_folder_and_finds_what_they_hold() {
    let data = home("legacy");
    let uhome = data.join("home").join("amy");
    for d in ["web-profile/amy", "home/amy/Stories", "home/amy/Flows", "kb"] {
        std::fs::create_dir_all(data.join(d)).unwrap();
    }
    std::fs::write(data.join("web-profile/amy/Cookies"), [0u8; 5]).unwrap();
    std::fs::write(data.join("radio-amy.json"), [0u8; 3]).unwrap();
    std::fs::write(data.join("home/amy/Stories/s1.json"), [0u8; 11]).unwrap();
    let table = legacy_places(&data, &uhome, "amy");
    assert!(table.len() >= 12, "every built-in app that keeps data of its own is in the table, found {}", table.len());
    for l in &table {
        assert!(FOLDERS.contains(&l.folder), "{} goes into a standard folder, not `{}`", l.app, l.folder);
        assert!(id_ok(l.app) && !l.need.is_empty(), "{}: an app id and what it needs", l.app);
        assert!(l.path.starts_with(&data), "{}: an old place is inside the data folder: {:?}", l.app, l.path);
    }
    let found = Roots::new(&uhome).elsewhere(&table);
    let held = |app: &str| found.iter().filter(|f| f.app == app).map(|f| f.bytes).sum::<u64>();
    assert_eq!((held("browser"), held("radio"), held("tales")), (5, 3, 11), "a folder and a single file are both counted");
    assert_eq!(held("calendar"), 0, "an app with nothing there is not listed");
    // a person name that walks out gives no table at all (stricter choice: nothing is guessed)
    assert!(legacy_places(&data, &uhome, "../x").is_empty() && legacy_places(&data, &uhome, "").is_empty());
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-9902 and 9403: open and close a container

/// A made-up kernel: it records the steps in order and fails where the test says.
struct FakeKernel {
    log: Arc<Mutex<Vec<String>>>,
    fail_at: Option<&'static str>,
}

impl FakeKernel {
    fn step(&self, what: String, name: &'static str) -> Result<(), String> {
        self.log.lock().unwrap().push(what);
        if self.fail_at == Some(name) {
            Err(format!("{name} failed"))
        } else {
            Ok(())
        }
    }
}

impl ContainerKernel for FakeKernel {
    fn make_file(&self, file: &Path, size: u64) -> Result<(), String> {
        std::fs::write(file, b"container").map_err(|e| e.to_string())?;
        self.step(format!("make {size}"), "make")
    }
    fn attach(&self, _file: &Path) -> Result<String, String> {
        self.step("attach".into(), "attach").map(|_| "/dev/loop7".into())
    }
    fn crypt_format(&self, dev: &str, _key: &[u8]) -> Result<(), String> {
        self.step(format!("cryptformat {dev}"), "cryptformat")
    }
    fn crypt_open(&self, dev: &str, name: &str, _key: &[u8]) -> Result<String, String> {
        self.step(format!("cryptopen {dev} {name}"), "cryptopen").map(|_| format!("/dev/mapper/{name}"))
    }
    fn crypt_close(&self, name: &str) -> Result<(), String> {
        self.step(format!("cryptclose {name}"), "cryptclose")
    }
    fn mkfs(&self, dev: &str, fs: &str) -> Result<(), String> {
        self.step(format!("mkfs {fs} {dev}"), "mkfs")
    }
    fn mount(&self, dev: &str, at: &Path, fs: &str, options: &str) -> Result<(), String> {
        self.step(format!("mount {fs} {dev} {} {options}", at.file_name().unwrap().to_string_lossy()), "mount")
    }
    fn unmount(&self, at: &Path) -> Result<(), String> {
        self.step(format!("unmount {}", at.file_name().unwrap().to_string_lossy()), "unmount")
    }
    fn detach(&self, dev: &str) -> Result<(), String> {
        self.step(format!("detach {dev}"), "detach")
    }
}

fn containers(tag: &str, fail_at: Option<&'static str>) -> (Containers, Roots, Arc<Mutex<Vec<String>>>) {
    let h = home(tag);
    let r = Roots::new(&h);
    r.ensure("notes").unwrap();
    r.set_quota("notes", &Quota { total: Some(32 << 20), folders: vec![] }).unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    (Containers::new(Roots::new(&h), Box::new(FakeKernel { log: log.clone(), fail_at })), r, log)
}

#[test]
fn a_compressed_folder_is_made_formatted_btrfs_mounted_with_zstd_once_and_unmounted_at_sign_out() {
    let (c, _r, log) = containers("c-btrfs", None);
    c.open("notes", StorageMode::Compressed, None).unwrap();
    assert_eq!(*log.lock().unwrap(), ["make 33554432", "attach", "mkfs btrfs /dev/loop7", "mount btrfs /dev/loop7 notes noatime,compress=zstd"], "made, attached, formatted, mounted");
    assert!(c.is_open("notes"));
    log.lock().unwrap().clear();
    c.open("notes", StorageMode::Compressed, None).unwrap();
    assert!(log.lock().unwrap().is_empty(), "opening an open folder does nothing");
    c.close_all().unwrap();
    assert_eq!(*log.lock().unwrap(), ["unmount notes", "detach /dev/loop7"], "sign-out unmounts and detaches");
    assert!(!c.is_open("notes"));
    // the second open reuses the file: no new make, no new format
    log.lock().unwrap().clear();
    c.open("notes", StorageMode::Compressed, None).unwrap();
    assert_eq!(*log.lock().unwrap(), ["attach", "mount btrfs /dev/loop7 notes noatime,compress=zstd"]);
}

#[test]
fn an_encrypted_folder_needs_its_key_goes_through_dm_crypt_and_closes_in_the_reverse_order() {
    let (c, _r, log) = containers("c-crypt", None);
    assert_eq!(c.open("notes", StorageMode::Encrypted, None), Err(OpenError::NeedsKey), "no key, nothing is touched");
    assert!(log.lock().unwrap().is_empty());
    c.open("notes", StorageMode::Encrypted, Some(&[7u8; 32])).unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        ["make 33554432", "attach", "cryptformat /dev/loop7", "cryptopen /dev/loop7 iyakki-app-notes", "mkfs ext4 /dev/mapper/iyakki-app-notes", "mount ext4 /dev/mapper/iyakki-app-notes notes noatime"]
    );
    log.lock().unwrap().clear();
    c.close("notes").unwrap();
    assert_eq!(*log.lock().unwrap(), ["unmount notes", "cryptclose iyakki-app-notes", "detach /dev/loop7"]);
}

#[test]
fn a_step_that_fails_undoes_the_steps_before_it_and_a_plain_folder_or_a_missing_limit_is_refused() {
    let (c, _r, log) = containers("c-fail", Some("mount"));
    let e = c.open("notes", StorageMode::Compressed, None).unwrap_err();
    assert!(matches!(e, OpenError::Step(ref s) if s.contains("mount failed")), "{e:?}");
    assert_eq!(log.lock().unwrap().last().map(String::as_str), Some("detach /dev/loop7"), "the loop device was given back");
    assert!(!c.is_open("notes"));
    assert_eq!(c.open("notes", StorageMode::Plain, None), Err(OpenError::Plain), "a plain folder has no container");
    let (c2, r2, _l) = containers("c-nolimit", None);
    r2.set_quota("notes", &Quota { total: None, folders: vec![] }).unwrap();
    assert!(matches!(c2.open("notes", StorageMode::Compressed, None), Err(OpenError::Plan(_))), "no size limit, no container");
}

#[test]
fn removing_an_open_container_closes_it_first_then_deletes_or_keeps_the_file() {
    let (c, r, log) = containers("c-remove", None);
    c.open("notes", StorageMode::Compressed, None).unwrap();
    let file = r.container_plan("notes", StorageMode::Compressed).unwrap().unwrap().file;
    log.lock().unwrap().clear();
    assert!(c.remove("notes", &RemoveData::Delete { typed: "other".into() }).is_err(), "the typed name is checked before anything closes");
    assert!(log.lock().unwrap().is_empty() && c.is_open("notes"));
    c.remove("notes", &RemoveData::Delete { typed: "notes".into() }).unwrap();
    assert_eq!(*log.lock().unwrap(), ["unmount notes", "detach /dev/loop7"]);
    assert!(!file.exists(), "the file is gone");
}
