use super::*;
use crate::{find_data_for, find_pending, format_pending, grow_pending, list, Content, PENDING_MARKER};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

const MIB: u64 = 1 << 20;

fn entry(kind: u8, start: u32, size: u32) -> [u8; 16] {
    let mut e = [0u8; 16];
    e[4] = kind;
    e[8..12].copy_from_slice(&start.to_le_bytes());
    e[12..16].copy_from_slice(&size.to_le_bytes());
    e
}

/// The first sector of the lean image: FAT at 1 MiB (415 MB), the 1 MiB marker right behind it.
fn image_sector0() -> Vec<u8> {
    let mut s = vec![0u8; 512];
    s[446..462].copy_from_slice(&entry(0xEF, 2048, 849_920));
    s[462..478].copy_from_slice(&entry(0x83, 851_968, 2048));
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}

const GIB8: u64 = 8 * 1024 * 2048; // 8 GiB in sectors

#[test]
fn the_image_layout_with_a_blank_marker_on_a_big_stick_is_adopted() {
    assert_eq!(judge(&image_sector0(), GIB8, true, true), Verdict::Adopt { start: 851_968, sectors: 2048 });
}

#[test]
fn anything_unexpected_is_refused_and_nothing_is_adopted() {
    let ok = image_sector0();
    let r = |s: &[u8], disk: u64, removable: bool, zero: bool| matches!(judge(s, disk, removable, zero), Verdict::Refuse(_));
    assert!(r(&ok, GIB8, false, true), "an internal disk is not touched");
    assert!(r(&ok, GIB8, true, false), "a second partition with content is not blank");
    assert!(r(&ok, 851_968 + 2048 + MIN_FREE_SECTORS - 1, true, true), "less than 1 GiB behind the image");
    assert!(!r(&ok, 851_968 + 2048 + MIN_FREE_SECTORS, true, true), "exactly 1 GiB is enough");
    let mut s = ok.clone();
    s[446 + 4] = 0x07;
    assert!(r(&s, GIB8, true, true), "partition 1 is not a FAT type");
    let mut s = ok.clone();
    s[462 + 4] = 0x82;
    assert!(r(&s, GIB8, true, true), "partition 2 is not a Linux partition");
    let mut s = ok.clone();
    s[462 + 12..462 + 16].copy_from_slice(&(2049u32).to_le_bytes());
    assert!(r(&s, GIB8, true, true), "partition 2 is bigger than 1 MiB");
    let mut s = ok.clone();
    s[478..494].copy_from_slice(&entry(0x83, 900_000, 2048));
    assert!(r(&s, GIB8, true, true), "a third partition");
    let mut s = ok.clone();
    s[462 + 8..462 + 12].copy_from_slice(&(1000u32).to_le_bytes());
    assert!(r(&s, GIB8, true, true), "partition 2 overlaps partition 1");
    let mut s = ok.clone();
    s[446 + 4] = 0xEE;
    assert!(r(&s, GIB8, true, true), "a GPT disk (protective MBR) is not edited here");
    let mut s = ok.clone();
    s[510] = 0;
    assert!(r(&s, GIB8, true, true), "no MBR signature");
    assert!(r(&ok[..100], GIB8, true, true), "a short read");
    let mut s = ok;
    s[462..478].copy_from_slice(&entry(0, 0, 0));
    assert!(r(&s, GIB8, true, true), "no second partition");
}

struct Rig {
    root: PathBuf,
    roots: Roots,
}

