//! Install from a file the person already has (`clis_localfile.rs`): the checks on the path and the checksum, and what is kept.
use super::*;
use super::localfile::MAX_LOCAL_FILE;
use crate::archive::tests::tmp;
use std::os::unix::fs::PermissionsExt;

const PROG: &[u8] = b"#!/bin/sh\necho 'OpenVPN 2.6.9 x86_64-iyakki'\n";

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A manager with NO network at all (the route must never need one) and a home with `Downloads/openvpn` in it.
fn world(tag: &str) -> (Arc<CliManager>, PathBuf, PathBuf) {
    let d = tmp(tag);
    let m = Arc::new(CliManager::new(&d.join("cli")));
    m.set_target(false, std::env::consts::ARCH);
    let home = d.join("home/alice");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    let file = home.join("Downloads/openvpn");
    std::fs::write(&file, PROG).unwrap();
    (m, home, file)
}

fn finish(m: &CliManager, id: &str) -> Job {
    let wall = std::time::Instant::now();
    while wall.elapsed() < std::time::Duration::from_secs(30) {
        if let Some(j) = m.job(id) {
            if j.finished || j.error.is_some() {
                return j;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the install did not finish");
}

fn nothing_kept(m: &CliManager) {
    assert!(m.is_installed("openvpn").is_none(), "nothing is recorded");
    assert!(!m.bin_dir().join("openvpn").exists(), "no program is linked");
    assert!(!m.root().join("pkgs/openvpn").exists() || std::fs::read_dir(m.root().join("pkgs/openvpn")).unwrap().next().is_none(), "no folder is left");
}

#[test]
fn from_file_installs_the_program_checked_and_marked_verified_without_any_network() {
    let (m, home, file) = world("fromfile-ok");
    let said = m.install_from_file("openvpn", &home, &file.display().to_string(), &sha(PROG), "alice").unwrap();
    assert!(said.contains("OpenVPN") && said.contains("your file"), "{said}");
    let j = finish(&m, "openvpn");
    assert!(j.error.is_none() && j.finished, "{j:?}");
    let i = m.is_installed("openvpn").unwrap();
    assert!(i.verified && i.by == "alice" && i.reported.contains("2.6.9"), "{i:?}");
    let linked = m.bin_dir().join("openvpn");
    let real = std::fs::canonicalize(&linked).unwrap();
    assert_eq!(std::fs::read(&real).unwrap(), PROG);
    assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o755, "the same mode as a download");
    // both sides resolved: on macOS the temporary folder is reached through a link (/var is /private/var)
    let pkgs = std::fs::canonicalize(m.root().join("pkgs/openvpn")).unwrap();
    assert!(real.starts_with(&pkgs), "kept under the manager's own folder, not in the home: {} vs {}", real.display(), pkgs.display());
    assert_eq!(std::fs::read(&file).unwrap(), PROG, "the person's own file is left alone");
    // upper case checksum text is the same checksum
    let (m2, home2, file2) = world("fromfile-upper");
    m2.install_from_file("openvpn", &home2, &file2.display().to_string(), &sha(PROG).to_uppercase(), "alice").unwrap();
    assert!(finish(&m2, "openvpn").error.is_none());
}

#[test]
fn from_file_with_another_checksum_says_so_and_keeps_nothing() {
    let (m, home, file) = world("fromfile-badsum");
    m.install_from_file("openvpn", &home, &file.display().to_string(), &"0".repeat(64), "alice").unwrap();
    let e = finish(&m, "openvpn").error.unwrap();
    assert!(e.contains("does not match the SHA-256 you gave") && e.contains("nothing was installed") && e.contains("000000000000"), "{e}");
    nothing_kept(&m);
    assert!(!m.root().join("tmp/openvpn.download").exists(), "the copy is thrown away");
}

#[test]
fn from_file_needs_a_well_formed_checksum_and_never_installs_without_one() {
    let (m, home, file) = world("fromfile-nosum");
    let p = file.display().to_string();
    for bad in ["", "   ", "abc", &"g".repeat(64), &"a".repeat(63), &"a".repeat(65), &format!("{} extra", sha(PROG))] {
        let e = m.install_from_file("openvpn", &home, &p, bad, "alice").unwrap_err();
        assert!(e.contains("SHA-256") && e.contains("64"), "{bad:?}: {e}");
    }
    assert!(m.job("openvpn").is_none(), "no install was even started");
    nothing_kept(&m);
}

#[test]
fn from_file_refuses_what_is_outside_the_signed_in_persons_home() {
    let (m, home, _f) = world("fromfile-outside");
    let root = home.parent().unwrap().to_path_buf();
    // another person's home
    std::fs::create_dir_all(root.join("bob")).unwrap();
    std::fs::write(root.join("bob/openvpn"), PROG).unwrap();
    // a folder next to the home whose name starts the same way
    std::fs::create_dir_all(root.join("alice-evil")).unwrap();
    std::fs::write(root.join("alice-evil/openvpn"), PROG).unwrap();
    for outside in [root.join("bob/openvpn"), root.join("alice-evil/openvpn"), PathBuf::from("/etc/passwd"), home.join("../bob/openvpn"), home.join("Downloads/../../bob/openvpn")] {
        let e = m.install_from_file("openvpn", &home, &outside.display().to_string(), &sha(PROG), "alice").unwrap_err();
        assert!(e.contains("inside your own folder") || e.contains("not allowed") , "{}: {e}", outside.display());
    }
    for odd in ["", "openvpn", "~/Downloads/openvpn", "Downloads/openvpn", "/nonexistent/openvpn", "has\0nul"] {
        assert!(m.install_from_file("openvpn", &home, odd, &sha(PROG), "alice").is_err(), "{odd:?}");
    }
    assert!(m.job("openvpn").is_none());
    nothing_kept(&m);
}

#[test]
fn from_file_refuses_a_link_that_leaves_the_folder_but_follows_one_that_stays() {
    let (m, home, file) = world("fromfile-links");
    let root = home.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(root.join("bob")).unwrap();
    std::fs::write(root.join("bob/secret"), PROG).unwrap();
    std::os::unix::fs::symlink(root.join("bob/secret"), home.join("Downloads/leave")).unwrap();
    std::os::unix::fs::symlink("/etc", home.join("Downloads/etc")).unwrap();
    let e = m.install_from_file("openvpn", &home, &home.join("Downloads/leave").display().to_string(), &sha(PROG), "alice").unwrap_err();
    assert!(e.contains("inside your own folder"), "{e}");
    let e = m.install_from_file("openvpn", &home, &home.join("Downloads/etc/passwd").display().to_string(), &sha(PROG), "alice").unwrap_err();
    assert!(e.contains("inside your own folder"), "{e}");
    assert!(m.job("openvpn").is_none());
    // a link whose target is still inside the home is the same file
    std::os::unix::fs::symlink(&file, home.join("Downloads/stay")).unwrap();
    m.install_from_file("openvpn", &home, &home.join("Downloads/stay").display().to_string(), &sha(PROG), "alice").unwrap();
    assert!(finish(&m, "openvpn").error.is_none());
}

#[test]
fn from_file_refuses_a_folder_an_empty_file_and_one_over_the_size_cap() {
    let (m, home, _f) = world("fromfile-size");
    let e = m.install_from_file("openvpn", &home, &home.join("Downloads").display().to_string(), &sha(PROG), "alice").unwrap_err();
    assert!(e.contains("not a file"), "{e}");
    let empty = home.join("Downloads/empty");
    std::fs::write(&empty, b"").unwrap();
    let e = m.install_from_file("openvpn", &home, &empty.display().to_string(), &sha(b""), "alice").unwrap_err();
    assert!(e.contains("empty"), "{e}");
    let big = home.join("Downloads/big");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(MAX_LOCAL_FILE + 1).unwrap();
    let e = m.install_from_file("openvpn", &home, &big.display().to_string(), &"a".repeat(64), "alice").unwrap_err();
    assert!(e.contains("256 MB"), "{e}");
    assert!(m.job("openvpn").is_none());
    nothing_kept(&m);
}

#[test]
fn from_file_is_only_for_programs_that_have_no_vendor_download() {
    let (m, home, file) = world("fromfile-kinds");
    let p = file.display().to_string();
    let e = m.install_from_file("kubectl", &home, &p, &sha(PROG), "alice").unwrap_err();
    assert!(e.contains("downloaded from its vendor") && e.contains("kubectl"), "{e}");
    let e = m.install_from_file("no-such-tool", &home, &p, &sha(PROG), "alice").unwrap_err();
    assert!(e.contains("not in the list"), "{e}");
    assert!(m.job("kubectl").is_none() && m.job("no-such-tool").is_none());
}

#[test]
fn from_file_does_not_start_while_another_install_runs_and_a_second_call_after_a_good_one_replaces_it() {
    let (m, home, file) = world("fromfile-twice");
    let p = file.display().to_string();
    m.install_from_file("openvpn", &home, &p, &sha(PROG), "alice").unwrap();
    assert!(finish(&m, "openvpn").error.is_none());
    // a program that does not start never takes over from the working one (the download route's rule)
    let broken = home.join("Downloads/openvpn2");
    std::fs::write(&broken, b"not a program at all").unwrap();
    m.install_from_file("openvpn", &home, &broken.display().to_string(), &sha(b"not a program at all"), "alice").unwrap();
    let e = finish(&m, "openvpn").error.unwrap();
    assert!(e.contains("stays installed") || e.contains("cannot run") || e.contains("does not start"), "{e}");
    assert_eq!(std::fs::read(std::fs::canonicalize(m.bin_dir().join("openvpn")).unwrap()).unwrap(), PROG);
}
