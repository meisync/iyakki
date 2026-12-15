//! Tests for the Windows side (F-SDK-9982) on any system: fixture structs for the disks, hand-built byte blocks for
//! what DeviceIoControl returns, and a fake [`Source`]. Nothing here calls Windows or touches a disk. Nothing was
//! run on a real Windows machine when these were written; the byte layouts follow winioctl.h.

use super::*;
use crate::cli::*;
use crate::win::*;
use std::cell::RefCell;
use std::io::Cursor;

const GIB: u64 = 1024 * 1024 * 1024;

fn vol(letter: &str, label: &str) -> VolumeFacts {
    VolumeFacts { guid_path: format!("\\\\?\\Volume{{0000-{letter}}}\\"), letters: vec![format!("{letter}:")], label: label.into(), ..Default::default() }
}

fn facts(number: u32, bus: Bus, removable: bool, gib: u64, model: &str) -> DiskFacts {
    DiskFacts { number, bus, removable_media: removable, bytes: gib * GIB, model: model.into(), partitions: vec![LayoutPart { number: 1, bytes: gib * GIB - 1024 * 1024, boot: false }], volumes: vec![vol("E", "STICK")], layout_unknown: false }
}

fn usb_stick() -> DiskFacts {
    facts(1, Bus::Usb, true, 16, "SanDisk Cruzer Blade")
}
fn system_disk() -> DiskFacts {
    let mut f = facts(0, Bus::Nvme, false, 512, "Samsung SSD 980");
    f.partitions = vec![LayoutPart { number: 1, bytes: 100 << 20, boot: true }, LayoutPart { number: 3, bytes: 500 * GIB, boot: false }];
    let mut c = vol("C", "");
    c.holds_windows = true;
    c.holds_paging = true;
    f.volumes = vec![c];
    f
}
fn pagefile_disk() -> DiskFacts {
    let mut f = facts(2, Bus::Usb, true, 64, "Fast USB SSD");
    f.volumes[0].holds_paging = true;
    f
}
fn nvme_data() -> DiskFacts {
    facts(3, Bus::Nvme, false, 1000, "WD Black")
}
fn virtual_disk() -> DiskFacts {
    facts(4, Bus::FileBackedVirtual, false, 20, "Msft Virtual Disk")
}
fn sd_in_reader() -> DiskFacts {
    facts(5, Bus::Usb, true, 32, "Generic STORAGE DEVICE")
}
fn lettered_unmounted() -> DiskFacts {
    let mut f = facts(6, Bus::Usb, true, 8, "Kingston DataTraveler");
    f.volumes = vec![vol("F", ""), VolumeFacts { guid_path: "\\\\?\\Volume{0000-nol}\\".into(), ..Default::default() }];
    f
}
fn usb_hdd_fixed() -> DiskFacts {
    facts(7, Bus::Usb, false, 2000, "WD Elements")
}

struct Fake {
    disks: Vec<DiskFacts>,
    locked: RefCell<Vec<u32>>,
    fail_lock: bool,
}

impl Source for Fake {
    fn disk_numbers(&self) -> Vec<u32> {
        self.disks.iter().map(|d| d.number).collect()
    }
    fn facts(&self, n: u32) -> Option<DiskFacts> {
        self.disks.iter().find(|d| d.number == n).cloned()
    }
    fn lock_and_dismount(&self, n: u32) -> Result<(), String> {
        if self.fail_lock {
            return Err("the volume is in use".into());
        }
        self.locked.borrow_mut().push(n);
        Ok(())
    }
}

fn machine() -> Windows<Fake> {
    Windows { src: Fake { disks: vec![system_disk(), usb_stick(), pagefile_disk(), nvme_data(), virtual_disk(), sd_in_reader(), lettered_unmounted(), usb_hdd_fixed()], locked: RefCell::new(vec![]), fail_lock: false } }
}

fn refused(p: &dyn Platform, name: &str) -> Vec<String> {
    match choose(p, name, 1 << 20, &Override::default()) {
        Ok(_) => vec![],
        Err(e) => e,
    }
}

