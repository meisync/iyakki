//! The stick the installer makes must start alone (KI-7650). Real-layout tests on plain files that stand in for disks.
//!
//! On 2026-12-10 "Install to disk" was run on an HP Pavilion from a running Samsung T7 (a lean boot: the boot volume holds the loader, the
//! kernel and the 2.6 MB first-stage RAM disk and NO `boot/root.sfs`; the system is `iyakki/root/<id>/root.sfs` on the T7's data volume)
//! onto a 256 GB stick. The stick got the boot volume and a data partition without a file system and could not start: nothing on it
//! held the system. These tests build a source disk shaped like that T7 (same partition layout, the same boot files with their real
//! sizes, scaled-down volumes and a 3 MiB stand-in for the 519 MB system image), run the installer against a second file, and then run
//! the first stage's own volume choice (`iyakki_stage1::scan_volumes`) over a made-up sysfs for the new disk alone and for both disks.
//!
//! What these tests do NOT do: start a kernel. They prove what is on the disk and which volumes the first stage picks from it; that the
//! kernel mounts the squashfs through the FAT volume and the system comes up is a real-hardware (or QEMU) step.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use iyakki_storage::gpt;
use sha2::{Digest, Sha256};

use crate::fatclone::{self, tests::mini_fat, Fat32};
use crate::fatwrite::Fat32Rw;
use crate::gpt_install::{GptLayout, NAME_BOOT, NAME_DATA};
use crate::install::tests::{disk, template, tmp};
use crate::install::*;
use crate::posix::FileExt;

const GIB: u64 = 1 << 30;
/// The version the T7 ran on 2026-12-10 (its stage1.log: `root iyakki/root/0.1.0-alpha.15-1208h-2b5aa6f6/root.sfs mounted`).
const ROOT_ID: &str = "0.1.0-alpha.15-1208h-2b5aa6f6";

/// Removes a test's folder when the test ends, passed or failed (the stand-in disks are large sparse files).
struct Clean(PathBuf);

impl Drop for Clean {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pseudo(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed).wrapping_add((i >> 8) as u8)).collect()
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A FAT32 boot volume of `bytes` holding `files` (paths with folders, real long names), made with the installer's own FAT writer on a
/// hand-made empty volume.
fn boot_volume(dir: &Path, bytes: u64, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut img = mini_fat(512, 1, bytes, &[]);
    img[82..90].copy_from_slice(b"FAT32   ");
    img[66] = 0x29;
    let p = dir.join(format!("bootvol-{}.img", files.len()));
    std::fs::write(&p, &img).unwrap();
    {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&p).unwrap();
        let mut w = Fat32Rw::open(&f, 0, bytes).unwrap();
        for (path, content) in files {
            let mut parts: Vec<&str> = path.split('/').collect();
            let name = parts.pop().unwrap();
            let (d, _) = w.mkdir_p(&parts).unwrap();
            w.create_file(d, name, content.len() as u64, &mut &content[..], &mut |_| {}).unwrap();
        }
        w.flush().unwrap();
    }
    std::fs::read(&p).unwrap()
}

/// The files of the T7's boot volume as read from the stick on 2026-12-10 (`~/iyakki-work/hp-1210/new-stick-sdb2/file-list.txt`), with
/// their real sizes: the loader, the kernel, the first-stage RAM disk, and what the stick's own runs left behind. No `boot/root.sfs`.
fn t7_boot_files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("EFI/BOOT/BOOTX64.EFI", pseudo(1_036_152, 1)),
        ("EFI/BOOT/grubx64.efi", pseudo(138_784, 2)),
        ("EFI/BOOT/mmx64.efi", pseudo(873_904, 3)),
        ("EFI/IYAKKI/iyakki-mok.cer", pseudo(797, 4)),
        ("EFI/IYAKKI/README-SECURE-BOOT.txt", pseudo(952, 5)),
        ("EFI/iyakki-boot/loader.efi", pseudo(138_784, 6)),
        ("EFI/iyakki-boot/boot.cfg", pseudo(9_085, 7)),
        ("EFI/iyakki-boot/install-media", pseudo(79, 8)),
        ("EFI/iyakki-boot/last-boot.log", pseudo(8_305, 9)),
        ("boot/bzImage", pseudo(13_908_512, 10)),
        ("boot/initrd", pseudo(2_640_366, 11)),
        ("boot/iyakki-release", b"VERSION=0.1.0-alpha.14\nBUILD_DATE=2026-12-08\n".to_vec()),
        ("boot/stage1.log", pseudo(65_463, 12)),
    ]
}

/// A made-up GPT disk laid out by the installer's own layout code: BIOS boot (with GRUB's core image as the template has it), the boot
/// volume, the data partition.
fn gpt_disk(path: &Path, size: u64, boot: &[u8], data_head: &[(u64, Vec<u8>)]) -> gpt::Table {
    let g = GptLayout::new(size, 512, boot.len() as u64).unwrap();
    let table = g.table(gpt::random_guid(), [gpt::random_guid(), gpt::random_guid(), gpt::random_guid()]);
    let f = std::fs::File::create(path).unwrap();
    f.set_len(size).unwrap();
    // GRUB as the installer expects it on a GPT stick: the boot code names the core image's sector, whose first sector ends with a block list
    let mut code = vec![0u8; 440];
    for (i, b) in code.iter_mut().enumerate() {
        *b = (i % 251) as u8 + 1;
    }
    code[0x5C..0x64].copy_from_slice(&g.bios.0.to_le_bytes());
    let mut core = vec![0x5Au8; 11 * 512];
    core[488..500].fill(0);
    core[500..508].copy_from_slice(&(g.bios.0 + 1).to_le_bytes());
    core[508..510].copy_from_slice(&10u16.to_le_bytes());
    core[510..512].copy_from_slice(&0x820u16.to_le_bytes());
    f.write_all_at(&core, g.bios.0 * 512).unwrap();
    f.write_all_at(boot, g.esp.0 * 512).unwrap();
    for (off, bytes) in data_head {
        f.write_all_at(bytes, g.data.0 * 512 + off).unwrap();
    }
    let entries = table.entries_bytes();
    f.write_all_at(&entries, table.backup_entries_lba() * 512).unwrap();
    f.write_all_at(&table.header_bytes(true), table.last_lba() * 512).unwrap();
    f.write_all_at(&entries, 2 * 512).unwrap();
    f.write_all_at(&table.protective_mbr(&code, [0x11, 0x22, 0x33, 0x44]), 0).unwrap();
    f.write_all_at(&table.header_bytes(false), 512).unwrap();
    table
}

