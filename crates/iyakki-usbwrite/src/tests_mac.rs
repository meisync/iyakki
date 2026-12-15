//! Tests for the macOS side (F-SDK-9981) on any system: sample plists and a fake `diskutil`. Nothing here runs a
//! real program or touches a real disk. The four files in fixtures/ are real `diskutil` output from an Apple
//! Silicon Mac (macOS 27) with UUIDs, names and snapshot ids scrubbed; the stick, SD card and disk image plists are
//! written by hand with the keys `diskutil` reports for them.

use super::*;
use crate::cli::*;
use crate::mac::*;
use crate::plist;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;

const REAL_BOOT: &str = include_str!("fixtures/info_boot_volume.xml");
const REAL_INTERNAL: &str = include_str!("fixtures/info_internal_disk.xml");
const REAL_INTERNAL_LIST: &str = include_str!("fixtures/list_internal_disk.xml");
const REAL_NO_EXTERNAL: &str = include_str!("fixtures/list_external_none.xml");

struct Fake {
    answers: HashMap<String, String>,
    calls: RefCell<Vec<String>>,
}

impl Runner for Fake {
    fn run(&self, args: &[&str]) -> Result<String, String> {
        let k = args.join(" ");
        self.calls.borrow_mut().push(k.clone());
        self.answers.get(&k).cloned().ok_or_else(|| format!("fake diskutil: no answer for {k}"))
    }
}

fn plist_of(pairs: &[(&str, &str)]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n");
    for (k, v) in pairs {
        s.push_str(&format!("<key>{k}</key>\n"));
        match v.split_once(':') {
            Some(("s", t)) => s.push_str(&format!("<string>{t}</string>\n")),
            Some(("i", t)) => s.push_str(&format!("<integer>{t}</integer>\n")),
            Some(("b", t)) => s.push_str(&format!("<{t}/>\n")),
            _ => s.push_str(&format!("{v}\n")),
        }
    }
    s.push_str("</dict>\n</plist>\n");
    s
}

/// `diskutil info -plist` of a whole disk.
fn info(id: &str, bus: &str, internal: bool, virt: &str, size: u64, name: &str) -> String {
    plist_of(&[
        ("DeviceIdentifier", &format!("s:{id}")),
        ("WholeDisk", "b:true"),
        ("BusProtocol", &format!("s:{bus}")),
        ("Internal", if internal { "b:true" } else { "b:false" }),
        ("RemovableMediaOrExternalDevice", if internal { "b:false" } else { "b:true" }),
        ("VirtualOrPhysical", &format!("s:{virt}")),
        ("TotalSize", &format!("i:{size}")),
        ("MediaName", &format!("s:{name}")),
    ])
}

/// `diskutil list -plist DISK` with partitions (id, size, mount point).
fn listing(id: &str, parts: &[(&str, u64, &str)]) -> String {
    let mut p = String::new();
    for (pid, size, mp) in parts {
        p.push_str(&format!("<dict><key>DeviceIdentifier</key><string>{pid}</string><key>Size</key><integer>{size}</integer>"));
        if !mp.is_empty() {
            p.push_str(&format!("<key>MountPoint</key><string>{mp}</string><key>VolumeName</key><string>Vol&amp;{pid}</string>"));
        }
        p.push_str("</dict>");
    }
    format!("<plist version=\"1.0\"><dict><key>AllDisksAndPartitions</key><array><dict><key>DeviceIdentifier</key><string>{id}</string><key>Partitions</key><array>{p}</array></dict></array></dict></plist>")
}

fn external(ids: &[&str]) -> String {
    let w: String = ids.iter().map(|i| format!("<string>{i}</string>")).collect();
    format!("<plist version=\"1.0\"><dict><key>WholeDisks</key><array>{w}</array></dict></plist>")
}

const GIB: u64 = 1024 * 1024 * 1024;

/// A Mac with the real boot volume (on disk3, stored on disk0), the real internal disk, and the given extras.
fn mac(extra: &[(&str, String)]) -> (Mac<Fake>, PathBuf) {
    let mut a: HashMap<String, String> = HashMap::new();
    a.insert("info -plist /".into(), REAL_BOOT.into());
    a.insert("info -plist disk0".into(), REAL_INTERNAL.into());
    a.insert("list -plist disk0".into(), REAL_INTERNAL_LIST.into());
    a.insert("list -plist external physical".into(), REAL_NO_EXTERNAL.into());
    for (k, v) in extra {
        a.insert(k.to_string(), v.clone());
    }
    let dev = super::tests::tmp_dir();
    (Mac { run: Fake { answers: a, calls: RefCell::new(vec![]) }, dev: dev.clone(), allow_disk_image: false }, dev)
}

