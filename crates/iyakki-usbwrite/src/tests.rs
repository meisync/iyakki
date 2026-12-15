//! Tests with fake devices: a sysfs tree in a temp folder and a regular file as the disk (F-SDK-9935).
//! No real disk is touched by any test.

use super::*;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

pub(crate) fn tmp_dir() -> PathBuf {
    tmp()
}

fn tmp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("iyakki-usbwrite-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

pub(crate) struct Fake {
    root: PathBuf,
    mounts: String,
}

impl Fake {
    pub(crate) fn new() -> Fake {
        let root = tmp();
        fs::create_dir_all(root.join("sys/block")).unwrap();
        fs::create_dir_all(root.join("dev")).unwrap();
        Fake { root, mounts: String::new() }
    }
    /// Add a disk. `bus` is the folder name the device sits under (usb1 or pci0000): the entry in sys/block is a
    /// symlink into it, as the real sysfs does, so the USB test looks at the resolved path.
    fn disk(&self, name: &str, bus: &str, removable: bool, sectors: u64, model: &str, parts: &[(&str, u64)]) {
        let real = self.root.join("devices").join(bus).join("block").join(name);
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("removable"), if removable { "1\n" } else { "0\n" }).unwrap();
        fs::write(real.join("size"), format!("{sectors}\n")).unwrap();
        fs::create_dir_all(real.join("device")).unwrap();
        fs::write(real.join("device/model"), format!("{model}   \n")).unwrap();
        for (p, s) in parts {
            fs::create_dir_all(real.join(p)).unwrap();
            fs::write(real.join(p).join("partition"), "1\n").unwrap();
            fs::write(real.join(p).join("size"), format!("{s}\n")).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, self.root.join("sys/block").join(name)).unwrap();
        fs::write(self.root.join("dev").join(name), vec![0u8; (sectors * 512) as usize]).unwrap();
    }
    pub(crate) fn stick(&self, name: &str, sectors: u64) {
        self.disk(name, "usb1", true, sectors, "Fake Stick", &[]);
    }
    pub(crate) fn env(&self) -> Env {
        Env { sys_block: self.root.join("sys/block"), dev: self.root.join("dev"), mounts: self.mounts.clone() }
    }
}

fn names(v: &[(Disk, Vec<Refusal>)]) -> Vec<String> {
    v.iter().map(|(d, _)| d.name.clone()).collect()
}

pub(crate) fn image_file(dir: &Path, bytes: &[u8]) -> PathBuf {
    let p = dir.join("lean.img");
    fs::write(&p, bytes).unwrap();
    p
}

pub(crate) fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + 7) % 251) as u8).collect()
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn a_removable_usb_stick_is_listed_with_model_size_and_partitions() {
    let f = Fake::new();
    f.disk("sdb", "usb1", true, 2048, "Cruzer", &[("sdb1", 1024), ("sdb2", 512)]);
    let l = list_disks(&f.env());
    assert_eq!(names(&l), vec!["sdb"]);
    let d = &l[0].0;
    assert_eq!(d.model, "Cruzer");
    assert_eq!(d.bytes, 2048 * 512);
    assert!(d.removable && d.usb);
    assert_eq!(d.partitions.len(), 2);
    assert_eq!(d.partitions[0], Partition { name: "sdb1".into(), bytes: 1024 * 512 });
    assert!(l[0].1.is_empty(), "a plain stick has no refusal: {:?}", l[0].1);
}

#[test]
fn the_disk_holding_the_root_filesystem_is_refused_even_if_it_claims_removable_usb() {
    let mut f = Fake::new();
    f.disk("sda", "usb1", true, 2048, "Boot", &[("sda1", 1024), ("sda2", 512)]);
    f.mounts = "/dev/sda2 / ext4 rw 0 0\n/dev/sda1 /boot/efi vfat rw 0 0\n".into();
    let l = list_disks(&f.env());
    assert!(l[0].1.iter().any(|r| matches!(r, Refusal::Mounted(_))), "{:?}", l[0].1);
    assert!(choose(&f.env(), "sda", 100, &Override::default()).is_err());
}

#[test]
fn a_stick_with_a_mounted_partition_is_refused_and_a_longer_name_is_not_confused() {
    let mut f = Fake::new();
    f.stick("sdb", 2048);
    f.disk("sdba", "usb1", true, 2048, "Other", &[]);
    f.mounts = "/dev/sdb1 /media/x vfat rw 0 0\n".into();
    let l = list_disks(&f.env());
    let sdb = l.iter().find(|(d, _)| d.name == "sdb").unwrap();
    let sdba = l.iter().find(|(d, _)| d.name == "sdba").unwrap();
    assert!(sdb.1.iter().any(|r| matches!(r, Refusal::Mounted(m) if m.contains("/dev/sdb1"))));
    assert!(sdba.1.is_empty(), "sdba is not a partition of sdb");
}