/// The 1024 bytes at offset 1024 of an ext4 volume labelled IYAKKI-DATA (what the first stage and the core read to recognise it).
fn ext4_super() -> Vec<u8> {
    let mut sb = vec![0u8; 1024];
    sb[56] = 0x53;
    sb[57] = 0xEF;
    sb[120..131].copy_from_slice(b"IYAKKI-DATA");
    sb
}

/// The source: a disk shaped like the Samsung T7 of 2026-12-10, plugged in as `sda` and running (its data volume mounted).
struct T7 {
    dir: PathBuf,
    _clean: Clean,
    dev: PathBuf,
    disk: PathBuf,
    data_mount: PathBuf,
    mounts: String,
    root: Vec<u8>,
}

fn t7(tag: &str) -> T7 {
    let dir = tmp(tag);
    let dev = dir.join("dev");
    std::fs::create_dir_all(&dev).unwrap();
    let boot = boot_volume(&dir, 64 * MIB, &t7_boot_files());
    let disk = dev.join("sda");
    gpt_disk(&disk, 256 * MIB, &boot, &[(1024, ext4_super())]);
    // the data volume as the running system sees it: mounted, holding the system image and the pointer to it
    let data_mount = dir.join("var-lib-iyakki");
    let mut root = b"hsqs".to_vec();
    root.extend(pseudo(3 * MIB as usize + 777, 42));
    std::fs::create_dir_all(data_mount.join("iyakki/root").join(ROOT_ID)).unwrap();
    std::fs::write(data_mount.join("iyakki/root").join(ROOT_ID).join("root.sfs"), &root).unwrap();
    std::fs::write(data_mount.join("iyakki/root/current"), format!("{ROOT_ID}\nsize={}\n", root.len())).unwrap();
    let mounts = format!("/dev/sda3 {} ext4 rw,relatime 0 0\n/dev/sda3 /home ext4 rw,relatime 0 0\n/dev/sda2 /.stage1/boot vfat ro,relatime 0 0\n", data_mount.display());
    T7 { _clean: Clean(dir.clone()), dir, dev, disk, data_mount, mounts, root }
}

/// The target: a sparse file standing in for the 256 GB stick (8 GiB here), listed as `sdb`.
fn target(dev: &Path, name: &str) -> (PathBuf, DiskInfo) {
    let f = dev.join(name);
    std::fs::File::create(&f).unwrap().set_len(8 * GIB).unwrap();
    let mut d = disk(name, 8);
    d.drive.path = f.display().to_string();
    d.drive.size_bytes = 8 * GIB;
    d.drive.model = "MSSU10-256GSR".into();
    d.drive.usb = true;
    d.drive.removable = true;
    d.gpt = false;
    d.table = String::new();
    d.partitions.clear();
    (f, d)
}

/// The FSInfo sector of the FAT32 volume at `off` must tell the truth: its free-cluster count is the number of free entries in the FAT
/// (counted here from the bytes, not by the writer's own code), and its next-free hint names a cluster of the volume or says "unknown".
/// This is what `fsck.fat` reports as "Free cluster summary wrong" (gate N1, 2026-12-10); checked here so that a machine without a
/// file system checker finds it too. Answers false for a volume that names no FSInfo sector at all (the hand-made source volumes of
/// these tests): such a volume claims nothing, so nothing can be wrong.
fn fsinfo_tells_the_truth(p: &Path, off: u64, what: &str) -> bool {
    let b = read_at(p, off, 512);
    let u16at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u64;
    let u32at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (bps, spc, reserved, nfats, fatsz, total, fsinfo) = (u16at(11), b[13] as u64, u16at(14), b[16] as u64, u32at(&b, 36) as u64, u32at(&b, 32) as u64, u16at(48));
    if fsinfo == 0 || fsinfo == 0xFFFF {
        return false;
    }
    let clusters = (total - reserved - nfats * fatsz) / spc;
    let fat = read_at(p, off + reserved * bps, (fatsz * bps) as usize);
    let free = (2..clusters as usize + 2).filter(|c| u32at(&fat, c * 4) & 0x0FFF_FFFF == 0).count() as u32;
    let info = read_at(p, off + fsinfo * bps, 512);
    assert_eq!((u32at(&info, 0), u32at(&info, 484)), (0x4161_5252, 0x6141_7272), "{what}: the FSInfo sector");
    assert_eq!(u32at(&info, 488), free, "{what}: FSInfo says {} free clusters, the FAT has {free} (of {clusters})", u32at(&info, 488));
    let hint = u32at(&info, 492);
    assert!(hint == 0xFFFF_FFFF || (2..clusters as u32 + 2).contains(&hint), "{what}: next-free hint {hint} is not a cluster of the volume");
    for k in 1..nfats {
        assert!(fat == read_at(p, off + (reserved + k * fatsz) * bps, fat.len()), "{what}: FAT copy {k} differs from the first");
    }
    true
}

fn read_at(p: &Path, off: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    let ok = std::fs::File::open(p).and_then(|mut f| {
        f.seek(SeekFrom::Start(off))?;
        f.read_exact(&mut b)
    });
    if ok.is_ok() { b } else { Vec::new() }
}

fn table_of(p: &Path) -> gpt::Table {
    let mut f = std::fs::File::open(p).unwrap();
    let size = f.metadata().unwrap().len();
    let parsed = gpt::read_gpt(&mut f, 512, size / 512).unwrap();
    assert!(parsed.primary_ok && parsed.backup_ok && parsed.problems.is_empty(), "{:?}", parsed.problems);
    parsed.table
}

fn part<'a>(t: &'a gpt::Table, name: &str) -> &'a gpt::Entry {
    t.entries.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no partition named {name}"))
}

/// Every file of the boot volume at `off` of `p`: long-name path (lower case) -> content.
fn boot_files(p: &Path, off: u64) -> BTreeMap<String, Vec<u8>> {
    let mut f = std::fs::File::open(p).unwrap();
    let mut fat = Fat32::open(&mut f, off).unwrap();
    let items = fat.walk_long().unwrap();
    items.iter().filter(|i| !i.dir).map(|i| (i.path.to_ascii_lowercase(), fat.read_file(i).unwrap())).collect()
}

/// A made-up machine for the first stage: `sys/class/block/...` for the given disks (name, image file) and a read of `/dev/<name>`.
struct Machine {
    sys: PathBuf,
    map: BTreeMap<String, (PathBuf, u64)>,
}