fn stick_extra(mounted: bool) -> Vec<(&'static str, String)> {
    let mp = if mounted { "/Volumes/STICK" } else { "" };
    vec![
        ("list -plist external physical", external(&["disk4"])),
        ("info -plist disk4", info("disk4", "USB", false, "Physical", 16 * GIB, "Cruzer Blade")),
        ("list -plist disk4", listing("disk4", &[("disk4s1", 512 * 1024 * 1024, mp), ("disk4s2", 15 * GIB, "")])),
        ("unmountDisk disk4", "Unmount of all volumes on disk4 was successful".into()),
    ]
}

fn run_cli(p: &dyn Platform, args: &[&str], typed: &str, admin: bool) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut inp = Cursor::new(typed.as_bytes().to_vec());
    let code = write_command(p, &args, &mut Io { input: &mut inp, out: &mut out, err: &mut err, test_yes: false, is_admin: admin });
    (code, String::from_utf8_lossy(&out).to_string(), String::from_utf8_lossy(&err).to_string())
}

fn small_image(dir: &Path) -> PathBuf {
    let p = dir.join("m.img");
    std::fs::write(&p, vec![7u8; 8192]).unwrap();
    p
}

#[test]
fn the_plist_reader_reads_real_diskutil_output() {
    let v = plist::parse(REAL_BOOT).unwrap();
    assert_eq!(v.str("DeviceIdentifier"), Some("disk3s1s1"));
    assert_eq!(v.str("ParentWholeDisk"), Some("disk3"));
    assert_eq!(v.str("MountPoint"), Some("/"));
    assert_eq!(v.array("APFSPhysicalStores")[0].str("APFSPhysicalStore"), Some("disk0s2"));
    let i = plist::parse(REAL_INTERNAL).unwrap();
    assert_eq!(i.bool("Internal"), Some(true));
    assert!(i.int("TotalSize").unwrap() > GIB);
    assert!(plist::parse(REAL_NO_EXTERNAL).unwrap().array("WholeDisks").is_empty());
    assert_eq!(plist::parse(REAL_INTERNAL_LIST).unwrap().array("AllDisksAndPartitions")[0].array("Partitions").len(), 3);
}

#[test]
fn the_plist_reader_handles_entities_empty_tags_comments_and_never_panics_on_bad_input() {
    let v = plist::parse("<?xml version=\"1.0\"?><!DOCTYPE plist><plist><!-- c --><dict><key>a</key><string>x &amp; &lt;y&gt; &#65;&#x42;</string><key>e</key><string/><key>n</key><real>1.5</real><key>d</key><dict/><key>l</key><array/></dict></plist>").unwrap();
    assert_eq!(v.str("a"), Some("x & <y> AB"));
    assert_eq!(v.str("e"), Some(""));
    for bad in ["", "<dict>", "<dict><key>a</key>", "<dict><string>x</string></dict>", "<array><dict>", "<integer>x</integer>", "<plist><dict><key>k</key></dict>", "text", "<a"] {
        assert!(plist::parse(bad).is_err(), "{bad:?}");
    }
    let deep = "<array>".repeat(100);
    assert!(plist::parse(&deep).is_err());
}

#[test]
fn a_usb_stick_with_two_partitions_is_listed_with_model_size_and_partitions() {
    let (m, _) = mac(&stick_extra(false));
    let l = list_disks(&m);
    assert_eq!(l.len(), 1);
    let (d, r) = &l[0];
    assert!(r.is_empty(), "{r:?}");
    assert_eq!((d.name.as_str(), d.model.as_str(), d.bytes), ("disk4", "Cruzer Blade", 16 * GIB));
    assert_eq!(d.node.file_name().unwrap(), "rdisk4", "the raw device is written, not the buffered one");
    assert_eq!(d.partitions.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["disk4s1", "disk4s2"]);
    let mut out = Vec::new();
    list_command(&m, &mut out);
    let t = String::from_utf8(out).unwrap();
    assert!(t.contains("rdisk4") && t.contains("Cruzer Blade") && !t.contains("not offered"), "{t}");
}

