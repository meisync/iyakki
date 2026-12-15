//! Tests of the volume scan on made-up disks, of the failure screen's promise, and of the source id (KI-7650, KI-7651, KI-7652).
use super::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn tmp(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("iyakki-s1scan-{}-{tag}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A FAT32 boot sector with a label, as the scan reads it.
fn fat_sector(label: &str) -> Vec<u8> {
    let mut s = vec![0u8; 512];
    s[11..13].copy_from_slice(&512u16.to_le_bytes());
    s[13] = 8;
    s[36..40].copy_from_slice(&1000u32.to_le_bytes());
    let mut l = [b' '; 11];
    l[..label.len()].copy_from_slice(label.as_bytes());
    s[71..82].copy_from_slice(&l);
    s[82..90].copy_from_slice(b"FAT32   ");
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}

/// The 1024 bytes at offset 1024 of an ext4 volume with a label.
fn ext_super(label: &str) -> Vec<u8> {
    let mut sb = vec![0u8; 1024];
    sb[56] = 0x53;
    sb[57] = 0xEF;
    sb[120..120 + label.len()].copy_from_slice(label.as_bytes());
    sb
}

/// An MBR sector 0 with a disk signature (its PARTUUIDs are `<signature>-<partition number>`).
fn mbr(sig: u32) -> Vec<u8> {
    let mut s = vec![0u8; 512];
    s[440..444].copy_from_slice(&sig.to_le_bytes());
    s[446 + 4] = 0x83;
    s[510] = 0x55;
    s[511] = 0xAA;
    s
}

/// A made-up machine: `sysfs/class/block/<name>/{size,partition}` and what a read of each device gives.
struct Machine {
    sys: PathBuf,
    data: BTreeMap<String, BTreeMap<u64, Vec<u8>>>,
}

impl Machine {
    fn new(tag: &str) -> Machine {
        Machine { sys: tmp(tag), data: BTreeMap::new() }
    }
    fn dev(&mut self, name: &str, sectors: u64, partition: Option<u32>, content: &[(u64, Vec<u8>)]) {
        let d = self.sys.join("class/block").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("size"), format!("{sectors}\n")).unwrap();
        if let Some(n) = partition {
            std::fs::write(d.join("partition"), format!("{n}\n")).unwrap();
        }
        self.data.insert(format!("/dev/{name}"), content.iter().cloned().collect());
    }
    fn read(&self, dev: &str, off: u64, len: usize) -> Vec<u8> {
        let Some(d) = self.data.get(dev) else { return Vec::new() };
        match d.get(&off) {
            Some(b) => {
                let mut v = b.clone();
                v.resize(len, 0);
                v
            }
            None => vec![0u8; len],
        }
    }
    fn scan(&self, bootpart: Option<&str>) -> Scan {
        scan_volumes(&self.sys, &|d, o, l| self.read(d, o, l), true, None, bootpart)
    }
}

/// The HP Pavilion of 2026-12-10 with both sticks in: the Samsung T7 (boot volume, data volume with the system) and the new stick the
/// installer made (boot volume, a third partition without a file system). `t7_first`: the T7 is `sda` (as in diag-two-sticks.txt).
fn two_sticks(t7_first: bool) -> (Machine, &'static str, &'static str) {
    let mut m = Machine::new("two");
    let (t7, new) = if t7_first { ("sda", "sdb") } else { ("sdb", "sda") };
    m.dev(t7, 1_953_525_168, None, &[(0, mbr(0x1111_aaaa))]);
    m.dev(&format!("{t7}1"), 2048, Some(1), &[]);
    m.dev(&format!("{t7}2"), 1_048_576, Some(2), &[(0, fat_sector("IYAKKI-BOOT"))]);
    m.dev(&format!("{t7}3"), 1_952_000_000, Some(3), &[(1024, ext_super("IYAKKI-DATA"))]);
    m.dev(new, 500_118_192, None, &[(0, mbr(0x2222_bbbb))]);
    m.dev(&format!("{new}1"), 2048, Some(1), &[]);
    m.dev(&format!("{new}2"), 1_048_576, Some(2), &[(0, fat_sector("IYAKKI-BOOT"))]);
    m.dev(&format!("{new}3"), 499_000_000, Some(3), &[]);
    (m, t7, new)
}

#[test]
fn started_from_the_new_stick_with_the_t7_also_plugged_in_the_scan_takes_the_new_sticks_volumes_only() {
    for t7_first in [true, false] {
        let (m, t7, new) = two_sticks(t7_first);
        // the loader names the partition it started from: the new stick's boot volume
        let s = m.scan(Some("2222bbbb-02"));
        assert_eq!(s.boot.as_deref(), Some(format!("/dev/{new}2").as_str()), "T7 first: {t7_first}: {:?}", s.report);
        assert_eq!(s.pick, BootPick::Loader { dev: format!("/dev/{new}2"), partuuid: "2222bbbb-02".into() });
        assert_eq!(s.data, None, "the new stick has no data volume yet; the T7's is NOT taken (it was on 2026-12-10)");
        assert_eq!(s.datas, [format!("/dev/{t7}3")]);
        let lines = choice_lines(s.boot.as_deref(), s.data.as_deref(), &s.boots, &s.datas, None);
        assert!(lines[0].contains("left alone") && lines[0].contains(&format!("{t7}3")), "{lines:?}");
        // and started from the T7, the T7's own
        let s = m.scan(Some("1111aaaa-02"));
        assert_eq!((s.boot.as_deref(), s.data.as_deref()), (Some(format!("/dev/{t7}2").as_str()), Some(format!("/dev/{t7}3").as_str())));
    }
}

#[test]
fn without_the_loaders_word_the_first_disk_in_name_order_wins_which_is_what_the_stale_first_stage_of_2026_12_08_did() {
    // the image of 2026-12-08 carried a first stage that did not read iyakki.bootpart= (KI-7652): with the T7 as sda it took the T7's
    // boot and data volumes although the firmware had started the new stick. This pins that behaviour to "no loader word" only.
    let (m, t7, _new) = two_sticks(true);
    let s = m.scan(None);
    assert_eq!((s.boot.as_deref(), s.data.as_deref()), (Some(format!("/dev/{t7}2").as_str()), Some(format!("/dev/{t7}3").as_str())));
    assert!(matches!(s.pick, BootPick::Order { .. }));
    let said = boot_lines(&s.pick, &s.boots, &|_| None);
    assert!(said.iter().any(|l| l.contains("cannot tell which one the computer started from")), "{said:?}");
}

#[test]
fn the_new_stick_alone_as_the_installer_left_it_on_2026_12_10_has_a_boot_volume_and_no_data_volume() {
    let mut m = Machine::new("alone");
    m.dev("sda", 500_118_192, None, &[(0, mbr(0x2222_bbbb))]);
    m.dev("sda1", 2048, Some(1), &[]);
    m.dev("sda2", 1_048_576, Some(2), &[(0, fat_sector("IYAKKI-BOOT"))]);
    m.dev("sda3", 499_000_000, Some(3), &[]);
    let s = m.scan(Some("2222bbbb-02"));
    assert_eq!((s.boot.as_deref(), s.data.as_deref()), (Some("/dev/sda2"), None));
    // the same words as boot/stage1.log on the real stick
    assert_eq!(s.report, ["sda 238.5 GB no known file system", "sda1 1 MB no known file system", "sda2 512 MB FAT \"IYAKKI-BOOT\"", "sda3 237.9 GB no known file system"]);
    // with no data volume the only root left is the seed on the boot volume: the stick of 2026-12-10 had none, so it could not start
    let c = candidates(None, None, &|_| None, true);
    assert_eq!(c, [Candidate { volume: Volume::Boot, kind: Kind::Image, path: SEED_IMAGE.to_string(), size: None }]);
}

#[test]
fn the_failure_screen_promises_the_full_boot_only_where_one_exists() {
    // the HP stick of 2026-12-10: the loader alone (no GRUB menu), the small RAM disk as boot/initrd, nothing else
    let hp = fallback_of(true, false, false, true, false, false);
    assert_eq!(hp, Fallback::None);
    let lines = failure_lines("no usable system root on the drive", hp, 30);
    let all = lines.join("\n");
    assert!(!all.contains("uses the full boot by itself"), "a drive with no full boot must not be promised one:\n{all}");
    assert!(all.contains("no other way to start") && all.contains("restarting does not fix it"), "{all}");
    assert!(all.contains("cannot start: no usable system root") && all.contains("restarts by itself in 30 seconds") && all.contains("iyakki.stage1=shell"), "{all}");
    // GRUB's menu with a full RAM disk beside the lean one: the promise is true and stays
    let grub = fallback_of(true, true, true, true, false, false);
    assert_eq!(grub, Fallback::GrubFull);
    assert!(failure_lines("x", grub, 30).join("\n").contains("The next start uses the full boot by itself (the entry named IYAKKI)"));
    // GRUB's menu but no full RAM disk (boot/initrd IS the lean one), and a volume that is not mounted: nothing to fall back to
    assert_eq!(fallback_of(true, true, false, true, false, false), Fallback::None);
    assert_eq!(fallback_of(false, true, true, true, false, false), Fallback::None);
    // a Raspberry Pi volume: the full RAM disk when it is there
    assert_eq!(fallback_of(true, false, false, false, true, true), Fallback::PiFull);
    assert_eq!(fallback_of(true, false, false, false, true, false), Fallback::None);
    assert!(failure_lines("x", Fallback::PiFull, 30).join("\n").contains("reads the full RAM disk by itself"));
    assert!(NO_SYSTEM_HINT.contains("Install to disk") && NO_SYSTEM_HINT.contains("not the system itself"));
}

/// The same hash as `build.rs` and `dist/buildroot/stage1-source-id.py`.
fn source_id(dir: &Path) -> String {
    let mut files: Vec<(String, PathBuf)> = vec![("Cargo.toml".to_string(), dir.join("Cargo.toml"))];
    for e in std::fs::read_dir(dir.join("src")).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".rs") {
            files.push((format!("src/{name}"), e.path()));
        }
    }
    files.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, path) in &files {
        eat(name.as_bytes());
        eat(&[0]);
        eat(&std::fs::read(path).unwrap());
        eat(&[0]);
    }
    format!("{h:016x}")
}