fn machine(dir: &Path, tag: &str, disks: &[(&str, &Path)]) -> Machine {
    let sys = dir.join(format!("sys-{tag}"));
    let mut map = BTreeMap::new();
    for (name, image) in disks {
        let size = std::fs::metadata(image).unwrap().len();
        let d = sys.join("class/block").join(name);
        std::fs::create_dir_all(d.join("queue")).unwrap();
        std::fs::write(d.join("size"), format!("{}\n", size / 512)).unwrap();
        std::fs::write(d.join("queue/logical_block_size"), "512\n").unwrap();
        map.insert(format!("/dev/{name}"), (image.to_path_buf(), 0));
        for e in &table_of(image).entries {
            let pn = partition_name(name, e.index);
            let pd = sys.join("class/block").join(&pn);
            std::fs::create_dir_all(&pd).unwrap();
            std::fs::write(pd.join("size"), format!("{}\n", e.sectors())).unwrap();
            std::fs::write(pd.join("partition"), format!("{}\n", e.index)).unwrap();
            map.insert(format!("/dev/{pn}"), (image.to_path_buf(), e.first_lba * 512));
        }
    }
    Machine { sys, map }
}

impl Machine {
    fn read(&self, dev: &str, off: u64, len: usize) -> Vec<u8> {
        self.map.get(dev).map_or(Vec::new(), |(p, base)| read_at(p, base + off, len))
    }
    fn uuid_of(&self, dev: &str) -> Option<String> {
        iyakki_stage1::partuuid_of(dev, &self.sys, &|d, o, l| self.read(d, o, l))
    }
    /// The install record on the boot volume the scan chose, as the first stage reads it after mounting that volume.
    fn record(&self, scan: &iyakki_stage1::Scan) -> Option<iyakki_stage1::DiskRecord> {
        let (image, off) = self.map.get(scan.boot.as_ref()?)?;
        let text = boot_files(image, *off).remove(&format!("/{}", iyakki_stage1::DISK_RECORD))?;
        iyakki_stage1::DiskRecord::parse(&String::from_utf8_lossy(&text))
    }
    /// The data volume the first stage ends up with: the scan's choice, then the install record's word.
    fn data(&self, scan: &iyakki_stage1::Scan) -> (Option<String>, Option<String>) {
        iyakki_stage1::data_by_record(self.record(scan).as_ref(), scan.boot.as_deref(), scan.data.as_deref(), &scan.datas, false, &|d| self.uuid_of(d))
    }
    fn scan(&self, bootpart: Option<&str>) -> iyakki_stage1::Scan {
        iyakki_stage1::scan_volumes(&self.sys, &|dev, off, len| self.map.get(dev).map_or(Vec::new(), |(p, base)| read_at(p, base + off, len)), true, None, bootpart)
    }
}

/// The source as the installer on the running T7 reads it.
fn t7_source(s: &T7) -> SourceInfo {
    read_source_with(&s.disk, &s.mounts).unwrap()
}

/// Install from the T7 onto a new stick `sdb`, as the Settings page does on a PC started through UEFI. Returns the stick's file.
fn install_from_t7(s: &T7) -> (PathBuf, Plan, InstallReport) {
    let source = t7_source(s);
    let (f, d) = target(&s.dev, "sdb");
    let plan = make_plan_with(&[d], "sdb", &source, &Choices { zram: "auto".into(), swapfile: "off".into(), hostname: Some("newstick".into()) }, TableChoice::Auto, true).unwrap();
    let report = execute(&plan, false, "", &mut |_| {}).unwrap();
    (f, plan, report)
}

/// What the first stage would start from on `stick` when it took `scan`'s volumes: the system image's bytes. `None`: nothing to start
/// (the failure screen of 2026-12-10). The order is the first stage's own (`candidates`): the data volume's roots, then the seed image
/// on the boot volume.
fn system_the_first_stage_finds(stick: &Path, scan: &iyakki_stage1::Scan, m: &Machine) -> Option<Vec<u8>> {
    use iyakki_stage1::{candidates, Kind, Volume, SEED_IMAGE};
    let boot = scan.boot.as_ref()?;
    let (image, off) = m.map.get(boot)?;
    assert_eq!(image, stick, "the boot volume must be the stick's own");
    // no data volume on a new stick, so no pointer files: only the seed can be a candidate
    let list = candidates(None, None, &|_| None, true);
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].volume, list[0].kind, list[0].path.as_str()), (Volume::Boot, Kind::Image, SEED_IMAGE));
    boot_files(image, *off).remove(&format!("/{SEED_IMAGE}"))
}