#[test]
fn names_are_normalised_in_every_spelling_a_person_types() {
    for s in ["1", "PhysicalDrive1", "physicaldrive1", "\\\\.\\PhysicalDrive1", "//./PhysicalDrive1", " 1 ", "01"] {
        assert_eq!(normalise_name(s), "PhysicalDrive1", "{s}");
    }
    assert_eq!(normalise_name("0"), "PhysicalDrive0");
    assert_eq!(normalise_name("00"), "PhysicalDrive0");
    assert_eq!(normalise_name("PhysicalDrive12"), "PhysicalDrive12");
    assert_eq!(normalise_name("E:"), "E:");
    assert_eq!(normalise_name("C:\\"), "C:\\");
    assert_eq!(normalise_name(""), "");
    assert_eq!(number_of("PhysicalDrive7"), Some(7));
    assert_eq!(number_of("E:"), None);
    assert_eq!(machine().example_name(), "1");
}

#[test]
fn only_the_stick_the_reader_card_and_the_lettered_stick_are_offered() {
    let m = machine();
    let all = list_disks(&m);
    let offered: Vec<&str> = all.iter().filter(|(_, r)| r.is_empty()).map(|(d, _)| d.name.as_str()).collect();
    assert_eq!(offered, ["PhysicalDrive1", "PhysicalDrive5", "PhysicalDrive6"]);
}

#[test]
fn the_system_disk_is_refused_by_volume_and_by_boot_partition() {
    let m = machine();
    let r = refused(&m, "0").join("\n");
    assert!(r.contains("Windows is installed on it"), "{r}");
    // even when the volume list is empty, the boot partition alone refuses an internal disk
    let mut f = system_disk();
    f.volumes.clear();
    let h = host_refusals_of(&f);
    assert!(h.iter().any(|x| x.to_string().contains("boot partition")), "{h:?}");
}

#[test]
fn a_disk_holding_the_page_file_volume_is_refused_even_on_usb() {
    let r = refused(&machine(), "PhysicalDrive2").join("\n");
    assert!(r.contains("page file"), "{r}");
}

#[test]
fn internal_disks_virtual_disks_and_fixed_usb_drives_are_refused_with_their_reason() {
    let m = machine();
    assert!(refused(&m, "3").join("\n").contains("not a removable disk on the USB bus"));
    assert!(refused(&m, "4").join("\n").contains("never a USB stick"));
    assert!(refused(&m, "7").join("\n").contains("not a removable disk on the USB bus"));
}

#[test]
fn the_override_lifts_only_the_removable_rule_and_only_for_the_exact_name_typed_twice() {
    let m = machine();
    let ov = |a: &str, b: &str| Override { names: Some((m.normalise(a), m.normalise(b))) };
    assert!(choose(&m, "7", 1 << 20, &ov("7", "PhysicalDrive7")).is_ok());
    assert!(choose(&m, "7", 1 << 20, &ov("7", "6")).is_err());
    // the system disk, the page file disk and the virtual disk stay refused
    assert!(choose(&m, "0", 1 << 20, &ov("0", "0")).is_err());
    assert!(choose(&m, "2", 1 << 20, &ov("2", "2")).is_err());
    assert!(choose(&m, "4", 1 << 20, &ov("4", "4")).is_err());
}

#[test]
fn a_disk_that_is_too_small_or_has_no_medium_is_refused() {
    let m = machine();
    let r = choose(&m, "1", 17 * GIB, &Override::default()).unwrap_err().join("\n");
    assert!(r.contains("holds only"), "{r}");
    let mut empty = usb_stick();
    empty.bytes = 0;
    let m2 = Windows { src: Fake { disks: vec![empty], locked: RefCell::new(vec![]), fail_lock: false } };
    assert!(refused(&m2, "1").join("\n").contains("no medium"));
}

#[test]
fn partitions_unknown_disks_and_odd_names_are_refused() {
    let m = machine();
    assert!(refused(&m, "99").join("\n").contains("no whole disk named PhysicalDrive99"));
    assert!(refused(&m, "E:").join("\n").contains("no whole disk named E:"));
    assert!(refused(&m, "C:/Windows").join("\n").contains("is not a disk name"));
    assert!(refused(&m, "").join("\n").contains("is not a disk name"));
}

#[test]
fn an_unreadable_layout_on_an_internal_disk_is_refused_but_not_on_a_stick() {
    let mut d = nvme_data();
    d.layout_unknown = true;
    assert!(host_refusals_of(&d).iter().any(|x| x.to_string().contains("could not be read")));
    let mut s = usb_stick();
    s.layout_unknown = true;
    assert!(host_refusals_of(&s).is_empty());
}