#[test]
fn the_program_carries_the_id_of_its_own_source_and_the_image_builds_script_works_out_the_same_id() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let id = source_id(dir);
    assert_eq!(SOURCE_ID_LINE, format!("iyakki-stage1-source-id={id}"), "build.rs and the source on disk disagree");
    // the script the image build uses (python3 is a tool the image build needs anyway); a machine without python3 cannot run this part
    let script = dir.join("../../dist/buildroot/stage1-source-id.py");
    assert!(script.is_file(), "{} is missing: the image build cannot check which first stage it packs", script.display());
    match std::process::Command::new("python3").arg("-I").arg(&script).arg(dir).output() {
        Ok(o) => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), id, "the script and build.rs must agree");
        }
        Err(e) => panic!("python3 could not be run ({e}); the image build needs it"),
    }
}

#[test]
fn the_install_record_is_read_and_anything_else_is_not_a_record() {
    let text = "iyakki-disk-record 1\n# written by the IYAKKI installer\ndata-partuuid=6BBA4164-4571-4847-A4A0-01199CD2E42F\ndata-partition=3\ndata-label=IYAKKI-DATA\nsystem=boot/root.sfs\nsystem-bytes=544247808\nsystem-sha256=AB12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12\nsystem-id=0.1.0-alpha.15-1208h-2b5aa6f6\nfuture-key=x\n";
    let r = DiskRecord::parse(text).unwrap();
    assert_eq!(r.data_partuuid.as_deref(), Some("6bba4164-4571-4847-a4a0-01199cd2e42f"), "lower case, as Linux prints it");
    assert_eq!((r.data_partition, r.data_label.as_deref(), r.system.as_deref(), r.system_bytes), (Some(3), Some("IYAKKI-DATA"), Some("boot/root.sfs"), Some(544_247_808)));
    assert_eq!(r.system_sha256.as_deref().map(str::len), Some(64));
    assert_eq!(r.system_id.as_deref(), Some("0.1.0-alpha.15-1208h-2b5aa6f6"));
    assert_eq!(DiskRecord::parse("something else\ndata-partuuid=6bba4164-4571-4847-a4a0-01199cd2e42f\n"), None);
    assert_eq!(DiskRecord::parse(""), None);
    let odd = DiskRecord::parse("iyakki-disk-record 1\ndata-partuuid=/dev/sdb3\ndata-partition=0\nsystem=../../etc\n").unwrap();
    assert_eq!(odd, DiskRecord::default(), "values that are not what they should be are dropped");
    assert_eq!(DISK_RECORD, "boot/iyakki-disk.txt");
}