#[test]
fn a_stick_installed_from_a_running_lean_stick_holds_the_system_and_starts_alone_with_its_own_volumes() {
    use_real_ram_disk_sizes();
    let s = t7("alone");
    let (stick, plan, report) = install_from_t7(&s);
    // the partitions of 2026-12-10: BIOS boot, the boot volume, the data partition
    let t = table_of(&stick);
    assert_eq!(t.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["IYAKKI-BIOS", "IYAKKI-BOOT", "IYAKKI-DATA"]);
    let (boot, data) = (part(&t, NAME_BOOT), part(&t, NAME_DATA));
    assert!(fsinfo_tells_the_truth(&stick, boot.first_lba * 512, "the new stick's boot volume"), "the rebuilt boot volume has an FSInfo sector");
    // (a) the stick alone in the computer; the loader names the partition it started from, as the HP's loader did
    let bootpart = gpt::guid_to_string(&boot.guid).to_ascii_lowercase();
    let m = machine(&s.dir, "alone", &[("sda", &stick)]);
    let scan = m.scan(Some(&bootpart));
    assert_eq!(scan.boot.as_deref(), Some("/dev/sda2"), "{:?}", scan.report);
    assert_eq!(scan.pick, iyakki_stage1::BootPick::Loader { dev: "/dev/sda2".into(), partuuid: bootpart.clone() }, "the first stage works out the same PARTUUID as the table holds");
    assert_eq!(scan.data, None, "the data volume is made on the first start: {:?}", scan.report);
    // THE failure of 2026-12-10: with no data volume the system can only come from the boot volume, and there was none
    let system = system_the_first_stage_finds(&stick, &scan, &m);
    assert!(system.is_some(), "the new stick holds no system the first stage can start (boot/root.sfs is missing): this is the HP stick of 2026-12-10");
    assert_eq!(sha(&system.unwrap()), sha(&s.root), "the system image on the new stick is byte for byte the one the T7 runs");
    // everything else the start needs is there, as on the source; what the T7's own runs left behind is not copied
    let (src_files, new_files) = (boot_files(&s.disk, part(&table_of(&s.disk), NAME_BOOT).first_lba * 512), boot_files(&stick, boot.first_lba * 512));
    for (path, content) in &src_files {
        if path == "/boot/stage1.log" {
            assert!(!new_files.contains_key(path), "the T7's own start log is not part of a new disk");
            continue;
        }
        assert_eq!(new_files.get(path).map(|c| sha(c)), Some(sha(content)), "{path}");
    }
    for need in ["/efi/boot/bootx64.efi", "/efi/iyakki-boot/loader.efi", "/efi/iyakki-boot/boot.cfg", "/boot/bzimage", "/boot/initrd", "/boot/root.sfs"] {
        assert!(new_files.contains_key(need), "{need} in {:?}", new_files.keys().collect::<Vec<_>>());
    }
    // the data partition carries the marker and the choices: the first start formats it (the core's own rule finds it, see below)
    let head = read_at(&stick, data.first_lba * 512, 65536);
    assert_eq!(iyakki_storage::classify(&head), iyakki_storage::Content::Pending);
    let conf = String::from_utf8_lossy(&head[iyakki_storage::PENDING_CONF_OFFSET as usize..]).to_string();
    assert!(conf.starts_with(iyakki_storage::PENDING_CONF_MAGIC) && conf.contains("hostname=newstick"), "{}", &conf[..80]);
    // the install record on the new boot volume (owner guidance 2026-12-10): which partition of THIS disk is its data volume, and where
    // the system is, so the first stage does not have to guess
    assert_eq!((DISK_RECORD, DISK_RECORD_MAGIC), (iyakki_stage1::DISK_RECORD, iyakki_stage1::DISK_RECORD_MAGIC), "the installer and the first stage agree on the record's place and first line");
    let rec = m.record(&scan).expect("boot/iyakki-disk.txt is on the new boot volume and the first stage can read it");
    assert_eq!(rec.data_partuuid, Some(gpt::guid_to_string(&data.guid).to_ascii_lowercase()));
    assert_eq!((rec.data_partition, rec.data_label.as_deref()), (Some(3), Some("IYAKKI-DATA")));
    assert_eq!((rec.system.as_deref(), rec.system_bytes, rec.system_sha256, rec.system_id.as_deref()), (Some("boot/root.sfs"), Some(s.root.len() as u64), Some(sha(&s.root)), Some(ROOT_ID)));
    let (d, line) = m.data(&scan);
    assert_eq!(d, None, "first start: the named partition is still to be formatted");
    assert!(line.is_some_and(|l| l.contains("not a data volume yet")));
    assert!(report.checks.iter().any(|l| l.contains("install record")), "{:?}", report.checks);
    // the installer said what it did and what it checked
    assert!(matches!(plan.source.system, SourceSystem::OnData { .. }), "{:?}", plan.source.system);
    assert!(report.checks.iter().any(|l| l.contains("boot/root.sfs") && l.contains("checksum")), "{:?}", report.checks);
    assert!(report.checks.iter().any(|l| l.contains("data partition")), "{:?}", report.checks);
}

#[test]
fn with_the_source_stick_still_plugged_in_the_new_stick_starts_from_its_own_volumes_not_the_sources() {
    use_real_ram_disk_sizes();
    let s = t7("both");
    let (stick, _, _) = install_from_t7(&s);
    let t = table_of(&stick);
    let bootpart = gpt::guid_to_string(&part(&t, NAME_BOOT).guid).to_ascii_lowercase();
    // (b) both in the computer, in both orders (on the HP the T7 was sda and the new stick sdb)
    for (t7_name, new_name) in [("sda", "sdb"), ("sdb", "sda")] {
        let m = machine(&s.dir, &format!("both-{new_name}"), &[(t7_name, &s.disk), (new_name, &stick)]);
        let scan = m.scan(Some(&bootpart));
        assert_eq!(scan.boot, Some(format!("/dev/{new_name}2")), "new stick as {new_name}: {:?}", scan.report);
        assert_eq!(scan.boots.len(), 2, "both boot volumes are seen: {:?}", scan.boots);
        assert_eq!(scan.datas, [format!("/dev/{t7_name}3")], "the T7's data volume is seen");
        assert_eq!(scan.data, None, "and NOT taken: on 2026-12-10 the new stick ran the T7's system and accounts");
        let said = iyakki_stage1::choice_lines(scan.boot.as_deref(), scan.data.as_deref(), &scan.boots, &scan.datas, None);
        assert!(said[0].contains("left alone"), "{said:?}");
        let system = system_the_first_stage_finds(&stick, &scan, &m);
        assert_eq!(system.map(|b| sha(&b)), Some(sha(&s.root)), "the new stick's own system image");
    }
    // after the first start has formatted the new stick's data partition: the record names it and the first stage takes exactly it,
    // in both orders, with the T7's data volume in the computer
    let data_off = part(&t, NAME_DATA).first_lba * 512;
    std::fs::OpenOptions::new().write(true).open(&stick).unwrap().write_all_at(&ext4_super(), data_off + 1024).unwrap();
    for (t7_name, new_name) in [("sda", "sdb"), ("sdb", "sda")] {
        let m = machine(&s.dir, &format!("later-{new_name}"), &[(t7_name, &s.disk), (new_name, &stick)]);
        let scan = m.scan(Some(&bootpart));
        assert_eq!(scan.datas.len(), 2, "{:?}", scan.report);
        let (d, line) = m.data(&scan);
        assert_eq!(d, Some(format!("/dev/{new_name}3")), "the new stick's own data volume");
        assert!(line.is_some_and(|l| l.contains("install record")), "the log says the record named it");
    }
    std::fs::OpenOptions::new().write(true).open(&stick).unwrap().write_all_at(&vec![0u8; 1024], data_off + 1024).unwrap();
    // the core's rule for the first start (iyakki-storage): started from the new stick (its boot volume at /.stage1/boot), the partition
    // to format is the new stick's, and the T7's data volume is not this system's
    let roots = storage_roots(&s.dir, &[("sda", &s.disk), ("sdb", &stick)], "sdb2");
    assert_eq!(iyakki_storage::find_pending(&roots).map(|d| d.name), Some("sdb3".to_string()));
    assert_eq!(iyakki_storage::find_data_with_cmdline(&roots, None, "").map(|d| d.name), None);
}