#[test]
fn nvme_style_partition_names_count_as_the_disk_being_mounted() {
    let mut f = Fake::new();
    f.disk("nvme0n1", "usb1", true, 2048, "Odd", &[]);
    f.mounts = "/dev/nvme0n1p2 / ext4 rw 0 0\n".into();
    let l = list_disks(&f.env());
    assert!(l[0].1.iter().any(|r| matches!(r, Refusal::Mounted(_))));
}

#[test]
fn swap_counts_as_in_use() {
    let mut f = Fake::new();
    f.stick("sdb", 2048);
    f.mounts = "Filename Type Size Used Priority\n/dev/sdb1 partition 1000 0 -2\n".into();
    assert!(list_disks(&f.env())[0].1.iter().any(|r| matches!(r, Refusal::Mounted(_))));
}

#[test]
fn loop_device_mapper_ram_and_friends_are_virtual_and_never_overridable() {
    let f = Fake::new();
    for n in ["loop0", "dm-0", "ram0", "zram0", "md0", "nbd0"] {
        f.disk(n, "usb1", true, 2048, "V", &[]);
    }
    let l = list_disks(&f.env());
    assert_eq!(l.len(), 6);
    for (d, r) in &l {
        assert!(r.contains(&Refusal::Virtual), "{} should be virtual", d.name);
        let ov = Override { names: Some((d.name.clone(), d.name.clone())) };
        assert!(choose(&f.env(), &d.name, 100, &ov).is_err(), "{} must not be overridable", d.name);
    }
}

#[test]
fn a_non_removable_or_non_usb_disk_is_refused_unless_the_name_is_typed_twice() {
    let f = Fake::new();
    f.disk("sdc", "pci0000", false, 2048, "Internal", &[]);
    f.disk("sdd", "pci0000", true, 2048, "Removable but SATA", &[]);
    let env = f.env();
    for n in ["sdc", "sdd"] {
        assert!(choose(&env, n, 100, &Override::default()).is_err());
        let once_wrong = Override { names: Some((n.into(), "sdx".into())) };
        assert!(choose(&env, n, 100, &once_wrong).is_err(), "two different names do not count");
        let other = Override { names: Some(("sdq".into(), "sdq".into())) };
        assert!(choose(&env, n, 100, &other).is_err(), "the override must name this disk");
        let twice = Override { names: Some((n.into(), n.into())) };
        assert_eq!(choose(&env, n, 100, &twice).unwrap().name, n);
    }
}

#[test]
fn the_override_does_not_lift_a_mounted_disk() {
    let mut f = Fake::new();
    f.disk("sdc", "pci0000", false, 2048, "Internal", &[]);
    f.mounts = "/dev/sdc1 /home ext4 rw 0 0\n".into();
    let ov = Override { names: Some(("sdc".into(), "sdc".into())) };
    let e = choose(&f.env(), "sdc", 100, &ov).unwrap_err();
    assert!(e.iter().any(|s| s.contains("mounted")), "{e:?}");
}

#[test]
fn a_disk_with_another_device_on_top_is_refused() {
    let f = Fake::new();
    f.stick("sdb", 2048);
    let holders = f.root.join("devices/usb1/block/sdb/holders");
    fs::create_dir_all(holders.join("dm-3")).unwrap();
    assert!(list_disks(&f.env())[0].1.iter().any(|r| matches!(r, Refusal::InUse(_))));
}

#[test]
fn a_disk_without_a_medium_is_refused() {
    let f = Fake::new();
    f.stick("sdb", 0);
    assert!(list_disks(&f.env())[0].1.contains(&Refusal::NoMedium));
}

#[test]
fn an_image_larger_than_the_disk_is_refused_with_both_sizes_in_the_words() {
    let f = Fake::new();
    f.stick("sdb", 8); // 4096 bytes
    let e = choose(&f.env(), "sdb", 5000, &Override::default()).unwrap_err();
    assert!(e.iter().any(|s| s.contains("5000") && s.contains("4096")), "{e:?}");
    assert!(choose(&f.env(), "sdb", 4096, &Override::default()).is_ok(), "an exact fit is fine");
}