#[test]
fn the_words_before_the_erase_name_the_partitions_and_the_volumes_with_their_letters() {
    let m = machine();
    let d = m.read_disk("PhysicalDrive6").unwrap();
    assert_eq!(d.node.display().to_string(), "\\\\.\\PhysicalDrive6");
    let say = describe(&d);
    assert!(say.contains("ERASE everything on \\\\.\\PhysicalDrive6"), "{say}");
    assert!(say.contains("Kingston DataTraveler"), "{say}");
    assert!(say.contains("partition 1"), "{say}");
    let vols = m.mounted_volumes(&d);
    assert_eq!(vols.len(), 2);
    assert!(vols[0].contains("F:"));
    assert!(vols[1].contains("Volume{0000-nol}"));
    let stick = m.mounted_volumes(&m.read_disk("PhysicalDrive1").unwrap());
    assert_eq!(stick, ["STICK (E:)"]);
}

#[test]
fn the_typed_confirmation_takes_the_name_or_the_device_path_and_nothing_else() {
    let m = machine();
    let d = m.read_disk("PhysicalDrive1").unwrap();
    let mut out = Vec::new();
    for ok in ["PhysicalDrive1\n", "\\\\.\\PhysicalDrive1\n"] {
        assert!(confirm(&mut Cursor::new(ok.as_bytes()), &mut out, &d, false), "{ok}");
    }
    for bad in ["1\n", "y\n", "yes\n", "PhysicalDrive0\n", "\n", ""] {
        assert!(!confirm(&mut Cursor::new(bad.as_bytes()), &mut out, &d, false), "{bad:?}");
    }
}