/// The same machine as the core sees it (`/sys/block`, device nodes as files holding the start of each partition, the mount table with
/// the first stage's boot volume).
fn storage_roots(dir: &Path, disks: &[(&str, &Path)], stage1_boot: &str) -> iyakki_storage::Roots {
    let base = dir.join("core");
    let (sys, dev) = (base.join("sys/block"), base.join("dev"));
    std::fs::create_dir_all(&dev).unwrap();
    for (name, image) in disks {
        let d = sys.join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("size"), format!("{}\n", std::fs::metadata(image).unwrap().len() / 512)).unwrap();
        std::fs::write(d.join("removable"), "1\n").unwrap();
        std::fs::write(dev.join(name), read_at(image, 0, 65536)).unwrap();
        for e in &table_of(image).entries {
            let pn = partition_name(name, e.index);
            std::fs::create_dir_all(d.join(&pn)).unwrap();
            std::fs::write(d.join(&pn).join("size"), format!("{}\n", e.sectors())).unwrap();
            std::fs::write(d.join(&pn).join("partition"), format!("{}\n", e.index)).unwrap();
            std::fs::write(dev.join(&pn), read_at(image, e.first_lba * 512, 65536)).unwrap();
        }
    }
    let mounts = base.join("mounts");
    std::fs::write(&mounts, format!("{} /.stage1/boot vfat ro 0 0\n", dev.join(stage1_boot).display())).unwrap();
    iyakki_storage::Roots { sys_block: sys, dev, mounts, require_block: false }
}

#[test]
fn the_plan_says_what_the_new_disk_will_hold_before_anything_is_erased() {
    use_real_ram_disk_sizes();
    let s = t7("plan");
    let source = t7_source(&s);
    assert_eq!(source.system, SourceSystem::OnData { file: s.data_mount.join("iyakki/root").join(ROOT_ID).join("root.sfs"), id: ROOT_ID.into(), bytes: s.root.len() as u64 });
    let (f, d) = target(&s.dev, "sdb");
    let plan = make_plan_with(&[d], "sdb", &source, &Choices::default(), TableChoice::Auto, true).unwrap();
    let text = plan.render();
    for want in ["What the new disk will hold", "boot/root.sfs", ROOT_ID, "copied from", "NOT copied", "formatted on the first start", "self-check"] {
        assert!(text.contains(want), "\"{want}\" is missing from the plan:\n{text}");
    }
    // the boot volume is planned big enough for the start files and the system image
    let g = plan.gpt.as_ref().expect("a stick that carries the system gets the GPT layout");
    assert!(g.bytes(g.esp.1) >= 64 * MIB + s.root.len() as u64, "{} bytes", g.bytes(g.esp.1));
    // planning wrote nothing
    assert!(read_at(&f, 0, MIB as usize).iter().all(|b| *b == 0));
}

#[test]
fn a_source_whose_system_cannot_be_copied_is_refused_in_plain_words_before_anything_is_erased() {
    use_real_ram_disk_sizes();
    let s = t7("refuse");
    let (f, d) = target(&s.dev, "sdb");
    let untouched = |why: &str| assert!(read_at(&f, 0, 4 * MIB as usize).iter().all(|b| *b == 0), "{why}: the target was written to");
    let plan = |src: &SourceInfo, table: TableChoice| make_plan_with(&[d.clone()], "sdb", src, &Choices::default(), table, true);
    // 1. the data volume is not mounted (another disk than the running one, or an image file): the system cannot be read
    let not_mounted = read_source_with(&s.disk, "").unwrap();
    assert!(matches!(not_mounted.system, SourceSystem::Missing(_)), "{:?}", not_mounted.system);
    let e = plan(&not_mounted, TableChoice::Auto).unwrap_err();
    assert!(e.contains("could not start") && e.contains("Nothing was written"), "{e}");
    untouched("not mounted");
    // 2. the system is an extracted tree, not an image
    std::fs::remove_file(s.data_mount.join("iyakki/root").join(ROOT_ID).join("root.sfs")).unwrap();
    std::fs::create_dir_all(s.data_mount.join("iyakki/root").join(ROOT_ID).join("tree/sbin")).unwrap();
    let tree = t7_source(&s);
    let e = plan(&tree, TableChoice::Auto).unwrap_err();
    assert!(matches!(tree.system, SourceSystem::Missing(_)) && e.contains("extracted") && e.contains("Nothing was written"), "{e}");
    // 3. no pointer at all
    std::fs::remove_file(s.data_mount.join("iyakki/root/current")).unwrap();
    let e = plan(&t7_source(&s), TableChoice::Auto).unwrap_err();
    assert!(e.contains("iyakki/root/current") && e.contains("Nothing was written"), "{e}");
    untouched("no pointer");
    // 4. a layered system on the data volume
    let s2 = t7("refuse-layers");
    std::fs::create_dir_all(s2.data_mount.join("iyakki/layers")).unwrap();
    std::fs::write(s2.data_mount.join("iyakki/layers/current.json"), "{}").unwrap();
    let e = plan(&t7_source(&s2), TableChoice::Auto).unwrap_err();
    assert!(e.contains("layers") && e.contains("Nothing was written"), "{e}");
    // 5. the classic MBR table cannot carry it: said so, and Auto chooses GPT by itself
    let s3 = t7("refuse-mbr");
    let e = plan(&t7_source(&s3), TableChoice::Mbr).unwrap_err();
    assert!(e.contains("GPT"), "{e}");
    let auto_bios = make_plan_with(&[d.clone()], "sdb", &t7_source(&s3), &Choices::default(), TableChoice::Auto, false).unwrap();
    assert_eq!(auto_bios.table, TableKind::Gpt, "{}", auto_bios.table_why);
    untouched("mbr");
}