#[test]
fn the_install_record_names_the_data_partition_of_its_own_disk_and_never_brings_in_another_disks() {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let rec = DiskRecord { data_partuuid: Some("2222bbbb-03".into()), data_partition: Some(3), ..Default::default() };
    let uuid = |d: &str| match d {
        "/dev/sda3" => Some("1111aaaa-03".to_string()),
        "/dev/sdb3" => Some("2222bbbb-03".to_string()),
        "/dev/sdb4" => Some("2222bbbb-04".to_string()),
        _ => None,
    };
    // first start of the new stick (sdb) beside the T7 (sda): its own partition is not formatted yet, so no data volume; the T7's stays out
    let (d, line) = data_by_record(Some(&rec), Some("/dev/sdb2"), None, &v(&["/dev/sda3"]), false, &uuid);
    assert_eq!(d, None);
    let line = line.expect("the log says what the record named");
    assert!(line.contains("2222bbbb-03") && line.contains("not a data volume yet") && line.contains("no other disk"), "{line}");
    // later starts: the named partition is the data volume, whatever else is on the disk or in the computer
    let (d, line) = data_by_record(Some(&rec), Some("/dev/sdb2"), Some("/dev/sdb4"), &v(&["/dev/sda3", "/dev/sdb4", "/dev/sdb3"]), false, &uuid);
    assert_eq!(d.as_deref(), Some("/dev/sdb3"), "the partition the record names, not the first data volume of the disk");
    assert!(line.unwrap().contains("because the install record on the boot volume names it"));
    // a record that names a partition of ANOTHER disk's number space is never followed off the boot disk
    let foreign = DiskRecord { data_partuuid: Some("1111aaaa-03".into()), ..Default::default() };
    let (d, _) = data_by_record(Some(&foreign), Some("/dev/sdb2"), None, &v(&["/dev/sda3"]), false, &uuid);
    assert_eq!(d, None, "sda3 carries that PARTUUID but is not on the boot disk sdb");
    // the named partition is gone but the disk has another data volume: that one of the same disk, and the log says so
    let (d, line) = data_by_record(Some(&rec), Some("/dev/sdb2"), Some("/dev/sdb4"), &v(&["/dev/sdb4"]), false, &uuid);
    assert_eq!(d.as_deref(), Some("/dev/sdb4"));
    assert!(line.unwrap().contains("using sdb4 of the same disk"));
    // no record, a record without a partition, or the person's own choice: the scan's answer stands and nothing is said
    assert_eq!(data_by_record(None, Some("/dev/sdb2"), Some("/dev/sdb3"), &v(&["/dev/sdb3"]), false, &uuid), (Some("/dev/sdb3".to_string()), None));
    assert_eq!(data_by_record(Some(&DiskRecord::default()), Some("/dev/sdb2"), None, &v(&["/dev/sda3"]), false, &uuid), (None, None));
    assert_eq!(data_by_record(Some(&rec), Some("/dev/sdb2"), Some("/dev/sda3"), &v(&["/dev/sda3"]), true, &uuid), (Some("/dev/sda3".to_string()), None), "iyakki.data= is the person's word");
}
