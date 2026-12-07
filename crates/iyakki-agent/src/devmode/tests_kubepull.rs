//! `kube pull` (F-K8S-38): the packer (what it reads, what it never follows, the caps, the output file). The route and the command
//! line are tested with the other `kube` verbs in `tests_kubew.rs`. No real cluster is involved.

use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

use super::kubeload::extract;
use super::kubepull::{pack, pack_capped};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-kubepull-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(p: &Path, data: &[u8], mode: u32) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A volume with `out/` holding a few files.
fn volume(tag: &str) -> PathBuf {
    let v = tmp(tag);
    write(&v.join("out/app.wasm"), &vec![9u8; 1500], 0o644);
    write(&v.join("out/run.sh"), b"#!/bin/sh\n", 0o755);
    write(&v.join("out/logs/build.log"), b"compiling\nfinished\n", 0o600);
    write(&v.join("other/secret.txt"), b"not for the pull", 0o644);
    v
}

fn unpack_to(tar: &Path, tag: &str) -> (PathBuf, super::kubeload::Stats) {
    let d = tmp(tag);
    let st = extract(&mut std::fs::File::open(tar).unwrap(), &d, None).unwrap();
    (d, st)
}

#[test]
fn a_result_folder_is_packed_as_a_plain_tar_that_the_unpacker_reads_back_with_modes_and_counts() {
    let v = volume("ok");
    let out = tmp("ok-out").join("result.tar");
    let st = pack(&v, "out", &out).unwrap();
    assert_eq!((st.files, st.skipped), (3, 0), "{st:?}");
    assert_eq!(st.bytes, 1500 + 10 + 19);
    let (d, back) = unpack_to(&out, "ok-back");
    assert_eq!((back.files, back.bytes), (3, st.bytes));
    assert_eq!(std::fs::read(d.join("app.wasm")).unwrap(), vec![9u8; 1500]);
    assert_eq!(std::fs::read_to_string(d.join("logs/build.log")).unwrap(), "compiling\nfinished\n");
    assert_eq!(std::fs::metadata(d.join("run.sh")).unwrap().permissions().mode() & 0o777, 0o755);
    assert!(!d.join("secret.txt").exists() && !d.join("other").exists(), "only the named folder is packed");
    assert_eq!(std::fs::metadata(&out).unwrap().permissions().mode() & 0o777, 0o600, "the packed file is for its owner only");
}

#[test]
fn a_nested_folder_is_named_from_the_volume_and_packs_only_what_is_inside_it() {
    let v = volume("nested");
    let out = tmp("nested-out").join("logs.tar");
    let st = pack(&v, "out/logs", &out).unwrap();
    assert_eq!(st.files, 1);
    let (d, _) = unpack_to(&out, "nested-back");
    assert!(d.join("build.log").exists());
}

#[test]
fn long_names_survive_the_trip() {
    let v = tmp("long");
    let long = format!("{}/{}", "d".repeat(90), "f".repeat(120));
    write(&v.join("out").join(&long), b"x", 0o644);
    let out = tmp("long-out").join("l.tar");
    pack(&v, "out", &out).unwrap();
    let (d, st) = unpack_to(&out, "long-back");
    assert_eq!(st.files, 1);
    assert_eq!(std::fs::read(d.join(&long)).unwrap(), b"x");
}

#[test]
fn links_devices_and_fifos_inside_the_folder_are_skipped_counted_and_never_followed() {
    let v = volume("links");
    symlink("/etc/passwd", v.join("out/passwd-link")).unwrap();
    symlink("../other", v.join("out/dir-link")).unwrap();
    let fifo = std::ffi::CString::new(v.join("out/fifo").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o644) }, 0);
    let out = tmp("links-out").join("r.tar");
    let st = pack(&v, "out", &out).unwrap();
    assert_eq!((st.files, st.skipped), (3, 3), "{st:?}");
    assert!(st.text().contains("3 links or special entries skipped"));
    let (d, _) = unpack_to(&out, "links-back");
    for n in ["passwd-link", "dir-link", "fifo", "secret.txt"] {
        assert!(std::fs::symlink_metadata(d.join(n)).is_err(), "{n} must not be in the tar");
    }
    assert!(!d.join("dir-link/secret.txt").exists());
}

#[test]
fn a_folder_name_that_climbs_is_absolute_or_runs_through_a_link_is_refused_with_words() {
    let v = volume("names");
    symlink("/etc", v.join("escape")).unwrap();
    symlink("out", v.join("alias")).unwrap();
    let o = tmp("names-out");
    for (from, word) in [
        ("../x", ".."),
        ("out/../other", ".."),
        ("/etc", "absolute"),
        ("", "empty"),
        ("a\0b", "odd"),
        ("escape", "link"),
        ("alias", "link"),
        ("escape/passwd", "link"),
        ("out/app.wasm", "not a folder"),
        ("missing", "no folder"),
    ] {
        let e = pack(&v, from, &o.join("x.tar")).unwrap_err();
        assert!(e.contains(word), "{from:?}: {e}");
        assert!(!o.join("x.tar").exists(), "{from:?}: a refused pack leaves no file");
    }
}

#[test]
fn the_caps_on_members_and_bytes_stop_the_pack_and_leave_no_half_file() {
    let v = volume("caps");
    let o = tmp("caps-out");
    let e = pack_capped(&v, "out", &o.join("a.tar"), 2, 1 << 30).unwrap_err();
    assert!(e.contains("more than 2 members"), "{e}");
    let e = pack_capped(&v, "out", &o.join("b.tar"), 100, 1000).unwrap_err();
    assert!(e.contains("larger than"), "{e}");
    assert_eq!(std::fs::read_dir(&o).unwrap().count(), 0, "nothing stays after a refused pack, not even a temp file");
}

#[test]
fn an_existing_plain_file_is_replaced_but_a_folder_or_a_link_in_its_place_is_refused() {
    let v = volume("outfile");
    let o = tmp("outfile-out");
    std::fs::write(o.join("r.tar"), b"old").unwrap();
    pack(&v, "out", &o.join("r.tar")).unwrap();
    assert!(std::fs::metadata(o.join("r.tar")).unwrap().len() > 3);
    std::fs::create_dir(o.join("adir")).unwrap();
    assert!(pack(&v, "out", &o.join("adir")).unwrap_err().contains("not a plain file"));
    symlink("/etc/passwd", o.join("lnk.tar")).unwrap();
    assert!(pack(&v, "out", &o.join("lnk.tar")).unwrap_err().contains("not a plain file"));
    assert_eq!(std::fs::read_link(o.join("lnk.tar")).unwrap(), PathBuf::from("/etc/passwd"), "the link is left alone");
    assert!(pack(&v, "out", &o.join("missing-dir/x.tar")).is_err());
}

#[test]
fn a_volume_that_is_not_a_folder_is_refused() {
    let o = tmp("novol");
    assert!(pack(&o.join("nope"), "out", &o.join("x.tar")).unwrap_err().contains("is not a folder"));
}