#[test]
fn the_self_check_fails_loudly_on_a_disk_the_old_installer_would_have_made_and_on_damage() {
    use_real_ram_disk_sizes();
    let s = t7("selfcheck");
    let (stick, plan, _) = install_from_t7(&s);
    let carried = sha(&s.root);
    // a good disk passes, also when asked again
    let lines = self_check(&plan, Some(&carried)).unwrap();
    assert!(lines.len() >= 3, "{lines:?}");
    // 1. the old installer's disk: the boot volume copied as it is (no system on it), the marker in the data partition
    let (old_stick, old_d) = target(&s.dev, "sdc");
    let mut old_source = t7_source(&s);
    old_source.system = SourceSystem::Unknown("as the installer of 2026-12-10 saw it".into());
    let old_plan = make_plan_with(&[old_d], "sdc", &old_source, &Choices::default(), TableChoice::Auto, true).unwrap();
    execute(&old_plan, false, "", &mut |_| {}).unwrap();
    let judged = Plan { source: t7_source(&s), ..old_plan.clone() };
    let e = self_check(&judged, Some(&carried)).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("boot/root.sfs") && e.contains("Do not boot this disk"), "{e}");
    let _ = old_stick;
    // 2. the system image damaged on the way (one flipped byte inside it)
    let t = table_of(&stick);
    let boot_off = part(&t, NAME_BOOT).first_lba * 512;
    let at = {
        let mut f = std::fs::File::open(&stick).unwrap();
        let mut fat = Fat32::open(&mut f, boot_off).unwrap();
        let item = fat.walk_long().unwrap().into_iter().find(|i| i.path.eq_ignore_ascii_case("/boot/root.sfs")).unwrap();
        fat.offset_of(&item).unwrap() + 4096
    };
    let f = std::fs::OpenOptions::new().read(true).write(true).open(&stick).unwrap();
    let mut b = [0u8; 1];
    f.read_exact_at(&mut b, at).unwrap();
    f.write_all_at(&[b[0] ^ 0xFF], at).unwrap();
    let e = self_check(&plan, Some(&carried)).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("checksum"), "{e}");
    f.write_all_at(&b, at).unwrap();
    assert!(self_check(&plan, Some(&carried)).is_ok(), "repaired");
    // 3. the data partition's marker gone: the first start would not make the data volume (KI-3940)
    let data_off = part(&t, NAME_DATA).first_lba * 512;
    let keep = read_at(&stick, data_off, 32);
    f.write_all_at(&[0u8; 32], data_off).unwrap();
    let e = self_check(&plan, Some(&carried)).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("data partition"), "{e}");
    f.write_all_at(&keep, data_off).unwrap();
    // 3b. the install record changed so that it names another partition than the table holds
    let rec_at = {
        let mut f = std::fs::File::open(&stick).unwrap();
        let mut fat = Fat32::open(&mut f, boot_off).unwrap();
        let item = fat.walk_long().unwrap().into_iter().find(|i| i.path.eq_ignore_ascii_case("/boot/iyakki-disk.txt")).expect("the install record");
        fat.offset_of(&item).unwrap()
    };
    let rec_bytes = read_at(&stick, rec_at, 64);
    let at_uuid = rec_at + String::from_utf8_lossy(&rec_bytes).find("data-partuuid=").expect("the record starts with the data partition") as u64 + 14;
    let mut c = [0u8; 1];
    f.read_exact_at(&mut c, at_uuid).unwrap();
    f.write_all_at(&[if c[0] == b'0' { b'1' } else { b'0' }], at_uuid).unwrap();
    let e = self_check(&plan, Some(&carried)).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("install record"), "{e}");
    f.write_all_at(&c, at_uuid).unwrap();
    assert!(self_check(&plan, Some(&carried)).is_ok(), "repaired");
    // 4. a start file missing (the kernel's first byte of its directory entry is not checked here: the whole boot volume zeroed is)
    f.write_all_at(&vec![0u8; 512], boot_off).unwrap();
    let e = self_check(&plan, Some(&carried)).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("boot volume"), "{e}");
}

/// A template shaped like the full image (the whole system inside `boot/initrd`) and one like the lean image with its seed
/// (`boot/root.sfs` beside the small RAM disk): both start by themselves once copied, so nothing is carried.
fn template_of(dir: &Path, name: &str, files: &[(&str, Vec<u8>)], fat_bytes: u64) -> PathBuf {
    let fat = boot_volume(dir, fat_bytes, files);
    let path = dir.join(name);
    let mut t = template(&path);
    let p1_sectors = (fat.len() / 512) as u32;
    let p2_start = 2048 + p1_sectors;
    t[446 + 12..446 + 16].copy_from_slice(&p1_sectors.to_le_bytes());
    t[462 + 8..462 + 12].copy_from_slice(&p2_start.to_le_bytes());
    t.truncate(2048 * 512);
    t.extend_from_slice(&fat);
    t.resize((p2_start as usize + 2048) * 512, 0);
    std::fs::write(&path, &t).unwrap();
    path
}

#[test]
fn a_disk_installed_from_the_full_image_or_from_the_lean_image_with_its_seed_also_passes_the_same_checks() {
    use_real_ram_disk_sizes();
    let dir = tmp("fullseed");
    let _clean = Clean(dir.clone());
    let dev = dir.join("dev");
    std::fs::create_dir_all(&dev).unwrap();
    // the full image: boot/initrd IS the system (33 MiB stands in for a few hundred MB)
    let full = template_of(&dir, "full.img", &[("EFI/BOOT/BOOTX64.EFI", pseudo(100_000, 1)), ("boot/bzImage", pseudo(1_000_000, 2)), ("boot/initrd", pseudo(33 * MIB as usize, 3))], 80 * MIB);
    // the lean image: the small RAM disk and the seed
    let seed = template_of(&dir, "lean.img", &[("EFI/BOOT/BOOTX64.EFI", pseudo(100_000, 1)), ("boot/bzImage", pseudo(1_000_000, 2)), ("boot/initrd", pseudo(2_640_366, 3)), ("boot/root.sfs", pseudo(5 * MIB as usize, 4))], 64 * MIB);
    for (image, name, table) in [(&full, "sdb", TableChoice::Gpt), (&seed, "sdc", TableChoice::Gpt), (&full, "sdd", TableChoice::Mbr), (&seed, "sde", TableChoice::Mbr)] {
        let source = read_source_with(image, "").unwrap();
        match (image == &full, &source.system) {
            (true, SourceSystem::FullRamDisk { initrd_bytes }) => assert_eq!(*initrd_bytes, 33 * MIB),
            (false, SourceSystem::SeedOnBoot { what, bytes }) => assert!(what.contains("root.sfs") && *bytes == 5 * MIB, "{what} {bytes}"),
            other => panic!("{}: {other:?}", image.display()),
        }
        let (stick, d) = target(&dev, name);
        let plan = make_plan_with(&[d], name, &source, &Choices::default(), table, true).unwrap();
        assert!(plan.render().contains("What the new disk will hold"), "{}", plan.render());
        let report = execute(&plan, false, "", &mut |_| {}).unwrap();
        assert!(report.checks.iter().any(|l| l.contains("boot volume")) && report.checks.iter().any(|l| l.contains("data partition")), "{:?}", report.checks);
        assert!(report.checks.iter().any(|l| l.contains("install record")), "{:?}", report.checks);
        // the system is on the new disk where its start looks for it
        let boot_off = match table {
            TableChoice::Mbr => 2048 * 512,
            _ => part(&table_of(&stick), NAME_BOOT).first_lba * 512,
        };
        fsinfo_tells_the_truth(&stick, boot_off, &format!("{name} boot volume"));
        let files = boot_files(&stick, boot_off);
        let rec = iyakki_stage1::DiskRecord::parse(&String::from_utf8_lossy(files.get("/boot/iyakki-disk.txt").expect("the install record"))).unwrap();
        assert_eq!(rec.data_partition, Some(if table == TableChoice::Mbr { 2 } else { 3 }));
        assert!(rec.data_partuuid.is_some(), "{rec:?}");
        if image == &full {
            assert_eq!(rec.system.as_deref(), Some("boot/initrd"));
            assert_eq!(files.get("/boot/initrd").map(|b| b.len() as u64), Some(33 * MIB));
        } else {
            assert_eq!(files.get("/boot/root.sfs").map(|b| sha(b)), Some(sha(&pseudo(5 * MIB as usize, 4))));
        }
    }
}

