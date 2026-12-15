//! Tests of the engine layer (F-BROW-106) on folders: a fake store, a folder as the data volume and a folder as the running root. Written
//! before the code (docs/development/TDD-RULE.md): the first run failed on every behaviour test against stubs that did nothing.

use super::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub(crate) fn key(n: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[n; 32])
}
pub(crate) fn pin(n: u8) -> String {
    crate::pkg::public_key_hex(&key(n))
}

/// A tiny 64-bit little-endian ELF header for a machine number, padded with `fill`.
fn elf(machine: u16, fill: u8, len: usize) -> String {
    let mut b = vec![fill; len.max(20)];
    b[..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1]);
    b[18..20].copy_from_slice(&machine.to_le_bytes());
    // the tar fixture takes text, so every byte must be below 0x80: the tests use x86_64 (machine 62); aarch64 is 183
    String::from_utf8_lossy(&b).into_owned()
}

/// What a layer holds: (path, kind `0` file or `2` link, content or link target, mode).
pub(crate) type Entry = (&'static str, u8, String, u32);

/// A small but complete engine for x86_64 (machine 62 fits in one text byte): the helper, the engine library and its two processes, a
/// plug-in, a font setting with a relative link, the graphics marker.
pub(crate) fn engine(fill: u8) -> Vec<Entry> {
    vec![
        ("usr/libexec/iyakki/webview-helper", b'0', elf(62, fill, 300), 0o755),
        ("usr/lib/libWPEWebKit-2.0.so.1.6.10", b'0', "W".repeat(5000), 0o755),
        ("usr/lib/libWPEWebKit-2.0.so.1", b'2', "libWPEWebKit-2.0.so.1.6.10".into(), 0o777),
        ("usr/libexec/wpe-webkit-2.0/WPEWebProcess", b'0', "web".into(), 0o755),
        ("usr/libexec/wpe-webkit-2.0/WPENetworkProcess", b'0', "net".into(), 0o755),
        ("usr/lib/gstreamer-1.0/libgstvpx.so", b'0', "vpx".into(), 0o755),
        ("usr/share/fontconfig/conf.avail/10-x.conf", b'0', "<fontconfig/>".into(), 0o644),
        ("etc/fonts/conf.d/10-x.conf", b'2', "../../../usr/share/fontconfig/conf.avail/10-x.conf".into(), 0o777),
        ("usr/share/iyakki/web-gl-drivers", b'0', "software\n".into(), 0o644),
    ]
}

struct Fake {
    manifest: serde_json::Value,
    bytes: Vec<u8>,
    cut: bool,
    downloads: std::cell::Cell<u32>,
}
impl Source for Fake {
    fn manifest(&self) -> Result<serde_json::Value, String> {
        Ok(self.manifest.clone())
    }
    fn download(&self, dest: &Path) -> Result<(), String> {
        self.downloads.set(self.downloads.get() + 1);
        if self.cut {
            std::fs::write(dest, &self.bytes[..self.bytes.len() / 2]).unwrap();
            return Err("the connection was cut".into());
        }
        std::fs::write(dest, &self.bytes).map_err(|e| e.to_string())
    }
}

fn manifest_for(version: &str, entries: &[Entry], archive: &[u8]) -> Manifest {
    let unpacked: u64 = entries.iter().filter(|e| e.1 == b'0').map(|e| e.2.len() as u64).sum();
    Manifest {
        version: version.into(),
        arch: "x86_64".into(),
        libc: "musl".into(),
        size: archive.len() as u64,
        sha256: crate::pkg::hex(&Sha256::digest(archive)),
        unpacked,
        files: entries.len() as u64,
        engine: "wpewebkit 2.50.5".into(),
        graphics: vec!["software".into()],
        licences: vec!["LGPL-2.1-or-later".into(), "BSD-2-Clause".into(), "MIT".into()],
        source: "https://store.example/browser/source/".into(),
        built_for: "0.1.0-alpha.12 rpi5-aarch64".into(),
    }
}

pub(crate) fn archive_of(entries: &[Entry]) -> Vec<u8> {
    let e: Vec<(&str, u8, &str, u32)> = entries.iter().map(|(p, k, c, m)| (*p, *k, c.as_str(), *m)).collect();
    let tar = iyakki_archive::archive::tests::make_tar(&e);
    ruzstd::encoding::compress_to_vec(&tar[..], ruzstd::encoding::CompressionLevel::Fastest)
}

fn fake_of(version: &str, entries: &[Entry], k: u8) -> Fake {
    let bytes = archive_of(entries);
    let m = manifest_for(version, entries, &bytes);
    Fake { manifest: manifest_doc(&m, &key(k)), bytes, cut: false, downloads: std::cell::Cell::new(0) }
}

/// The signed description and the archive of a small complete engine (for the tool tests of `browserpkg_tools`).
pub(crate) fn tiny_layer(version: &str, fill: u8, k: u8) -> (serde_json::Value, Vec<u8>) {
    let f = fake_of(version, &engine(fill), k);
    (f.manifest, f.bytes)
}

fn fake(version: &str, fill: u8) -> Fake {
    fake_of(version, &engine(fill), 1)
}

/// (data volume, root) under one private folder.
pub(crate) fn world(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let top = std::env::temp_dir().join(format!("iyakki-enginelayer-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let (data, root) = (top.join("data"), top.join("root"));
    std::fs::create_dir_all(&data).unwrap();
    // a default image: /usr/lib and /usr/share/iyakki exist, nothing of the engine
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    std::fs::create_dir_all(root.join("usr/share/iyakki")).unwrap();
    std::fs::write(root.join("usr/lib/libz.so.1"), "the image's zlib").unwrap();
    (top, data, root)
}

pub(crate) const ROOMY: &dyn Fn() -> u64 = &|| 10 << 30;

fn env<'a>(data: &'a Path, root: &'a Path) -> Env<'a> {
    Env { data, root, arch: "x86_64", libc: "musl", free: ROOMY }
}

fn left_behind(data: &Path) -> usize {
    std::fs::read_dir(root_dir(data)).map(|r| r.count()).unwrap_or(0)
}

#[test]
fn the_description_is_signed_for_this_machine_and_asks_for_nothing_wide() {
    let f = fake("2026.12-1", 1);
    let m = read_manifest(&f.manifest, &pin(1), "x86_64", "musl").unwrap();
    assert_eq!((m.version.as_str(), m.files, m.graphics.as_slice(), m.licences.len()), ("2026.12-1", 9, &["software".to_string()][..], 3));
    assert!(read_manifest(&f.manifest, &pin(2), "x86_64", "musl").unwrap_err().contains("not signed by the store key"), "another key");
    let mut changed = f.manifest.clone();
    changed["unpacked"] = serde_json::json!(1);
    assert!(read_manifest(&changed, &pin(1), "x86_64", "musl").unwrap_err().contains("not signed"), "a changed field breaks the signature");
    assert!(read_manifest(&f.manifest, &pin(1), "aarch64", "musl").unwrap_err().contains("is for x86_64, this machine is aarch64"));
    assert!(read_manifest(&f.manifest, &pin(1), "x86_64", "gnu").unwrap_err().contains("built for the musl C library"));
    // signed, but wider than allowed, larger than allowed, or another kind of package
    let resign = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut d = f.manifest.clone();
        d.as_object_mut().unwrap().remove("sig");
        edit(&mut d);
        let sig = crate::store::trust::sign_doc(PURPOSE, &d, &key(1));
        d["sig"] = serde_json::Value::String(sig);
        d
    };
    let wide = resign(&|d| d["permissions"] = serde_json::json!(["net.connect", "speaker.play", "camera.record"]));
    assert!(read_manifest(&wide, &pin(1), "x86_64", "musl").unwrap_err().contains("permissions"));
    let many = resign(&|d| d["files"] = serde_json::json!(MAX_FILES + 1));
    assert!(read_manifest(&many, &pin(1), "x86_64", "musl").unwrap_err().contains("larger than allowed"));
    let big = resign(&|d| d["size"] = serde_json::json!(MAX_ARCHIVE + 1));
    assert!(read_manifest(&big, &pin(1), "x86_64", "musl").unwrap_err().contains("larger than allowed"));
    let other = resign(&|d| d["name"] = serde_json::json!(crate::browserpkg::NAME));
    assert!(read_manifest(&other, &pin(1), "x86_64", "musl").unwrap_err().contains("not the browser engine layer"));
    // the helper package's own signed description is not an engine layer (another signing purpose)
    let helper = crate::browserpkg::manifest_doc(&crate::browserpkg::Manifest { version: "1".into(), size: 5, sha256: "0".repeat(64), arch: "x86_64".into() }, &key(1));
    assert!(read_manifest(&helper, &pin(1), "x86_64", "musl").is_err());
    assert!(PERMISSIONS.iter().all(|p| iyakki_core_api::appcaps::lookup(p).is_some()));
}

#[test]
fn only_the_engines_own_places_may_be_in_the_layer() {
    for ok in ["usr/lib/libWPEWebKit-2.0.so.1", "usr/lib/gstreamer-1.0/libgstvpx.so", "usr/libexec/wpe-webkit-2.0/WPEWebProcess", "usr/share/fonts/noto/NotoSans.ttf", "etc/fonts/fonts.conf", "usr/libexec/iyakki/webview-helper", "usr/libexec/iyakki/iyakki-screenportal", "usr/share/iyakki/web-gl-drivers", "usr/share/doc/iyakki-browser-engine/licenses/wpewebkit/COPYING.LIB"] {
        assert!(allowed_path(ok), "{ok}");
    }
    for bad in [
        "usr/bin/iyakki", "usr/bin/cog", "usr/sbin/init", "bin/sh", "lib/ld-musl-aarch64.so.1", "etc/passwd", "etc/iyakki/keys", "init", "var/lib/iyakki/vault",
        "usr/lib/modules/6.12/x.ko", "usr/lib/firmware/brcm/x.bin", "usr/lib/iyakki/webext/x.so", "usr/libexec/iyakki/git-ssh", "usr/share/iyakki/ui/x", "usr/share/doc/iyakki/NOTICE",
        "/usr/lib/x", "usr/lib/../bin/iyakki", "usr/lib//x", "usr/lib/./x", "usr/lib/", "", "usr/lib/a\nb",
    ] {
        assert!(!allowed_path(bad), "{bad}");
    }
}

#[test]
fn a_good_layer_installs_links_every_file_into_the_root_and_never_over_a_path_of_the_image() {
    let (top, data, root) = world("ok");
    // the layer also brings a library the image already has: the image's stays
    let mut e = engine(7);
    e.push(("usr/lib/libz.so.1", b'0', "the layer's zlib".into(), 0o755));
    let f = fake_of("1.0.0", &e, 1);
    assert!(!image_has_engine(&root, &data));
    let out = install(&env(&data, &root), &f, &pin(1), true).unwrap();
    assert_eq!((out.version.as_str(), out.files, out.already, out.links.made, out.links.kept.clone()), ("1.0.0", 10, false, 9, vec!["usr/lib/libz.so.1".to_string()]));
    assert_eq!(installed_version(&data).as_deref(), Some("1.0.0"));
    // the helper is at the place the image variants use, through a link into the data volume, and still a program
    let helper = root.join(HELPER_REL);
    assert!(std::fs::symlink_metadata(&helper).unwrap().file_type().is_symlink());
    assert!(std::fs::read_link(&helper).unwrap().starts_with(tree_of(&data, "1.0.0")));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&helper).unwrap().permissions().mode() & 0o111, 0o111);
    assert!(elf_for(&helper, "x86_64") && !elf_for(&helper, "aarch64"));
    // WebKit's own places, a library through its soname link, a setting through a relative link
    assert_eq!(std::fs::read_to_string(root.join("usr/libexec/wpe-webkit-2.0/WPEWebProcess")).unwrap(), "web");
    assert_eq!(std::fs::read(root.join("usr/lib/libWPEWebKit-2.0.so.1")).unwrap().len(), 5000);
    assert_eq!(std::fs::read_to_string(root.join("etc/fonts/conf.d/10-x.conf")).unwrap(), "<fontconfig/>");
    assert_eq!(std::fs::read_to_string(root.join(GL_MARKER_REL)).unwrap(), "software\n");
    // the image's file is the image's, and folders are real folders (nothing written below them lands in the layer)
    assert_eq!(std::fs::read_to_string(root.join("usr/lib/libz.so.1")).unwrap(), "the image's zlib");
    for d in ["usr/libexec/iyakki", "usr/libexec/wpe-webkit-2.0", "usr/lib/gstreamer-1.0", "etc/fonts/conf.d"] {
        assert!(std::fs::symlink_metadata(root.join(d)).unwrap().file_type().is_dir(), "{d} is a real folder");
    }
    assert!(root.join("var/tmp").is_dir(), "the folder WebKit buffers a playing file in");
    // the links are ours, so the image still counts as one without an engine of its own
    assert!(!image_has_engine(&root, &data));
    let st = status(&data, &root);
    assert_eq!((st.version.as_deref(), st.linked, st.graphics.as_slice()), (Some("1.0.0"), true, &["software".to_string()][..]));
    assert!(status_line(&st).contains("1.0.0 is installed and in use") && status_line(&st).contains("software rendering"));
    // again: nothing is downloaded, nothing is linked twice
    let again = install(&env(&data, &root), &f, &pin(1), true).unwrap();
    assert_eq!((again.already, again.links.made, again.links.already, f.downloads.get()), (true, 0, 9, 1));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn nothing_is_kept_without_the_approval_or_after_a_wrong_key_size_checksum_or_a_cut_download() {
    let (top, data, root) = world("bad");
    let e = env(&data, &root);
    assert!(install(&e, &fake("1.0.0", 1), &pin(1), false).unwrap_err().contains("not approved"));
    assert!(install(&e, &fake_of("1.0.0", &engine(1), 2), &pin(1), true).unwrap_err().contains("not signed by the store key"));
    let mut swapped = fake("1.0.0", 1);
    let n = swapped.bytes.len();
    swapped.bytes[n / 2] ^= 0x55;
    assert!(install(&e, &swapped, &pin(1), true).unwrap_err().contains("checksum"));
    let mut short = fake("1.0.0", 1);
    short.bytes.pop();
    assert!(install(&e, &short, &pin(1), true).unwrap_err().contains("bytes"));
    let mut cut = fake("1.0.0", 1);
    cut.cut = true;
    assert!(install(&e, &cut, &pin(1), true).unwrap_err().contains("cut"));
    assert!(installed_version(&data).is_none() && left_behind(&data) == 0, "no folder, no part file");
    assert!(!root.join("usr/libexec").exists(), "nothing was linked");
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn a_layer_with_a_file_outside_its_places_a_missing_engine_file_a_wrong_count_or_a_foreign_helper_is_refused_after_unpacking() {
    let (top, data, root) = world("tree");
    let e = env(&data, &root);
    let with = |extra: Entry| {
        let mut v = engine(1);
        v.push(extra);
        v
    };
    // signed by the right key and still refused: the device checks what it unpacked
    let outside = fake_of("1.0.0", &with(("usr/bin/iyakki", b'0', "a new init".into(), 0o755)), 1);
    assert!(install(&e, &outside, &pin(1), true).unwrap_err().contains("outside the places"));
    // rights the unpacker would not give under the usual mask, set by hand: the check of the unpacked files still refuses them
    {
        use std::os::unix::fs::PermissionsExt;
        let f = fake("1.0.0", 1);
        let m = read_manifest(&f.manifest, &pin(1), "x86_64", "musl").unwrap();
        let (zst, tree) = (top.join("hand.tar.zst"), top.join("hand"));
        std::fs::write(&zst, &f.bytes).unwrap();
        iyakki_archive::archive::untar_zst(&zst, &tree, m.unpacked).unwrap();
        assert_eq!(check_tree(&tree, &m, "x86_64").unwrap().0, 9);
        let lib = tree.join("usr/lib/gstreamer-1.0/libgstvpx.so");
        std::fs::set_permissions(&lib, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(check_tree(&tree, &m, "x86_64").unwrap_err().contains("write-for-everyone"));
        std::fs::set_permissions(&lib, std::fs::Permissions::from_mode(0o4755)).unwrap();
        assert!(check_tree(&tree, &m, "x86_64").unwrap_err().contains("set-user-id"));
        std::fs::set_permissions(&lib, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("../../../etc/passwd", tree.join("usr/lib/escape")).unwrap();
        assert!(check_tree(&tree, &m, "x86_64").unwrap_err().contains("a link that leaves it"));
    }
    let no_process: Vec<Entry> = engine(1).into_iter().filter(|x| !x.0.ends_with("WPENetworkProcess")).collect();
    assert!(install(&e, &fake_of("1.0.0", &no_process, 1), &pin(1), true).unwrap_err().contains("has no usr/libexec/wpe-webkit-2.0/WPENetworkProcess"));
    let no_lib: Vec<Entry> = engine(1).into_iter().filter(|x| !x.0.contains("libWPEWebKit")).collect();
    assert!(install(&e, &fake_of("1.0.0", &no_lib, 1), &pin(1), true).unwrap_err().contains("libWPEWebKit-"));
    // the archive holds one file more than the description signed
    let bytes = archive_of(&with(("usr/lib/libextra.so", b'0', "".into(), 0o755)));
    let mut m = manifest_for("1.0.0", &engine(1), &bytes);
    m.size = bytes.len() as u64;
    let extra = Fake { manifest: manifest_doc(&m, &key(1)), bytes, cut: false, downloads: std::cell::Cell::new(0) };
    assert!(install(&e, &extra, &pin(1), true).unwrap_err().contains("its signed description says 9"));
    // a helper for another machine (an aarch64 device handed this x86_64 layer under an aarch64 label)
    let f = fake("1.0.0", 1);
    let relabel = {
        let mut d = f.manifest.clone();
        d.as_object_mut().unwrap().remove("sig");
        d["arch"] = serde_json::json!("aarch64");
        let sig = crate::store::trust::sign_doc(PURPOSE, &d, &key(1));
        d["sig"] = serde_json::Value::String(sig);
        Fake { manifest: d, bytes: f.bytes.clone(), cut: false, downloads: std::cell::Cell::new(0) }
    };
    let arm = Env { data: &data, root: &root, arch: "aarch64", libc: "musl", free: ROOMY };
    assert!(install(&arm, &relabel, &pin(1), true).unwrap_err().contains("not a program for aarch64"));
    assert!(installed_version(&data).is_none() && left_behind(&data) == 0 && !root.join("usr/bin/iyakki").exists() && !root.join("usr/libexec").exists());
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn too_little_room_on_the_data_volume_refuses_before_any_download() {
    let (top, data, root) = world("room");
    let f = fake("1.0.0", 1);
    let m = read_manifest(&f.manifest, &pin(1), "x86_64", "musl").unwrap();
    assert_eq!(room_needed(&m), m.size + m.unpacked + DATA_MARGIN);
    let tight: &dyn Fn() -> u64 = &|| 10 << 20;
    let e = Env { data: &data, root: &root, arch: "x86_64", libc: "musl", free: tight };
    let err = install(&e, &f, &pin(1), true).unwrap_err();
    assert!(err.contains("not enough room") && err.contains("there are 10 MB"), "{err}");
    assert_eq!(f.downloads.get(), 0, "nothing was downloaded");
    assert!(card(&e, &f, &pin(1)).unwrap().lines.iter().any(|l| l.starts_with("Not enough room")));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn the_card_says_size_licences_permissions_and_that_it_replaces_nothing() {
    let (top, data, root) = world("card");
    let e = env(&data, &root);
    let f = fake("1.0.0", 1);
    let c = card(&e, &f, &pin(1)).unwrap();
    assert_eq!((c.version.as_str(), c.permissions.as_slice(), c.replaces.clone()), ("1.0.0", &PERMISSIONS[..], None));
    let text = c.lines.join("\n");
    for want in ["wpewebkit 2.50.5", "version 1.0.0", "MB to download", "network and play sound", "not your files", "replaces nothing of it", "no restart", "LGPL-2.1-or-later", "the licence texts come with it", "https://store.example/browser/source/", "software rendering"] {
        assert!(text.contains(want), "the card lacks `{want}`:\n{text}");
    }
    assert!(!text.contains("Not enough room"));
    assert!(card(&e, &f, &pin(2)).is_err(), "no card from a store that is not the pinned one");
    install(&e, &f, &pin(1), true).unwrap();
    assert!(card(&e, &f, &pin(1)).unwrap().lines.iter().any(|l| l == "Version 1.0.0 is already installed."));
    let c2 = card(&e, &fake("1.1.0", 2), &pin(1)).unwrap();
    assert_eq!(c2.replaces.as_deref(), Some("1.0.0"));
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn an_update_moves_the_links_to_the_new_version_and_a_failed_update_keeps_the_old_one_working() {
    let (top, data, root) = world("upd");
    let e = env(&data, &root);
    install(&e, &fake("1.0.0", 1), &pin(1), true).unwrap();
    let mut broken = fake("1.1.0", 2);
    let n = broken.bytes.len();
    broken.bytes[n - 3] ^= 1;
    assert!(install(&e, &broken, &pin(1), true).is_err());
    assert_eq!(installed_version(&data).as_deref(), Some("1.0.0"), "the working version stays");
    assert!(std::fs::read_link(root.join(HELPER_REL)).unwrap().starts_with(tree_of(&data, "1.0.0")) && !root_dir(&data).join("1.1.0").exists());
    let out = install(&e, &fake("1.1.0", 2), &pin(1), true).unwrap();
    assert_eq!((out.links.made, out.links.already, out.links.kept.len()), (9, 0, 0));
    assert_eq!(installed_version(&data).as_deref(), Some("1.1.0"));
    assert!(std::fs::read_link(root.join(HELPER_REL)).unwrap().starts_with(tree_of(&data, "1.1.0")), "the links point into the new version");
    assert!(!root_dir(&data).join("1.0.0").exists(), "the old version goes once the new one is current");
    assert!(status(&data, &root).linked);
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn remove_takes_away_exactly_its_own_links_and_the_folder() {
    let (top, data, root) = world("rm");
    let e = env(&data, &root);
    install(&e, &fake("1.0.0", 1), &pin(1), true).unwrap();
    // somebody else's file and link beside the engine's
    std::fs::write(root.join("usr/libexec/iyakki/git-ssh"), "another helper").unwrap();
    std::os::unix::fs::symlink("/somewhere/else", root.join("usr/lib/libother.so")).unwrap();
    assert_eq!(remove(&e).unwrap(), 9);
    assert!(std::fs::symlink_metadata(root.join(HELPER_REL)).is_err() && std::fs::symlink_metadata(root.join("usr/lib/libWPEWebKit-2.0.so.1")).is_err());
    assert_eq!(std::fs::read_to_string(root.join("usr/libexec/iyakki/git-ssh")).unwrap(), "another helper");
    assert!(std::fs::symlink_metadata(root.join("usr/lib/libother.so")).is_ok());
    assert_eq!(std::fs::read_to_string(root.join("usr/lib/libz.so.1")).unwrap(), "the image's zlib");
    assert!(installed_version(&data).is_none() && !root_dir(&data).exists());
    assert_eq!(status_line(&status(&data, &root)), "The full web engine component is not installed.");
    assert_eq!(remove(&e).unwrap(), 0, "removing what is not there is not an error");
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn at_every_start_the_links_are_made_again_and_a_missing_or_damaged_layer_is_only_a_log_line() {
    let (top, data, root) = world("boot");
    assert!(link_at_boot(&data, &root).is_empty(), "no component, no line");
    install(&env(&data, &root), &fake("1.0.0", 1), &pin(1), true).unwrap();
    // power off: the RAM root is the image again
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    let st = status(&data, &root);
    assert_eq!((st.version.as_deref(), st.linked), (Some("1.0.0"), false));
    assert!(status_line(&st).contains("not linked"));
    let lines = link_at_boot(&data, &root);
    assert_eq!(lines, vec!["browser engine 1.0.0: 9 files linked into the system".to_string()]);
    assert!(status(&data, &root).linked && root.join("usr/libexec/wpe-webkit-2.0/WPEWebProcess").is_file());
    assert_eq!(link_at_boot(&data, &root), lines, "a second call changes nothing");
    // a place of the engine that is somebody's link in this root is left alone with all below it
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    std::fs::create_dir_all(top.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(top.join("elsewhere"), root.join("usr/libexec")).unwrap();
    let l = link_at_boot(&data, &root);
    assert!(l[0].contains("paths were the system's own and stay"), "{l:?}");
    assert_eq!(std::fs::read_dir(top.join("elsewhere")).unwrap().count(), 0, "nothing was written through the link");
    // the helper is gone from the data volume: one line, no panic, nothing linked
    std::fs::remove_dir_all(&root).unwrap();
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    std::fs::remove_file(tree_of(&data, "1.0.0").join(HELPER_REL)).unwrap();
    let l = link_at_boot(&data, &root);
    assert!(l.len() == 1 && l[0].contains("not usable") && l[0].contains("reader stays"), "{l:?}");
    assert!(!root.join("usr/libexec").exists());
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn an_image_with_an_engine_of_its_own_is_told_from_one_that_only_has_the_layers_links() {
    let (top, data, root) = world("own");
    assert!(!image_has_engine(&root, &data));
    install(&env(&data, &root), &fake("1.0.0", 1), &pin(1), true).unwrap();
    assert!(!image_has_engine(&root, &data), "the layer's own links do not make it a web image");
    let (top2, data2, root2) = world("own2");
    std::fs::write(root2.join("usr/lib/libWPEWebKit-2.0.so.1.6.10"), "the image's engine").unwrap();
    std::os::unix::fs::symlink("libWPEWebKit-2.0.so.1.6.10", root2.join("usr/lib/libWPEWebKit-2.0.so.1")).unwrap();
    assert!(image_has_engine(&root2, &data2));
    assert_eq!(this_libc(), if cfg!(target_env = "musl") { "musl" } else { "gnu" });
    let _ = std::fs::remove_dir_all(&top);
    let _ = std::fs::remove_dir_all(&top2);
}

/// The publisher's archive script (`dist/webview/make-engine-layer.py`) takes exactly the places the device accepts: the same words on
/// both sides, and the same limits.
#[test]
fn the_archive_script_names_the_same_places_must_haves_and_limits_as_the_device() {
    let py = include_str!("../../../dist/webview/make-engine-layer.py");
    let tuple = |words: &[&str]| format!("({})", words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(", "));
    assert!(py.contains(&format!("PLACES = {}", tuple(&PLACES))), "PLACES differ");
    assert!(py.contains(&format!("NEVER = {}", tuple(&NEVER))), "NEVER differ");
    for own in OWN_FILES {
        assert!(py.contains(&format!("\"{own}\"")), "{own} is not among the script's own files");
    }
    for must in MUST_HAVE {
        assert!(py.contains(&format!("\"{must}\"")), "{must} is not among the script's must-haves");
    }
    assert!(py.contains(&format!("MAX_FILES = {MAX_FILES}")) && py.contains(&format!("MAX_UNPACKED = {} << 20", MAX_UNPACKED >> 20)), "the limits differ");
    assert!(py.contains(&format!("ENGINE_LIB = \"usr/lib/{ENGINE_LIB}\"")));
}