#[test]
fn an_sd_card_in_a_usb_reader_is_listed_but_the_built_in_card_slot_is_not() {
    let (m, _) = mac(&[
        ("list -plist external physical", external(&["disk5", "disk6"])),
        ("info -plist disk5", info("disk5", "USB", false, "Physical", 32 * GIB, "SD Reader")),
        ("list -plist disk5", listing("disk5", &[("disk5s1", 32 * GIB, "")])),
        ("info -plist disk6", info("disk6", "Secure Digital", false, "Physical", 32 * GIB, "Built-in slot")),
        ("list -plist disk6", listing("disk6", &[])),
    ]);
    let l = list_disks(&m);
    let offered: Vec<_> = l.iter().filter(|(_, r)| r.is_empty()).map(|(d, _)| d.name.clone()).collect();
    assert_eq!(offered, ["disk5"]);
    assert!(l.iter().any(|(d, r)| d.name == "disk6" && r.contains(&Refusal::NotRemovableUsb)));
}

#[test]
fn the_boot_disk_and_the_internal_disk_are_refused_with_their_real_facts() {
    let (m, _) = mac(&[]);
    let d = m.read_disk("disk0").unwrap();
    assert!(!d.removable && !d.usb, "the real internal disk reports Internal true");
    let r = refusals(&m, &d, Some(100), &Override::default());
    assert!(r.iter().any(|x| matches!(x, Refusal::Mounted(_))), "disk0 holds the APFS store macOS runs from: {r:?}");
    assert!(r.contains(&Refusal::NotRemovableUsb));
    assert!(choose(&m, "/dev/disk0", 100, &Override::default()).is_err());
    assert!(choose(&m, "disk0", 100, &Override { names: Some(("disk0".into(), "disk0".into())) }).is_err(), "the override never lifts the system disk");
}

#[test]
fn an_external_disk_that_macos_runs_from_is_refused() {
    let mut e = stick_extra(true);
    let boot = REAL_BOOT.replace("disk0s2", "disk4s2");
    e.push(("info -plist /", boot));
    let (m, _) = mac(&e);
    let r = choose(&m, "disk4", 100, &Override::default()).unwrap_err();
    assert!(r[0].contains("macOS is running from"), "{r:?}");
}

#[test]
fn a_disk_image_is_refused_as_virtual_even_when_it_looks_external() {
    let (m, _) = mac(&[
        ("info -plist disk9", info("disk9", "Disk Image", false, "Virtual", GIB, "Apple disk image")),
        ("list -plist disk9", listing("disk9", &[])),
    ]);
    let e = choose(&m, "disk9", 100, &Override::default()).unwrap_err();
    assert!(e.iter().any(|l| l.contains("never a USB stick")), "{e:?}");
}

#[test]
fn partition_names_wrong_names_and_too_small_disks_are_refused_and_rdisk_is_understood() {
    let (m, _) = mac(&stick_extra(false));
    assert!(choose(&m, "disk4s1", 100, &Override::default()).is_err());
    assert!(choose(&m, "nonsense", 100, &Override::default()).is_err());
    assert!(choose(&m, "../disk4", 100, &Override::default()).is_err());
    assert_eq!(choose(&m, "/dev/rdisk4", 100, &Override::default()).unwrap().name, "disk4");
    assert!(choose(&m, "disk4", 17 * GIB, &Override::default()).unwrap_err()[0].contains("holds only"));
}

#[test]
fn missing_optional_keys_never_crash_and_an_unknown_fact_means_refused() {
    // only a size: no Internal, no bus, no name, no WholeDisk, no list answer
    let bare = plist_of(&[("TotalSize", "i:4096")]);
    let (m, _) = mac(&[("list -plist external physical", external(&["disk7"])), ("info -plist disk7", bare)]);
    let l = list_disks(&m);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].0.model, "unknown model");
    assert!(l[0].0.partitions.is_empty());
    assert!(l[0].1.contains(&Refusal::NotRemovableUsb), "an unknown fact must refuse, not allow");
    // an empty dict, garbage and a failing diskutil
    for text in ["<plist><dict/></plist>", "not a plist at all", ""] {
        let (m, _) = mac(&[("list -plist external physical", text.into()), ("info -plist disk7", text.into())]);
        let _ = list_disks(&m);
        let _ = choose(&m, "disk7", 10, &Override::default());
    }
    // only size under the older key name
    let (m, _) = mac(&[("info -plist disk8", plist_of(&[("Size", "i:99"), ("Internal", "b:false"), ("BusProtocol", "s:USB")]))]);
    let d = m.read_disk("disk8").unwrap();
    assert_eq!((d.bytes, d.usb, d.removable), (99, true, true));
}