#[test]
fn the_boot_volume_can_be_rebuilt_bigger_with_4_kib_clusters_and_a_file_system_checker_accepts_the_result() {
    let dir = tmp("geom");
    let _clean = Clean(dir.clone());
    let src = boot_volume(&dir, 64 * MIB, &t7_boot_files());
    let mut cur = std::io::Cursor::new(src.clone());
    let mut fat = Fat32::open(&mut cur, 0).unwrap();
    let mut out = Vec::new();
    fatclone::clone_to_geom(&mut fat, 512, 8, 300 * MIB, "IYAKKI-BOOT", 0x1234_5678, &mut fatclone::Unchanged, &mut |b| {
        out.extend_from_slice(b);
        Ok(())
    })
    .unwrap();
    assert_eq!(out.len() as u64, 300 * MIB);
    assert_eq!((u16::from_le_bytes([out[11], out[12]]), out[13]), (512, 8), "512-byte sectors, 8 per cluster");
    let p = dir.join("rebuilt.img");
    std::fs::write(&p, &out).unwrap();
    assert!(fsinfo_tells_the_truth(&p, 0, "the rebuilt volume"), "a rebuilt volume has an FSInfo sector");
    let (a, b) = (boot_files(&dir.join("bootvol-13.img"), 0), boot_files(&p, 0));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (k, v) in &a {
        assert_eq!(sha(v), sha(&b[k]), "{k}");
    }
    // the installer's own writer adds the system image to it, as the install does
    {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&p).unwrap();
        let mut w = Fat32Rw::open(&f, 0, 300 * MIB).unwrap();
        let (d, existed) = w.mkdir_p(&["boot"]).unwrap();
        assert!(existed);
        let root = pseudo(40 * MIB as usize, 9);
        w.create_file(d, "root.sfs", root.len() as u64, &mut &root[..], &mut |_| {}).unwrap();
        w.flush().unwrap();
        assert_eq!(boot_files(&p, 0).get("/boot/root.sfs").map(|x| sha(x)), Some(sha(&root)));
    }
    // the summary sector still tells the truth after the writer added 40 MiB (the gate's fsck.fat: "Free cluster summary wrong")
    assert!(fsinfo_tells_the_truth(&p, 0, "the rebuilt volume with the system image added"));
    // an independent checker, when this machine has one (fsck_msdos on macOS, fsck.fat on Linux): it must find nothing wrong
    let mut ran = None;
    for (tool, args) in [("fsck.fat", vec!["-n"]), ("fsck_msdos", vec!["-n"])] {
        if let Ok(o) = std::process::Command::new(tool).args(&args).arg(&p).output() {
            let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            assert!(o.status.success(), "{tool} found a fault in the rebuilt boot volume:\n{text}");
            ran = Some(tool);
            break;
        }
    }
    eprintln!("file system checker run on the rebuilt boot volume: {}", ran.unwrap_or("NONE on this machine (not checked)"));
}

// ------------------------------------------------------------------ a system that is a set of layers on the source's data volume (F-INST-32)

/// A T7 whose system is a layer set on its data volume (`iyakki/layers/current.json`, files `iyakki/layers/<name>-<12 hex>.sfs`): three layers
/// of made-up squashfs bytes. Returns the T7 and, per layer, its file name and bytes.
fn layered_t7(tag: &str) -> (T7, Vec<(String, Vec<u8>)>) {
    use iyakki_stage1::layers::{Layer, LayerSet};
    let s = t7(tag);
    let dir = s.data_mount.join("iyakki/layers");
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = Vec::new();
    let mut layers = Vec::new();
    for (i, name) in ["base", "core", "ui"].iter().enumerate() {
        let mut bytes = b"hsqs".to_vec();
        bytes.extend(pseudo(MIB as usize + 100 * i + 13, 60 + i as u8));
        let mut l = Layer { name: (*name).into(), volume: "data".into(), path: String::new(), sha256: sha(&bytes), size: bytes.len() as u64, provides: BTreeMap::new(), requires: BTreeMap::new(), optional: false };
        l.path = format!("iyakki/layers/{}", l.file_name());
        std::fs::write(s.data_mount.join(&l.path), &bytes).unwrap();
        files.push((l.file_name(), bytes));
        layers.push(l);
    }
    let set = LayerSet { schema: 1, release: "0.1.0-test".into(), layers };
    std::fs::write(dir.join("current.json"), serde_json::to_string_pretty(&set).unwrap()).unwrap();
    (s, files)
}

#[test]
fn a_layered_source_is_planned_with_its_layers_named_and_nothing_written() {
    use_real_ram_disk_sizes();
    let (s, files) = layered_t7("layers-plan");
    let source = t7_source(&s);
    assert!(matches!(&source.system, SourceSystem::LayersOnData { files, .. } if files.len() == 3), "{:?}", source.system);
    let (f, d) = target(&s.dev, "sdb");
    let plan = make_plan_with(&[d], "sdb", &source, &Choices::default(), TableChoice::Auto, true).unwrap();
    let text = plan.render();
    for want in ["boot/layers.json", "boot/layers/", "base", "core", "ui", "NOT copied"] {
        assert!(text.contains(want), "\"{want}\" is missing from the plan:\n{text}");
    }
    let total: u64 = files.iter().map(|(_, b)| b.len() as u64).sum();
    let g = plan.gpt.as_ref().expect("a stick that carries the system gets the GPT layout");
    assert!(g.bytes(g.esp.1) >= 64 * MIB + total, "{} bytes", g.bytes(g.esp.1));
    assert!(read_at(&f, 0, MIB as usize).iter().all(|b| *b == 0), "planning wrote nothing");
}