#[test]
fn choose_accepts_the_path_form_and_reports_an_unknown_name() {
    let f = Fake::new();
    f.stick("sdb", 2048);
    assert_eq!(choose(&f.env(), "/dev/sdb", 10, &Override::default()).unwrap().name, "sdb");
    let e = choose(&f.env(), "sdz", 10, &Override::default()).unwrap_err();
    assert!(e[0].contains("sdz"));
    assert!(choose(&f.env(), "../etc", 10, &Override::default()).is_err());
}

#[test]
fn a_partition_name_is_not_a_disk() {
    let f = Fake::new();
    f.disk("sdb", "usb1", true, 2048, "S", &[("sdb1", 1024)]);
    assert!(choose(&f.env(), "sdb1", 10, &Override::default()).is_err());
}

#[test]
fn describe_names_the_model_size_and_every_partition_and_says_erased() {
    let f = Fake::new();
    f.disk("sdb", "usb1", true, 2048, "Cruzer", &[("sdb1", 1024)]);
    let d = list_disks(&f.env())[0].0.clone();
    let t = describe(&d);
    assert!(t.contains("Cruzer") && t.contains("sdb") && t.contains("sdb1"), "{t}");
    assert!(t.to_lowercase().contains("erase"), "{t}");
}

fn a_disk() -> Disk {
    Disk { name: "sdb".into(), node: PathBuf::from("/dev/sdb"), bytes: 1, model: "m".into(), removable: true, usb: true, partitions: vec![] }
}

#[test]
fn confirm_needs_the_exact_device_name_and_nothing_else() {
    let d = a_disk();
    for (typed, ok) in [("sdb\n", true), ("/dev/sdb\n", true), ("  sdb \n", true), ("yes\n", false), ("y\n", false), ("sdc\n", false), ("SDB\n", false), ("\n", false), ("", false)] {
        let mut out = Vec::new();
        assert_eq!(confirm(&mut Cursor::new(typed.as_bytes()), &mut out, &d, false), ok, "typed {typed:?}");
    }
}

#[test]
fn the_test_door_skips_the_question_only_when_asked() {
    let d = a_disk();
    let mut out = Vec::new();
    assert!(confirm(&mut Cursor::new(&b""[..]), &mut out, &d, true));
    assert!(!confirm(&mut Cursor::new(&b""[..]), &mut out, &d, false));
}

#[test]
fn a_raw_image_is_measured_with_its_size_and_sha256() {
    let dir = tmp();
    let bytes = pattern(10_000);
    let info = measure(&image_file(&dir, &bytes)).unwrap();
    assert_eq!(info.bytes, 10_000);
    assert_eq!(info.sha256, sha(&bytes));
    assert!(!info.compressed);
}

#[test]
fn a_zstd_image_is_opened_and_measured_by_its_decompressed_bytes() {
    let dir = tmp();
    let bytes = pattern(50_000);
    let z = ruzstd::encoding::compress_to_vec(&bytes[..], ruzstd::encoding::CompressionLevel::Fastest);
    let p = dir.join("lean.img.zst");
    fs::write(&p, z).unwrap();
    let info = measure(&p).unwrap();
    assert_eq!(info.bytes, 50_000);
    assert_eq!(info.sha256, sha(&bytes));
    assert!(info.compressed);
}

#[test]
fn an_xz_image_is_refused_in_words_and_a_missing_one_too() {
    let dir = tmp();
    let p = dir.join("lean.img.xz");
    fs::write(&p, [0xFD, b'7', b'z', b'X', b'Z', 0, 1, 2]).unwrap();
    let e = measure(&p).unwrap_err();
    assert!(e.contains("xz") && e.contains("decompress"), "{e}");
    assert!(measure(&dir.join("nope.img")).unwrap_err().contains("nope.img"));
    fs::write(dir.join("empty.img"), b"").unwrap();
    assert!(measure(&dir.join("empty.img")).is_err(), "an empty image is not an image");
}

#[test]
fn write_stream_copies_every_byte_in_blocks_and_reports_progress_in_plain_lines() {
    let bytes = pattern(10_000);
    let mut out = Vec::new();
    let mut lines = Vec::new();
    let n = write_stream(&mut Cursor::new(bytes.clone()), &mut out, 10_000, 1000, &mut |l| lines.push(l)).unwrap();
    assert_eq!(n, 10_000);
    assert_eq!(out, bytes);
    assert!(lines.iter().any(|l| l.contains("10%")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("50%")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("100%")), "{lines:?}");
    assert!(lines.len() <= 12, "one line per ten percent, not per block: {lines:?}");
    assert!(lines.iter().all(|l| !l.contains('\r') && !l.contains('\x1b')), "plain lines only");
}

