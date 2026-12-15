//! The publisher's side of the engine layer (F-BROW-106), with a folder as the store: what `build` writes is what a device installs, and
//! what a device would refuse is never signed.

use super::*;
use crate::browserpkg::Source;
use crate::enginelayer::tests::{archive_of, engine, key, pin, world, Entry, ROOMY};
use serde_json::Value;

struct Folder(PathBuf);
impl Source for Folder {
    fn manifest(&self) -> Result<Value, String> {
        serde_json::from_slice(&std::fs::read(self.0.join(MANIFEST_FILE)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
    fn download(&self, dest: &Path) -> Result<(), String> {
        std::fs::copy(self.0.join(ARCHIVE_FILE), dest).map(|_| ()).map_err(|e| e.to_string())
    }
}

fn info(version: &str) -> Info {
    Info { version: version.into(), arch: "x86_64".into(), libc: "musl".into(), engine: "wpewebkit 2.50.5".into(), graphics: vec![], licences: vec!["LGPL-2.1-or-later".into(), "MIT".into()], source: "https://store.example/browser/source/".into(), built_for: "test".into() }
}

fn archive_in(dir: &Path, entries: &[Entry]) -> PathBuf {
    let p = dir.join("in.tar.zst");
    std::fs::write(&p, archive_of(entries)).unwrap();
    p
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn a_built_layer_is_read_by_the_card_and_installed_by_a_device_and_another_key_or_a_changed_byte_is_refused() {
    let (top, data, root) = world("build-roundtrip");
    let a = archive_in(&top, &engine(1));
    let (out, m) = build(&a, &info("2026.12-1"), &key(5), &top.join("store")).unwrap();
    assert!(out.ends_with("store/browser/x86_64"));
    assert_eq!(names(&out), [MANIFEST_FILE, ARCHIVE_FILE], "the two files and no part file or scratch folder");
    assert_eq!((m.files, m.graphics.clone(), m.size), (9, vec!["software".to_string()], std::fs::metadata(&a).unwrap().len()), "counted, software when no driver is named");
    let src = Folder(out.clone());
    let env = enginelayer::Env { data: &data, root: &root, arch: "x86_64", libc: "musl", free: ROOMY };
    let card = enginelayer::card(&env, &src, &pin(5)).unwrap();
    assert_eq!((card.version.as_str(), card.size, card.unpacked), ("2026.12-1", m.size, m.unpacked));
    let o = enginelayer::install(&env, &src, &pin(5), true).unwrap();
    assert_eq!((o.version.as_str(), o.files, o.links.linked()), ("2026.12-1", 9, 9));
    assert!(root.join(enginelayer::HELPER_REL).is_file());
    // another key is not the pinned one; a byte changed after building is caught by the signed checksum
    let (top2, data2, root2) = world("build-roundtrip2");
    let env2 = enginelayer::Env { data: &data2, root: &root2, arch: "x86_64", libc: "musl", free: ROOMY };
    assert!(enginelayer::install(&env2, &src, &pin(6), true).unwrap_err().contains("not signed by the store key"));
    let mut bytes = std::fs::read(out.join(ARCHIVE_FILE)).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(out.join(ARCHIVE_FILE), bytes).unwrap();
    assert!(enginelayer::install(&env2, &src, &pin(5), true).is_err());
    assert!(enginelayer::installed_version(&data2).is_none());
    let _ = std::fs::remove_dir_all(&top);
    let _ = std::fs::remove_dir_all(&top2);
}

#[test]
fn what_a_device_would_refuse_is_never_signed_and_nothing_is_left() {
    let (top, _data, _root) = world("build-refuse");
    let store = top.join("store");
    let refused = |entries: &[Entry], i: &Info| -> String {
        let e = build(&archive_in(&top, entries), i, &key(5), &store).unwrap_err();
        assert!(names(&store.join("browser").join("x86_64")).is_empty(), "nothing left after: {e}");
        e
    };
    // a file outside the engine's places
    let mut e = engine(1);
    e.push(("usr/bin/extra", b'0', "x".into(), 0o755));
    assert!(refused(&e, &info("1")).contains("outside the places"), "a program in /usr/bin");
    // no engine library, no web process
    let no_lib: Vec<Entry> = engine(1).into_iter().filter(|x| !x.0.contains("libWPEWebKit")).collect();
    assert!(refused(&no_lib, &info("1")).contains("libWPEWebKit-"));
    let no_proc: Vec<Entry> = engine(1).into_iter().filter(|x| !x.0.ends_with("WPEWebProcess")).collect();
    assert!(refused(&no_proc, &info("1")).contains("WPEWebProcess"));
    // a helper for another machine: the fixture is x86_64, the publisher says aarch64 (the folder is the aarch64 one)
    let mut arm = info("1");
    arm.arch = "aarch64".into();
    let err = build(&archive_in(&top, &engine(1)), &arm, &key(5), &store).unwrap_err();
    assert!(err.contains("not a program for aarch64"), "{err}");
    assert!(names(&store.join("browser").join("aarch64")).is_empty());
    // odd words, a missing or empty archive, something that is no archive
    assert!(refused(&engine(1), &info("1 2")).contains("version"));
    let mut odd = info("1");
    odd.libc = "bionic".into();
    assert!(refused(&engine(1), &odd).contains("musl or gnu"));
    assert!(build(&top.join("missing.tar.zst"), &info("1"), &key(5), &store).is_err());
    std::fs::write(top.join("empty"), b"").unwrap();
    assert!(build(&top.join("empty"), &info("1"), &key(5), &store).unwrap_err().contains("1 byte to"));
    std::fs::write(top.join("junk"), b"this is not an archive at all").unwrap();
    assert!(build(&top.join("junk"), &info("1"), &key(5), &store).unwrap_err().contains("could not be unpacked"));
    assert!(names(&store.join("browser").join("x86_64")).is_empty());
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn the_command_line_checks_builds_and_never_prints_the_key() {
    let (top, _data, _root) = world("build-cli");
    let a = archive_in(&top, &engine(1));
    let s = |v: &[&str]| -> Vec<String> { v.iter().map(|x| x.to_string()).collect() };
    let (a_s, out_s, key_s) = (a.to_string_lossy().into_owned(), top.join("store").to_string_lossy().into_owned(), top.join("key").to_string_lossy().into_owned());
    assert_eq!(cli_main(&s(&["check", "--archive", &a_s, "--arch", "x86_64"])), 0);
    assert_eq!(cli_main(&s(&["check", "--archive", &a_s, "--arch", "aarch64"])), 1, "the fixture's helper is an x86_64 program");
    assert_eq!(cli_main(&s(&["check"])), 2);
    assert_eq!(cli_main(&s(&["build", "--archive", &a_s])), 2, "version, key file and out folder are needed");
    assert_eq!(cli_main(&s(&["build", "--archive", &a_s, "--version", "1", "--key-file", &key_s, "--out", &out_s, "--arch", "x86_64"])), 1, "no key file");
    std::fs::write(top.join("key"), crate::pkg::hex(&[5u8; 32])).unwrap();
    assert_eq!(cli_main(&s(&["build", "--archive", &a_s, "--version", "1", "--key-file", &key_s, "--out", &out_s, "--arch", "x86_64", "--graphics", "software v3d", "--licences", "LGPL-2.1-or-later,MIT"])), 0);
    let doc: Value = serde_json::from_slice(&std::fs::read(top.join("store/browser/x86_64").join(MANIFEST_FILE)).unwrap()).unwrap();
    assert_eq!(doc["graphics"], serde_json::json!(["software", "v3d"]));
    assert_eq!(doc["licences"], serde_json::json!(["LGPL-2.1-or-later", "MIT"]));
    assert_eq!(doc["key"].as_str().unwrap(), pin(5));
    assert!(!doc.to_string().contains(&crate::pkg::hex(&[5u8; 32])), "the private key is nowhere in the description");
    assert_eq!(cli_main(&s(&["other"])), 2);
    let _ = std::fs::remove_dir_all(&top);
}
