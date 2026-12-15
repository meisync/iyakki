//! The stick watcher with a fake sysfs: no real device, mount or file of the machine is touched.

use super::*;
use std::cell::RefCell;

const SER: &str = "1A2B-3C4D";

struct Fake {
    mounts: String,
    disks: RefCell<Vec<String>>,
    external: bool,
    cands: RefCell<Vec<Candidate>>,
    answers: RefCell<bool>,
    up: RefCell<u64>,
}

fn mi(node: &str) -> String {
    format!("30 25 8:2 / /.stage1/boot ro,nosuid,nodev,noexec shared:9 - vfat /dev/{node} ro\n31 25 7:0 / /lower ro - squashfs /dev/loop0 ro\n")
}

impl Fake {
    fn new() -> Fake {
        Fake { mounts: mi("sda2"), disks: RefCell::new(vec!["sda".into()]), external: true, cands: RefCell::new(vec![]), answers: RefCell::new(false), up: RefCell::new(50) }
    }
    fn pull(&self) {
        self.disks.borrow_mut().clear();
    }
    fn plug(&self, disk: &str, node: &str, serial: &str) {
        self.disks.borrow_mut().push(disk.into());
        self.cands.borrow_mut().push(Candidate { node: node.into(), serial: serial.into() });
    }
}

impl Env for Fake {
    fn mountinfo(&self) -> String {
        self.mounts.clone()
    }
    fn disk_present(&self, disk: &str) -> bool {
        self.disks.borrow().iter().any(|d| d == disk)
    }
    fn external(&self, _: &str) -> bool {
        self.external
    }
    fn identity(&self, node: &str) -> Option<(String, String)> {
        (node == "sda2").then(|| (BOOT_LABEL.to_string(), SER.to_string()))
    }
    fn candidates(&self) -> Vec<Candidate> {
        self.cands.borrow().clone()
    }
    fn old_mount_answers(&self, _: &str) -> bool {
        *self.answers.borrow()
    }
    fn uptime_secs(&self) -> u64 {
        *self.up.borrow()
    }
}

fn learned() -> (Fake, Watcher) {
    let f = Fake::new();
    let mut w = Watcher::new();
    assert!(w.learn(&f));
    (f, w)
}

#[test]
fn learns_the_boot_volume_from_the_mount_table() {
    let (_f, w) = learned();
    let b = w.baseline.unwrap();
    assert_eq!((b.node.as_str(), b.disk.as_str(), b.point.as_str(), b.serial.as_str()), ("sda2", "sda", "/.stage1/boot", SER));
}

#[test]
fn an_internal_disk_is_not_watched() {
    let mut f = Fake::new();
    f.external = false;
    let mut w = Watcher::new();
    assert!(!w.learn(&f));
    assert_eq!(w.tick(&f, 1000), None);
}

#[test]
fn no_boot_volume_mount_means_nothing_to_watch() {
    let mut f = Fake::new();
    f.mounts = "31 25 7:0 / /lower ro - squashfs /dev/loop0 ro\n".into();
    assert!(!Watcher::new().learn(&f));
}

#[test]
fn a_present_stick_stays_present() {
    let (f, mut w) = learned();
    assert_eq!(w.tick(&f, 1000), None);
    assert_eq!(w.state, MediaState::Present);
}

#[test]
fn pulling_the_stick_says_gone_once() {
    let (f, mut w) = learned();
    f.pull();
    *f.up.borrow_mut() = 90;
    assert_eq!(w.tick(&f, 1000), Some(MediaState::Gone));
    assert_eq!(w.since, 90);
    assert!(w.note.contains("sda"));
    assert_eq!(w.tick(&f, 2000), None);
    assert_eq!(w.state, MediaState::Gone);
}

#[test]
fn the_same_stick_back_needs_a_restart_after_three_stable_seconds() {
    let (f, mut w) = learned();
    f.pull();
    w.tick(&f, 1000);
    f.plug("sdb", "sdb2", SER);
    assert_eq!(w.tick(&f, 2000), None, "not trusted at once");
    assert_eq!(w.tick(&f, 3000), None);
    assert_eq!(w.tick(&f, 5000), Some(MediaState::BackNeedsRestart));
    assert!(w.note.contains("restart"));
    assert_eq!(w.tick(&f, 6000), None);
}

#[test]
fn a_flapping_stick_restarts_the_wait() {
    let (f, mut w) = learned();
    f.pull();
    w.tick(&f, 1000);
    f.plug("sdb", "sdb2", SER);
    w.tick(&f, 2000);
    f.cands.borrow_mut().clear();
    w.tick(&f, 4000);
    f.cands.borrow_mut().push(Candidate { node: "sdb2".into(), serial: SER.into() });
    assert_eq!(w.tick(&f, 5000), None);
    assert_eq!(w.tick(&f, 7000), None);
    assert_eq!(w.tick(&f, 8100), Some(MediaState::BackNeedsRestart));
}

#[test]
fn another_stick_is_not_the_boot_stick() {
    let (f, mut w) = learned();
    f.pull();
    w.tick(&f, 1000);
    f.plug("sdb", "sdb2", "FFFF-0000");
    assert_eq!(w.tick(&f, 2000), None);
    assert_eq!(w.tick(&f, 9000), None);
    assert_eq!(w.state, MediaState::Gone);
    assert!(w.note.contains("different"));
}

#[test]
fn when_the_old_mount_still_answers_the_system_carries_on() {
    let (f, mut w) = learned();
    f.pull();
    w.tick(&f, 1000);
    f.plug("sda", "sda2", SER);
    *f.answers.borrow_mut() = true;
    w.tick(&f, 2000);
    assert_eq!(w.tick(&f, 5100), Some(MediaState::Present));
    assert_eq!(w.returned, 1);
    assert!(w.note.contains("carry on") || w.note.contains("works again"));
}

#[test]
fn fat_serial_of_a_fat32_and_a_fat16_sector() {
    let mut s = vec![0u8; 512];
    s[510] = 0x55;
    s[511] = 0xAA;
    s[0x52..0x5A].copy_from_slice(b"FAT32   ");
    s[0x43..0x47].copy_from_slice(&[0x4D, 0x3C, 0x2B, 0x1A]);
    assert_eq!(fat_serial(&s).as_deref(), Some("1A2B-3C4D"));
    let mut t = vec![0u8; 512];
    t[510] = 0x55;
    t[511] = 0xAA;
    t[0x27..0x2B].copy_from_slice(&[0x01, 0x00, 0xEF, 0xBE]);
    assert_eq!(fat_serial(&t).as_deref(), Some("BEEF-0001"));
    assert_eq!(fat_serial(&[0u8; 100]), None);
}

#[test]
fn the_status_text_round_trips() {
    let (f, mut w) = learned();
    f.pull();
    *f.up.borrow_mut() = 120;
    w.tick(&f, 1000);
    let r = parse_status(&status_text(&w)).unwrap();
    assert_eq!(r.state, MediaState::Gone);
    assert_eq!(r.since, 120);
    assert_eq!(r.dev, "sda2");
    assert!(parse_status("garbage").is_none());
    assert_eq!(parse_status("state=present\nsince=1\ndev=sda2\nnote=\nreturned=0\n").unwrap().state, MediaState::Present);
}