fn rig(tag: &str) -> Rig {
    let root = std::env::temp_dir().join(format!("iyakki-stickdata-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for d in ["sys/block", "dev"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("mounts"), "").unwrap();
    let roots = Roots { sys_block: root.join("sys/block"), dev: root.join("dev"), mounts: root.join("mounts"), require_block: false };
    Rig { root, roots }
}

impl Rig {
    fn node(&self, name: &str, bytes: u64, at: &[(u64, &[u8])]) {
        let p = self.root.join("dev").join(name);
        let f = std::fs::File::create(&p).unwrap();
        f.set_len(bytes).unwrap();
        for (o, b) in at {
            f.write_all_at(b, *o).unwrap();
        }
    }
    /// A stick laid out like the lean image on a disk of `disk_mib`: `{name}` with an MBR, `{name}1` FAT, `{name}2` the blank 1 MiB marker.
    fn stick(&self, name: &str, removable: bool, disk_mib: u64, p2: &[(u64, &[u8])]) {
        let sys = self.root.join("sys/block").join(name);
        std::fs::create_dir_all(sys.join("device")).unwrap();
        std::fs::write(sys.join("size"), format!("{}\n", disk_mib * 2048)).unwrap();
        std::fs::write(sys.join("removable"), if removable { "1\n" } else { "0\n" }).unwrap();
        std::fs::write(sys.join("device/model"), "Stick\n").unwrap();
        let s0 = image_sector0();
        self.node(name, disk_mib * MIB, &[(0, &s0)]);
        for (n, start, secs, content) in [(1u32, 2048u64, 849_920u64, vec![(0u64, b"MSDOS5.0".as_slice()), (82, b"FAT32".as_slice())]), (2, 851_968, 2048, p2.to_vec())] {
            let d = sys.join(format!("{name}{n}"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("size"), format!("{secs}\n")).unwrap();
            std::fs::write(d.join("start"), format!("{start}\n")).unwrap();
            std::fs::write(d.join("partition"), format!("{n}\n")).unwrap();
            self.node(&format!("{name}{n}"), secs * 512, &content);
        }
    }
    /// Make the disk sit on a USB bus the way sysfs shows it (`/sys/block/sda -> ../devices/pci0000:00/usb1/1-1/.../block/sda`).
    fn on_usb(&self, name: &str) {
        let real = self.root.join("sys/devices/pci0000:00/usb1/1-1/host0/block").join(name);
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::rename(self.root.join("sys/block").join(name), &real).unwrap();
        std::os::unix::fs::symlink(&real, self.root.join("sys/block").join(name)).unwrap();
    }
    fn mounted(&self, dev: &str, at: &str) {
        let mut m = std::fs::read_to_string(self.root.join("mounts")).unwrap();
        m.push_str(&format!("{}/dev/{dev} {at} vfat ro 0 0\n", self.root.display()));
        std::fs::write(self.root.join("mounts"), m).unwrap();
    }
    fn read(&self, name: &str, off: u64, n: usize) -> Vec<u8> {
        let mut b = vec![0u8; n];
        std::fs::File::open(self.root.join("dev").join(name)).unwrap().read_exact_at(&mut b, off).unwrap();
        b
    }
}

fn ext4(label: &str) -> Vec<(u64, Vec<u8>)> {
    let mut l = label.as_bytes().to_vec();
    l.resize(16, 0);
    vec![(1024 + 56, vec![0x53, 0xEF]), (1024 + 120, l)]
}

#[test]
fn a_blank_marker_on_the_boot_stick_gets_the_pending_marker_and_nothing_else_changes() {
    let r = rig("adopt");
    r.stick("sda", true, 2048, &[]);
    r.mounted("sda1", "/.stage1/boot");
    let before1 = r.read("sda1", 0, 4096);
    let before0 = r.read("sda", 0, 512);
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::Stamped("sda2".into()));
    assert_eq!(&r.read("sda2", 0, 20)[..], &PENDING_MARKER[..]);
    assert_eq!(r.read("sda2", 20, 4000), vec![0u8; 4000], "only the marker is written");
    assert_eq!(r.read("sda1", 0, 4096), before1, "partition 1 is never touched");
    assert_eq!(r.read("sda", 0, 512), before0, "the table is not edited by the stamp (the stretch does that)");
    assert_eq!(list(&r.roots).iter().find(|d| d.name == "sda2").unwrap().content, Content::Pending);
    // idempotent: the second start sees the marker, writes nothing
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::NotNeeded);
}

#[test]
fn no_boot_disk_a_fixed_disk_or_a_mounted_partition_is_left_alone() {
    // 1. the first stage left no boot volume mounted: we do not know which disk is ours
    let r = rig("nobd");
    r.stick("sda", true, 2048, &[]);
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::NotNeeded);
    assert_eq!(r.read("sda2", 0, 20), vec![0u8; 20]);
    // 2. a disk that says it is not removable and is not on a USB bus (an internal disk): untouched
    let r = rig("fixed");
    r.stick("sda", false, 2048, &[]);
    r.mounted("sda1", "/.stage1/boot");
    assert!(matches!(adopt_blank_marker(&r.roots), Adoption::Refused(_)));
    assert_eq!(r.read("sda2", 0, 20), vec![0u8; 20]);
    // 3. partition 2 is in use
    let r = rig("mounted");
    r.stick("sda", true, 2048, &[]);
    r.mounted("sda1", "/.stage1/boot");
    r.mounted("sda2", "/mnt");
    assert!(matches!(adopt_blank_marker(&r.roots), Adoption::Refused(_)));
    assert_eq!(r.read("sda2", 0, 20), vec![0u8; 20]);
    // 4. a partition 2 with somebody's bytes in it, deep inside (after the first sectors)
    let r = rig("content");
    r.stick("sda", true, 2048, &[(900_000, b"x")]);
    r.mounted("sda1", "/.stage1/boot");
    assert!(matches!(adopt_blank_marker(&r.roots), Adoption::Refused(_)));
    assert_eq!(r.read("sda2", 0, 20), vec![0u8; 20]);
    // 5. a stick too small to be worth it
    let r = rig("small");
    r.stick("sda", true, 600, &[]);
    r.mounted("sda1", "/.stage1/boot");
    assert!(matches!(adopt_blank_marker(&r.roots), Adoption::Refused(_)));
}

#[test]
fn a_usb_stick_that_does_not_say_it_is_removable_is_still_a_stick() {
    // many USB sticks and SSDs (and QEMU's usb-storage) report removable=0: the USB bus counts as well
    let r = rig("usbfixed");
    r.stick("sda", false, 2048, &[]);
    r.on_usb("sda");
    r.mounted("sda1", "/.stage1/boot");
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::Stamped("sda2".into()));
    assert_eq!(&r.read("sda2", 0, 20)[..], &PENDING_MARKER[..]);
}