fn run_write(m: &Windows<Fake>, args: &[&str], typed: &str, admin: bool) -> (i32, String, String) {
    // unique per call: tests that pass the same arguments run in parallel and used to delete each other's folder (a flake seen on the merged tree)
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("iyakki-usbwrite-win-{}-{}-{}", std::process::id(), n, args.join("_").replace(['/', '\\', ':', '.'], "")));
    std::fs::create_dir_all(&dir).unwrap();
    let img = dir.join("a.img");
    std::fs::write(&img, vec![7u8; 1 << 20]).unwrap();
    let mut a: Vec<String> = vec![img.display().to_string()];
    a.extend(args.iter().map(|s| s.to_string()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = Cursor::new(typed.as_bytes().to_vec());
    let code = write_command(m, &a, &mut Io { input: &mut input, out: &mut out, err: &mut err, test_yes: false, is_admin: admin });
    let _ = std::fs::remove_dir_all(&dir);
    (code, String::from_utf8_lossy(&out).to_string(), String::from_utf8_lossy(&err).to_string())
}

#[test]
fn a_refused_disk_is_never_locked_and_a_wrong_typed_name_writes_nothing() {
    let m = machine();
    let (c, _, e) = run_write(&m, &["0"], "PhysicalDrive0\n", true);
    assert_eq!(c, 1);
    assert!(e.contains("refused PhysicalDrive0"), "{e}");
    let (c, o, e) = run_write(&m, &["1"], "nope\n", true);
    assert_eq!(c, 1);
    assert!(e.contains("not confirmed"), "{e}");
    assert!(o.contains("STICK (E:)"), "the volumes are named before the question: {o}");
    assert!(m.src.locked.borrow().is_empty(), "nothing is locked before the person confirmed");
}

#[test]
fn without_administrator_rights_the_tool_says_so_in_windows_words_and_locks_nothing() {
    let m = machine();
    let (c, _, e) = run_write(&m, &["1"], "PhysicalDrive1\n", false);
    assert_eq!(c, 1);
    assert!(e.contains("Administrator Command Prompt"), "{e}");
    assert!(!e.contains("sudo"), "{e}");
    assert!(e.contains("never asks for, types or stores a password"), "{e}");
    assert!(m.src.locked.borrow().is_empty());
}

#[test]
fn after_the_typed_name_every_volume_is_locked_and_dismounted_before_the_disk_is_opened() {
    let m = machine();
    // the disk node is not a real file here, so the open fails after the lock: that order is what is tested
    let (c, o, e) = run_write(&m, &["PhysicalDrive1"], "PhysicalDrive1\n", true);
    assert_eq!(*m.src.locked.borrow(), vec![1]);
    assert!(o.contains("unmounted PhysicalDrive1"), "{o}");
    assert_eq!(c, 1);
    assert!(e.contains("cannot open"), "{e}");
}

#[test]
fn a_volume_that_cannot_be_locked_stops_before_anything_is_written() {
    let mut m = machine();
    m.src.fail_lock = true;
    let (c, o, e) = run_write(&m, &["1"], "PhysicalDrive1\n", true);
    assert_eq!(c, 1);
    assert!(e.contains("could not unmount PhysicalDrive1: the volume is in use; nothing was written"), "{e}");
    assert!(!o.contains("writing"), "{o}");
}

#[test]
fn list_shows_node_size_model_and_the_reason_for_every_other_disk() {
    let m = machine();
    let mut out = Vec::new();
    assert_eq!(list_command(&m, &mut out), 0);
    let t = String::from_utf8(out).unwrap();
    assert!(t.contains("\\\\.\\PhysicalDrive1  16.0 GiB  SanDisk Cruzer Blade  (partition 1)"), "{t}");
    assert!(t.contains("not offered: PhysicalDrive0 (Samsung SSD 980)"), "{t}");
    assert!(t.contains("not offered: PhysicalDrive4"), "{t}");
}

// ---- byte blocks ---------------------------------------------------------------------------------------------

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn the_storage_descriptor_gives_bus_removable_flag_and_model() {
    let mut b = vec![0u8; 128];
    b[10] = 1;
    put32(&mut b, 12, 40);
    put32(&mut b, 16, 50);
    put32(&mut b, 28, 7);
    b[40..48].copy_from_slice(b"SanDisk\0");
    b[50..60].copy_from_slice(b"Ultra  \0\0\0");
    let d = parse_descriptor(&b).unwrap();
    assert_eq!(d, Descriptor { removable: true, bus: Bus::Usb, model: "SanDisk Ultra".into() });
    put32(&mut b, 28, 17);
    b[10] = 0;
    let d = parse_descriptor(&b).unwrap();
    assert_eq!((d.removable, d.bus), (false, Bus::Nvme));
    assert!(parse_descriptor(&b[..20]).is_none(), "a short block is no answer");
    assert_eq!(Bus::from_code(999), Bus::Other(999));
    assert!(Bus::from_code(14).is_virtual() && Bus::from_code(15).is_virtual() && Bus::from_code(9).is_virtual());
    assert!(!Bus::from_code(7).is_virtual());
}

fn layout_block(style: u32, parts: &[(u64, u32, u8, [u8; 16])]) -> Vec<u8> {
    let mut b = vec![0u8; 48 + 144 * parts.len()];
    put32(&mut b, 0, style);
    put32(&mut b, 4, parts.len() as u32);
    for (i, (len, num, boot, guid)) in parts.iter().enumerate() {
        let o = 48 + i * 144;
        put32(&mut b, o, style);
        put64(&mut b, o + 16, *len);
        put32(&mut b, o + 24, *num);
        if style == 1 {
            b[o + 32..o + 48].copy_from_slice(guid);
        } else {
            b[o + 33] = *boot;
        }
    }
    b
}

#[test]
fn the_drive_layout_gives_the_partitions_and_the_boot_one_on_mbr_and_on_gpt() {
    let mbr = parse_layout(&layout_block(0, &[(100 << 20, 1, 0x80, [0; 16]), (8 * GIB, 2, 0, [0; 16]), (0, 3, 0, [0; 16])])).unwrap();
    assert_eq!(mbr.len(), 2, "an empty slot is not a partition");
    assert!(mbr[0].boot && !mbr[1].boot);
    assert_eq!(mbr[1].bytes, 8 * GIB);
    let efi = [0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b];
    let gpt = parse_layout(&layout_block(1, &[(100 << 20, 1, 0, efi), (8 * GIB, 2, 0, [9; 16])])).unwrap();
    assert!(gpt[0].boot && !gpt[1].boot);
    assert!(parse_layout(&[1, 0, 0, 0, 5, 0, 0, 0]).is_none(), "a count larger than the block is no answer");
}

#[test]
fn the_volume_extents_give_every_disk_number_the_volume_sits_on() {
    let mut b = vec![0u8; 8 + 48];
    put32(&mut b, 0, 2);
    put32(&mut b, 8, 3);
    put32(&mut b, 8 + 24, 5);
    assert_eq!(parse_extents(&b), vec![3, 5]);
    assert!(parse_extents(&[]).is_empty());
}