#[test]
fn a_mounted_stick_is_unmounted_only_after_the_typed_name_and_the_write_is_verified() {
    let (mut m, dev) = mac(&stick_extra(true));
    m.allow_disk_image = false;
    std::fs::write(dev.join("rdisk4"), vec![0u8; 8192]).unwrap();
    let img = small_image(&dev);
    // wrong name typed: nothing unmounted, nothing written
    let imgs = img.to_str().unwrap();
    let (c, out, err) = run_cli(&m, &[imgs, "disk4"], "disk5\n", true);
    assert_eq!(c, 1, "{out}{err}");
    assert!(out.contains("will be unmounted first") && out.contains("Vol&disk4s1"), "{out}");
    assert!(err.contains("not confirmed"));
    assert!(!m.run.calls.borrow().iter().any(|c| c.starts_with("unmountDisk")));
    assert_eq!(std::fs::read(dev.join("rdisk4")).unwrap(), vec![0u8; 8192]);
}

#[test]
fn the_typed_name_unmounts_writes_to_the_raw_device_and_says_verified() {
    let mut e = stick_extra(true);
    e.push(("list -plist disk4", listing("disk4", &[("disk4s1", 1, "/Volumes/X")])));
    let (m, dev) = mac(&e);
    std::fs::write(dev.join("rdisk4"), vec![0u8; 8192]).unwrap();
    let img = small_image(&dev);
    let (c, out, err) = run_cli(&m, &[img.to_str().unwrap(), "disk4"], "disk4\n", true);
    assert_eq!(c, 0, "{out}{err}");
    assert!(m.run.calls.borrow().iter().any(|c| c == "unmountDisk disk4"));
    assert!(out.contains("flushing the last data") && out.contains("not unplug") && out.contains("verified:"), "{out}");
    assert_eq!(std::fs::read(dev.join("rdisk4")).unwrap(), vec![7u8; 8192]);
}

#[test]
fn without_administrator_rights_the_tool_says_to_use_sudo_and_asks_for_nothing() {
    let (m, dev) = mac(&stick_extra(false));
    std::fs::write(dev.join("rdisk4"), vec![0u8; 8192]).unwrap();
    let img = small_image(&dev);
    let (c, out, err) = run_cli(&m, &[img.to_str().unwrap(), "disk4"], "disk4\n", false);
    assert_eq!(c, 1);
    assert!(err.contains("sudo") && err.contains("never asks for, types or stores a password"), "{err}");
    assert!(!out.contains("ERASE"), "no question is asked before the rights are there");
    assert_eq!(std::fs::read(dev.join("rdisk4")).unwrap(), vec![0u8; 8192]);
}

#[test]
fn a_failed_unmount_stops_before_any_write() {
    let mut e = stick_extra(true);
    e.retain(|(k, _)| *k != "unmountDisk disk4");
    let (m, dev) = mac(&e);
    std::fs::write(dev.join("rdisk4"), vec![0u8; 8192]).unwrap();
    let img = small_image(&dev);
    let (c, _, err) = run_cli(&m, &[img.to_str().unwrap(), "disk4"], "disk4\n", true);
    assert_eq!(c, 1);
    assert!(err.contains("could not unmount") && err.contains("nothing was written"), "{err}");
    assert_eq!(std::fs::read(dev.join("rdisk4")).unwrap(), vec![0u8; 8192]);
}

#[test]
fn the_test_only_door_offers_a_disk_image_and_only_a_disk_image() {
    let extra = vec![
        ("info -plist disk9", info("disk9", "Disk Image", false, "Virtual", 16 * 1024 * 1024, "Apple disk image")),
        ("list -plist disk9", listing("disk9", &[])),
    ];
    let (mut m, dev) = mac(&extra);
    m.allow_disk_image = true;
    std::fs::write(dev.join("rdisk9"), vec![0u8; 8192]).unwrap();
    let img = small_image(&dev);
    let (c, out, err) = run_cli(&m, &[img.to_str().unwrap(), "disk9"], "disk9\n", true);
    assert_eq!(c, 0, "{out}{err}");
    assert!(out.contains("verified:"));
    // the door does not open the real internal disk, nor the boot disk
    assert!(choose(&m, "disk0", 100, &Override::default()).is_err());
}

#[test]
fn full_fsync_works_on_a_plain_file() {
    let (_, dev) = mac(&[]);
    let f = std::fs::File::create(dev.join("x")).unwrap();
    full_fsync(&f).unwrap();
}

#[test]
fn whole_of_cuts_a_partition_down_to_its_disk() {
    assert_eq!(whole_of("disk0s2").as_deref(), Some("disk0"));
    assert_eq!(whole_of("disk12").as_deref(), Some("disk12"));
    assert_eq!(whole_of("sda1"), None);
    assert_eq!(whole_of("disk"), None);
}
