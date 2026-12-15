//! The stick watcher on the REAL `SysEnv` (F-LOSS-08): real files stand in for `/sys`, `/dev` and `/proc/self/mountinfo` under a
//! private temporary folder, a real FAT32 boot sector is read through the bounded helper thread, and the real folder stat answers
//! for the old mount. No device or mount of the machine is touched; the folder is removed when the guard drops.

use super::*;
use iyakki_storage::bootmedia::{MediaState, STABLE_MS};
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct Root(PathBuf);

impl Root {
    fn new() -> Root {
        let p = std::env::temp_dir().join(format!("iyakki-bm-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("sys/block")).unwrap();
        std::fs::create_dir_all(p.join("dev")).unwrap();
        std::fs::create_dir_all(p.join("mnt")).unwrap();
        std::fs::write(p.join("mnt/EFI"), b"x").unwrap();
        Root(p)
    }
    fn env(&self) -> SysEnv {
        SysEnv { sys: self.0.join("sys"), dev: self.0.join("dev"), mountinfo: self.0.join("mountinfo") }
    }
    /// A removable (or not) disk `sdb` with partition `sdb2` whose first sector is a FAT32 boot sector with this label and serial.
    fn plug(&self, removable: &str, label: &str, serial: u32) {
        let part = self.0.join("sys/block/sdb/sdb2");
        std::fs::create_dir_all(&part).unwrap();
        std::fs::write(part.join("partition"), "2\n").unwrap();
        std::fs::write(self.0.join("sys/block/sdb/removable"), format!("{removable}\n")).unwrap();
        let mut s = vec![0u8; 1280];
        s[0x52..0x5A].copy_from_slice(b"FAT32   ");
        s[0x43..0x47].copy_from_slice(&serial.to_le_bytes());
        let mut l = label.as_bytes().to_vec();
        l.resize(11, b' ');
        s[0x47..0x52].copy_from_slice(&l);
        s[510] = 0x55;
        s[511] = 0xAA;
        std::fs::write(self.0.join("dev/sdb2"), s).unwrap();
    }
    fn pull(&self) {
        std::fs::remove_dir_all(self.0.join("sys/block/sdb")).unwrap();
        std::fs::remove_file(self.0.join("dev/sdb2")).unwrap();
    }
    fn mounted(&self) {
        let line = format!("30 25 8:18 / {} ro,nosuid shared:9 - vfat /dev/sdb2 ro\n", self.0.join("mnt").display());
        std::fs::write(self.0.join("mountinfo"), line).unwrap();
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn learned(r: &Root) -> (SysEnv, Watcher) {
    r.plug("1", bm::BOOT_LABEL, 0x1A2B_3C4D);
    r.mounted();
    let env = r.env();
    let mut w = Watcher::new();
    assert!(w.learn(&env), "a removable disk with the IYAKKI-BOOT volume mounted must be learned");
    (env, w)
}

#[test]
fn the_real_look_reads_the_label_and_serial_from_a_real_boot_sector_and_follows_the_stick_out_and_back() {
    let r = Root::new();
    let (env, mut w) = learned(&r);
    let b = w.baseline.clone().unwrap();
    assert_eq!((b.node.as_str(), b.disk.as_str(), b.serial.as_str()), ("sdb2", "sdb", "1A2B-3C4D"));
    assert_eq!(w.tick(&env, 0), None, "the stick is there: nothing changes");

    r.pull();
    assert_eq!(w.tick(&env, 1000), Some(MediaState::Gone));
    assert_eq!(w.tick(&env, 2000), None, "still away: the state is said once");

    // the same stick (same serial) comes back: only after the stable time, and the old mount still answers (a real folder read)
    r.plug("1", bm::BOOT_LABEL, 0x1A2B_3C4D);
    assert_eq!(w.tick(&env, 3000), None, "just seen: not trusted yet");
    assert_eq!(w.tick(&env, 3000 + STABLE_MS - 1), None);
    assert_eq!(w.tick(&env, 3000 + STABLE_MS), Some(MediaState::Present));
    assert_eq!(w.returned, 1);
}

#[test]
fn a_returned_stick_whose_old_mount_is_dead_needs_a_restart_and_another_stick_is_not_taken_for_it() {
    let r = Root::new();
    let (env, mut w) = learned(&r);
    r.pull();
    assert_eq!(w.tick(&env, 0), Some(MediaState::Gone));

    r.plug("1", bm::BOOT_LABEL, 0xDEAD_BEEF);
    assert_eq!(w.tick(&env, 10_000), None);
    assert!(w.note.contains("different IYAKKI stick"), "{}", w.note);

    r.plug("1", bm::BOOT_LABEL, 0x1A2B_3C4D);
    assert_eq!(w.tick(&env, 20_000), None);
    std::fs::remove_dir_all(r.0.join("mnt")).unwrap(); // the old mount point no longer answers
    assert_eq!(w.tick(&env, 20_000 + STABLE_MS), Some(MediaState::BackNeedsRestart));
    assert!(w.note.contains("restart"), "{}", w.note);
}

#[test]
fn an_internal_disk_and_a_volume_with_another_label_are_never_watched() {
    let r = Root::new();
    r.plug("0", bm::BOOT_LABEL, 7);
    r.mounted();
    assert!(!Watcher::new().learn(&r.env()), "a non-removable disk that is not on USB is not watched");
    r.plug("1", "OTHER", 7);
    assert!(!Watcher::new().learn(&r.env()), "a vfat volume with another label is not the boot stick");
}