#[test]
fn installing_from_a_layered_source_puts_the_layers_on_the_new_boot_volume_as_the_seed_and_the_self_check_reads_them_back() {
    use iyakki_stage1::layers::LayerSet;
    use_real_ram_disk_sizes();
    let (s, files) = layered_t7("layers-install");
    let source = t7_source(&s);
    let (stick, d) = target(&s.dev, "sdb");
    let plan = make_plan_with(&[d], "sdb", &source, &Choices { zram: "auto".into(), swapfile: "off".into(), hostname: Some("newstick".into()) }, TableChoice::Auto, true).unwrap();
    let report = execute(&plan, false, "", &mut |_| {}).unwrap();
    let t = table_of(&stick);
    let boot_off = part(&t, NAME_BOOT).first_lba * 512;
    let mut on_disk = boot_files(&stick, boot_off);
    // the seed manifest is the first stage's own format, every layer on the boot volume now, and each file is the source's bytes
    let manifest = String::from_utf8(on_disk.remove("/boot/layers.json").expect("boot/layers.json is on the new disk")).unwrap();
    let set = LayerSet::parse(&manifest).expect("the first stage reads the seed manifest");
    assert_eq!(set.layers.len(), 3);
    for l in &set.layers {
        assert_eq!(l.volume, "boot", "{}", l.name);
        assert!(l.path.starts_with("boot/layers/"), "{}", l.path);
        let want = &files.iter().find(|(n, _)| *n == l.file_name()).expect("a layer of the source").1;
        assert_eq!(on_disk.get(&format!("/{}", l.path)), Some(want), "{} on the new boot volume is the source's file", l.path);
    }
    // the install record names the seed and the self-check passed inside execute; asked again it still does
    let rec = String::from_utf8(on_disk.remove("/boot/iyakki-disk.txt").expect("the install record")).unwrap();
    assert!(rec.contains("system=boot/layers.json"), "{rec}");
    let lines = self_check(&plan, None).unwrap();
    assert!(lines.iter().any(|l| l.contains("layers") && l.contains("checksum")), "{lines:?}");
    assert!(report.checks.iter().any(|l| l.contains("layers")), "the install ran the self-check: {:?}", report.checks);
    assert!(fsinfo_tells_the_truth(&stick, boot_off, "boot volume with layers"));
    // damage in one carried layer is found, loudly, and named
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&stick).unwrap();
    let at = {
        let mut r = std::fs::File::open(&stick).unwrap();
        let mut fat = Fat32::open(&mut r, boot_off).unwrap();
        let all = fat.walk_long().unwrap();
        let paths: Vec<String> = all.iter().map(|i| i.path.clone()).collect();
        let item = all.into_iter().find(|i| i.path.to_ascii_lowercase().starts_with("/boot/layers/core-")).unwrap_or_else(|| panic!("the core layer is not among {paths:?}"));
        fat.offset_of(&item).unwrap() + 100
    };
    let b = read_at(&stick, at, 1);
    f.write_all_at(&[b[0] ^ 0xFF], at).unwrap();
    let e = self_check(&plan, None).unwrap_err();
    assert!(e.contains("self-check FAILED") && e.contains("core") && e.contains("checksum"), "{e}");
    f.write_all_at(&b, at).unwrap();
    assert!(self_check(&plan, None).is_ok(), "repaired");
}

#[test]
fn a_layered_source_that_cannot_be_copied_whole_is_refused_before_anything_is_erased() {
    use_real_ram_disk_sizes();
    // 1. a layer file missing on the data volume
    let (s, files) = layered_t7("layers-missing");
    let (stick, d) = target(&s.dev, "sdb");
    std::fs::remove_file(s.data_mount.join("iyakki/layers").join(&files[1].0)).unwrap();
    let src = t7_source(&s);
    assert!(matches!(src.system, SourceSystem::Missing(_)), "{:?}", src.system);
    let e = make_plan_with(&[d.clone()], "sdb", &src, &Choices::default(), TableChoice::Auto, true).unwrap_err();
    assert!(e.contains("core") && e.contains("Nothing was written"), "{e}");
    assert!(read_at(&stick, 0, 4 * MIB as usize).iter().all(|b| *b == 0), "the target was written to");
    // 2. a layer file that is not the one the manifest names (same size, one changed byte): planned, but stopped before the first byte is written
    let (s2, files2) = layered_t7("layers-sum");
    let (stick2, d2) = target(&s2.dev, "sdb");
    let p = s2.data_mount.join("iyakki/layers").join(&files2[2].0);
    let mut b = std::fs::read(&p).unwrap();
    b[200] ^= 1;
    std::fs::write(&p, b).unwrap();
    let src2 = t7_source(&s2);
    let plan2 = make_plan_with(&[d2], "sdb", &src2, &Choices::default(), TableChoice::Auto, true).unwrap();
    let e = execute(&plan2, false, "", &mut |_| {}).unwrap_err();
    assert!(e.contains("ui") && e.contains("checksum") && e.contains("Nothing was written"), "{e}");
    assert!(read_at(&stick2, 0, 4 * MIB as usize).iter().all(|b| *b == 0), "the target was written to");
    // 3. a manifest that is not a layer set
    let (s3, _) = layered_t7("layers-junk");
    std::fs::write(s3.data_mount.join("iyakki/layers/current.json"), "{}").unwrap();
    let src3 = t7_source(&s3);
    assert!(matches!(src3.system, SourceSystem::Missing(_)), "{:?}", src3.system);
}

#[test]
fn the_disk_planner_refuses_a_source_whose_system_is_on_its_data_volume_and_says_which_commands_carry_it() {
    // F-INST-33: install next to another system, reuse partitions and `iyakki-usb --plan` copy the boot volume only; they stop before any plan is made
    use_real_ram_disk_sizes();
    let (layered, _) = layered_t7("planner-layers");
    let e = crate::apply::source_spec(&t7_source(&layered)).unwrap_err();
    assert!(e.contains("set of layers") && e.contains("planner") && e.contains("Install to disk") && e.contains("iyakki-usb install") && e.contains("Nothing was written"), "{e}");
    let single = t7("planner-root");
    let e = crate::apply::source_spec(&t7_source(&single)).unwrap_err();
    assert!(e.contains("data volume") && e.contains("planner") && e.contains("Nothing was written"), "{e}");
}