#[test]
fn write_stream_fails_when_the_sink_refuses_bytes_and_when_the_image_is_shorter_than_measured() {
    struct Full;
    impl Write for Full {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(std::io::ErrorKind::Other, "no space left"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let e = write_stream(&mut Cursor::new(pattern(100)), &mut Full, 100, 10, &mut |_| {}).unwrap_err();
    assert!(e.contains("no space left"), "{e}");
    let mut out = Vec::new();
    let e = write_stream(&mut Cursor::new(pattern(50)), &mut out, 100, 10, &mut |_| {}).unwrap_err();
    assert!(e.contains("50") && e.contains("100"), "{e}");
}

fn chosen(f: &Fake, name: &str, image_len: u64) -> Disk {
    choose(&f.env(), name, image_len, &Override::default()).unwrap()
}

#[test]
fn a_full_run_writes_the_fake_disk_and_says_verified() {
    let f = Fake::new();
    f.stick("sdb", 64); // 32768 bytes
    let dir = tmp();
    let bytes = pattern(20_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let disk = chosen(&f, "sdb", info.bytes);
    let mut lines = Vec::new();
    run_write(&img, &disk, &info, &mut |l| lines.push(l)).unwrap();
    let on_disk = fs::read(&disk.node).unwrap();
    assert_eq!(&on_disk[..20_000], &bytes[..]);
    assert_eq!(on_disk.len(), 32768, "the fake disk keeps its size");
    assert!(lines.last().unwrap().contains("verified"), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("100%")));
}

#[test]
fn a_zstd_image_is_written_decompressed() {
    let f = Fake::new();
    f.stick("sdb", 256);
    let dir = tmp();
    let bytes = pattern(70_000);
    let p = dir.join("lean.img.zst");
    fs::write(&p, ruzstd::encoding::compress_to_vec(&bytes[..], ruzstd::encoding::CompressionLevel::Fastest)).unwrap();
    let info = measure(&p).unwrap();
    let disk = chosen(&f, "sdb", info.bytes);
    run_write(&p, &disk, &info, &mut |_| {}).unwrap();
    assert_eq!(&fs::read(&disk.node).unwrap()[..70_000], &bytes[..]);
}

#[test]
fn verify_passes_on_a_good_disk_and_fails_loudly_with_the_offset_on_a_corrupted_one() {
    let dir = tmp();
    let bytes = pattern(30_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let disk = dir.join("disk");
    let mut raw = bytes.clone();
    raw.extend(vec![0u8; 1000]);
    fs::write(&disk, &raw).unwrap();
    let mut lines = Vec::new();
    verify(&img, &disk, &info, 4096, &mut |l| lines.push(l)).unwrap();
    assert!(lines.iter().any(|l| l.contains("verified")), "{lines:?}");
    // flip one byte
    raw[12_345] ^= 0xFF;
    fs::write(&disk, &raw).unwrap();
    let e = verify(&img, &disk, &info, 4096, &mut |_| {}).unwrap_err();
    assert!(e.contains("12345"), "the first differing offset is named: {e}");
    assert!(e.to_lowercase().contains("mismatch") || e.to_lowercase().contains("differ"), "{e}");
}

#[test]
fn verify_fails_when_the_disk_is_shorter_than_the_image() {
    let dir = tmp();
    let bytes = pattern(10_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let disk = dir.join("disk");
    fs::write(&disk, &bytes[..6000]).unwrap();
    let e = verify(&img, &disk, &info, 4096, &mut |_| {}).unwrap_err();
    assert!(e.contains("6000"), "{e}");
}

#[test]
fn verify_detects_an_image_that_changed_after_it_was_measured() {
    let dir = tmp();
    let bytes = pattern(10_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let disk = dir.join("disk");
    fs::write(&disk, &bytes).unwrap();
    let mut other = bytes.clone();
    other[9_999] ^= 1;
    fs::write(&img, &other).unwrap(); // image replaced behind our back
    let e = verify(&img, &disk, &info, 4096, &mut |_| {}).unwrap_err();
    assert!(e.contains("changed") || e.contains("SHA-256"), "{e}");
}

#[test]
fn a_write_that_corrupts_a_byte_is_caught_by_the_read_back() {
    // The writer path is write_stream into a sink; here the sink flips one byte, then verify runs on the result.
    struct Flip<'a> {
        inner: &'a mut Vec<u8>,
    }
    impl Write for Flip<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let at = self.inner.len();
            self.inner.extend_from_slice(b);
            if at <= 5000 && at + b.len() > 5000 {
                self.inner[5000] ^= 0x10;
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let dir = tmp();
    let bytes = pattern(9_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let mut written = Vec::new();
    write_stream(&mut open_image(&img).unwrap().0, &mut Flip { inner: &mut written }, info.bytes, 1024, &mut |_| {}).unwrap();
    let disk = dir.join("disk");
    fs::write(&disk, &written).unwrap();
    let e = verify(&img, &disk, &info, 1024, &mut |_| {}).unwrap_err();
    assert!(e.contains("5000"), "{e}");
}

#[test]
fn no_success_line_is_printed_when_the_run_fails() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp();
    let img = image_file(&dir, &pattern(20_000));
    let info = measure(&img).unwrap();
    let mut disk = chosen(&f, "sdb", info.bytes);
    disk.node = f.root.join("dev/does-not-exist");
    let mut lines = Vec::new();
    assert!(run_write(&img, &disk, &info, &mut |l| lines.push(l)).is_err());
    assert!(!lines.iter().any(|l| l.contains("verified") || l.contains("done")), "{lines:?}");
}

#[test]
fn a_disk_that_changed_between_choosing_and_writing_is_refused_by_choosing_again() {
    let mut f = Fake::new();
    f.stick("sdb", 2048);
    assert!(choose(&f.env(), "sdb", 10, &Override::default()).is_ok());
    f.mounts = "/dev/sdb1 /mnt vfat rw 0 0\n".into();
    assert!(choose(&f.env(), "sdb", 10, &Override::default()).is_err());
}

#[test]
fn the_sink_is_flushed_to_the_device_every_so_many_bytes_so_the_percent_is_real() {
    use std::cell::Cell;
    use std::rc::Rc;
    let flushes = Rc::new(Cell::new(0u32));
    let f = flushes.clone();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut sink = FlushingSink::new(&mut out, 1000, Box::new(move |_w: &mut &mut Vec<u8>| { f.set(f.get() + 1); Ok(()) }));
        for _ in 0..10 {
            sink.write_all(&[7u8; 400]).unwrap();
        }
    }
    assert_eq!(out.len(), 4000);
    assert_eq!(flushes.get(), 3, "10 writes of 400 with a flush once 1000 or more is pending: after the 3rd, 6th and 9th write");
}

#[test]
fn a_flush_that_fails_stops_the_write_with_a_plain_message() {
    let mut out: Vec<u8> = Vec::new();
    let mut sink = FlushingSink::new(&mut out, 100, Box::new(|_w: &mut &mut Vec<u8>| Err(std::io::Error::new(std::io::ErrorKind::Other, "device gone"))));
    let e = sink.write_all(&[1u8; 200]).unwrap_err().to_string();
    assert!(e.contains("device gone"), "{e}");
}

#[test]
fn the_run_says_it_is_flushing_before_the_final_wait_and_the_message_names_that_it_can_take_minutes() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp();
    let img = image_file(&dir, &pattern(20_000));
    let info = measure(&img).unwrap();
    let disk = chosen(&f, "sdb", info.bytes);
    let mut lines = Vec::new();
    run_write(&img, &disk, &info, &mut |l| lines.push(l)).unwrap();
    let i = lines.iter().position(|l| l.contains("flushing")).expect(&format!("no flushing line: {lines:?}"));
    let j = lines.iter().position(|l| l.contains("write finished and flushed")).unwrap();
    assert!(i < j, "{lines:?}");
    assert!(lines[i].contains("minutes") && lines[i].contains("do not unplug"), "{}", lines[i]);
}

#[test]
fn a_device_that_cannot_be_synced_counts_as_flushed_but_a_real_io_error_does_not() {
    // a raw character device (macOS /dev/rdiskN) answers fsync with ENOTTY (25): it has no cache to flush, the write already reached it
    for code in [25, 22, 45, 95] {
        assert!(sync_ok_if_unsupported(Err(std::io::Error::from_raw_os_error(code))).is_ok(), "os error {code} means nothing to flush");
    }
    assert!(sync_ok_if_unsupported(Ok(())).is_ok());
    // a real failure of the device is still an error: 5 is EIO, 28 is ENOSPC, 19 is ENODEV
    for code in [5, 28, 19] {
        assert!(sync_ok_if_unsupported(Err(std::io::Error::from_raw_os_error(code))).is_err(), "os error {code} is a real failure");
    }
}