#[test]
fn an_existing_data_volume_is_never_replaced() {
    let r = rig("exists");
    let e = ext4("IYAKKI-DATA");
    let at: Vec<(u64, &[u8])> = e.iter().map(|(o, b)| (*o, b.as_slice())).collect();
    r.stick("sda", true, 2048, &at);
    r.mounted("sda1", "/.stage1/boot");
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::NotNeeded);
    assert_eq!(find_data_for(&r.roots, None).unwrap().name, "sda2");
}

fn mke2fs() -> Option<PathBuf> {
    ["/sbin/mke2fs", "/usr/sbin/mke2fs"].iter().map(PathBuf::from).find(|p| Path::new(p).exists())
}

#[test]
fn first_start_creates_the_volume_and_the_second_start_finds_it_and_another_stick_is_never_used() {
    let Some(mk) = mke2fs() else { return eprintln!("mke2fs not installed; skipping") };
    let r = rig("flow");
    // the other IYAKKI stick sorts first and holds a finished data volume (and its own boot volume)
    let e = ext4("IYAKKI-DATA");
    let at: Vec<(u64, &[u8])> = e.iter().map(|(o, b)| (*o, b.as_slice())).collect();
    r.stick("sda", true, 2048, &at);
    r.stick("sdb", true, 2048, &[]); // ours: blank marker
    r.mounted("sdb1", "/.stage1/boot");
    let other_before = r.read("sda2", 0, 4096);
    // the lookup before anything is done: our disk has no data volume yet, the other disk's is NOT taken
    assert!(find_data_for(&r.roots, None).is_none());
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::Stamped("sdb2".into()));
    assert_eq!(find_pending(&r.roots).unwrap().name, "sdb2");
    assert!(find_data_for(&r.roots, None).is_none(), "pending: still not the other stick's volume");
    assert!(grow_pending(&r.roots).unwrap().is_some(), "the table entry grows to the end of the disk");
    let s0 = r.read("sdb", 0, 512);
    let new_size = u32::from_le_bytes(s0[462 + 12..462 + 16].try_into().unwrap()) as u64;
    assert_eq!(851_968 + new_size, 2048 * 2048 / 2048 * 2048, "partition 2 now ends at the disk's end (2 GiB, 1 MiB aligned)");
    assert_eq!(&s0[446..462], &image_sector0()[446..462], "the entry of partition 1 is byte for byte the same");
    assert_eq!(format_pending(&r.roots, &mk), Ok(Some("sdb2".to_string())));
    assert_eq!(find_data_for(&r.roots, None).unwrap().name, "sdb2", "second start: our own volume");
    assert_eq!(adopt_blank_marker(&r.roots), Adoption::NotNeeded, "idempotent");
    assert_eq!(r.read("sda2", 0, 4096), other_before, "the other stick is not touched");
}

#[test]
fn the_reason_line_says_which_volume_and_why() {
    let r = rig("reason");
    r.stick("sda", true, 2048, &[]);
    let e = ext4("IYAKKI-DATA");
    let at: Vec<(u64, &[u8])> = e.iter().map(|(o, b)| (*o, b.as_slice())).collect();
    r.stick("sdb", true, 2048, &at);
    r.mounted("sda1", "/.stage1/boot");
    let l = data_reason(&r.roots, None, None);
    assert!(l.starts_with("data: none because"), "{l}");
    assert!(l.contains("sda") && l.contains("sdb2") && l.contains("left alone"), "names the boot disk and the volume it did not take: {l}");
    let l = data_reason(&r.roots, Some("sda2"), None);
    assert_eq!(l, "data: sda2 because it is on the same disk (sda) as the boot volume");
    let l = data_reason(&r.roots, Some("sdb2"), Some("/dev/sdb2"));
    assert_eq!(l, "data: sdb2 because the person chose it (iyakki.data=/dev/sdb2)");
    let r2 = rig("reason2");
    r2.stick("sda", true, 2048, &at);
    let l = data_reason(&r2.roots, Some("sda2"), None);
    assert!(l.starts_with("data: sda2 because") && l.contains("no boot disk"), "{l}");
}

#[test]
fn without_a_known_boot_disk_two_disks_with_data_are_ambiguous_and_none_is_taken() {
    let r = rig("amb");
    let e = ext4("IYAKKI-DATA");
    let at: Vec<(u64, &[u8])> = e.iter().map(|(o, b)| (*o, b.as_slice())).collect();
    r.stick("sda", true, 2048, &at);
    r.stick("sdb", true, 2048, &at);
    assert!(find_data_for(&r.roots, None).is_none(), "two disks, no boot disk: not guessed");
    assert_eq!(find_data_for(&r.roots, Some("/dev/sdb2")).unwrap().name, "sdb2", "the person's choice still works");
    let one = rig("amb1");
    one.stick("sda", true, 2048, &at);
    assert_eq!(find_data_for(&one.roots, None).unwrap().name, "sda2", "one volume: as before");
}
