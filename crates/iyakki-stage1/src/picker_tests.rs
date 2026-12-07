use super::*;
use crate::BootPick;

const USB_PATH: &str = "../../devices/pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/host4/target4:0:0/4:0:0:0/block/sda";
const SATA_PATH: &str = "../../devices/pci0000:00/0000:00:17.0/ata1/host0/target0:0:0/0:0:0:0/block/sdb";
const NVME_PATH: &str = "../../devices/pci0000:00/0000:00:1d.0/0000:3d:00.0/nvme/nvme0/nvme0n1";

/// A fake /sys/class/block: (disk, what) -> text.
fn sys(disk: &str, what: &str) -> Option<String> {
    let t = match (disk, what) {
        ("sda", "link") => USB_PATH,
        ("sda", "removable") => "1\n",
        ("sda", "model") => "Ultra Fit        \n",
        ("sda", "vendor") => "SanDisk  \n",
        ("sdb", "link") => SATA_PATH,
        ("sdb", "removable") => "0\n",
        ("sdb", "model") => "Samsung SSD 860 \n",
        ("sdb", "vendor") => "ATA     \n",
        ("nvme0n1", "link") => NVME_PATH,
        ("nvme0n1", "removable") => "0\n",
        ("nvme0n1", "model") => "KXG60ZNV512G TOSHIBA\n",
        _ => return None,
    };
    Some(t.to_string())
}

const REL: &str = "VERSION=0.1.0-alpha.14\nVARIANT=pc-x86_64\nBUILD_DATE=2026-12-04\n";

fn boot(dev: &str, sectors: u64, rel: Option<&str>, uuid: &str) -> Found {
    describe(dev, Role::Boot, "IYAKKI-BOOT", sectors, Some(uuid.to_string()), &sys, rel)
}
fn data(dev: &str, sectors: u64) -> Found {
    describe(dev, Role::Data, "IYAKKI-DATA", sectors, None, &sys, None)
}
fn loader(dev: &str, uuid: &str) -> BootPick {
    BootPick::Loader { dev: dev.to_string(), partuuid: uuid.to_string() }
}

#[test]
fn the_disk_type_is_read_from_the_kernels_device_path() {
    assert_eq!(disk_kind("sda", USB_PATH), DiskKind::Usb);
    assert_eq!(disk_kind("sdb", SATA_PATH), DiskKind::Sata);
    assert_eq!(disk_kind("nvme0n1", NVME_PATH), DiskKind::Nvme);
    assert_eq!(disk_kind("mmcblk0", "../../devices/pci0000:00/0000:00:1a.0/mmc_host/mmc0/mmc0:0001/block/mmcblk0"), DiskKind::SdCard);
    assert_eq!(disk_kind("vda", "../../devices/pci0000:00/0000:00:04.0/virtio1/block/vda"), DiskKind::Virtual);
    assert_eq!(disk_kind("sdc", "../../devices/something/else/block/sdc"), DiskKind::Other);
    assert_eq!(disk_kind("sda", ""), DiskKind::Other, "no device path: nothing is claimed");
    assert_eq!(kind_words(DiskKind::Usb, true), "USB stick");
    assert_eq!(kind_words(DiskKind::Usb, false), "USB disk");
    assert_eq!(kind_words(DiskKind::Nvme, false), "internal NVMe disk");
    assert_eq!(kind_words(DiskKind::Sata, false), "internal SATA disk");
}

#[test]
fn the_release_file_gives_the_version_and_the_variant_and_nothing_else_is_invented() {
    assert_eq!(parse_release(REL), Some(Release { version: "0.1.0-alpha.14".into(), variant: Some("pc-x86_64".into()) }));
    assert_eq!(parse_release("VERSION=0.1.0-alpha.2\n"), Some(Release { version: "0.1.0-alpha.2".into(), variant: None }));
    assert_eq!(parse_release("VERSION=\nVARIANT=x\n"), None, "an empty version is no version");
    assert_eq!(parse_release("garbage"), None);
    assert_eq!(parse_release(""), None);
    assert_eq!(parse_release("VERSION=1\u{0}\u{1b}[2J\n").map(|r| r.version).as_deref(), Some("12J"), "only plain version characters are kept: nothing from a stranger's disk can steer the screen");
}

#[test]
fn a_volume_is_described_from_its_disk_and_its_release_file() {
    let f = boot("/dev/sda1", 29_000_000, Some(REL), "a1b2c3d4-01");
    assert_eq!((f.disk.as_str(), f.kind, f.removable), ("sda", DiskKind::Usb, true));
    assert_eq!(f.model, "SanDisk Ultra Fit", "vendor and model, padding trimmed");
    assert_eq!(f.release.as_ref().map(|r| r.version.as_str()), Some("0.1.0-alpha.14"));
    assert_eq!(f.partuuid.as_deref(), Some("a1b2c3d4-01"));
    let n = describe("/dev/nvme0n1p1", Role::Boot, "IYAKKI-BOOT", 1_000_000, None, &sys, None);
    assert_eq!((n.disk.as_str(), n.kind), ("nvme0n1", DiskKind::Nvme));
    assert_eq!(n.model, "KXG60ZNV512G TOSHIBA");
    assert!(n.release.is_none(), "no release file read: no version claimed");
    let unknown = describe("/dev/sdq1", Role::Boot, "X", 1, None, &sys, None);
    assert_eq!((unknown.kind, unknown.model.as_str()), (DiskKind::Other, ""));
}

#[test]
fn one_candidate_of_each_kind_shows_nothing() {
    let b = vec![boot("/dev/sda1", 1_000_000, Some(REL), "a-01")];
    let d = vec![data("/dev/sda2", 2_000_000)];
    assert!(listing(b.clone(), d.clone(), &BootPick::Order { dev: "/dev/sda1".into() }, Some("/dev/sda2")).is_none());
    assert!(listing(b, vec![], &BootPick::Order { dev: "/dev/sda1".into() }, None).is_none());
    assert!(listing(vec![], vec![], &BootPick::None, None).is_none());
}

#[test]
fn two_boot_volumes_are_listed_in_one_stable_order_whatever_order_they_were_found_in() {
    let a = boot("/dev/sda1", 900_000, Some(REL), "a-01");
    let n = boot("/dev/nvme0n1p1", 900_000, Some("VERSION=0.1.0-alpha.9\n"), "b-01");
    let pick = loader("/dev/sda1", "a-01");
    let one = listing(vec![a.clone(), n.clone()], vec![], &pick, None).unwrap();
    let two = listing(vec![n, a], vec![], &pick, None).unwrap();
    assert_eq!(one, two);
    let devs: Vec<&str> = one.boots.iter().map(|r| r.found.dev.as_str()).collect();
    assert_eq!(devs, ["/dev/sda1", "/dev/nvme0n1p1"], "sticks first, as the scan order does");
}

#[test]
fn the_volume_the_loader_started_from_is_marked_and_is_the_default_and_the_wait_is_short() {
    let a = boot("/dev/sda1", 900_000, Some(REL), "a-01");
    let n = boot("/dev/nvme0n1p1", 900_000, None, "b-01");
    let l = listing(vec![n, a], vec![], &loader("/dev/sda1", "a-01"), None).unwrap();
    assert!(l.certain);
    assert_eq!(l.hold_ms, HOLD_SURE_MS);
    let marks: Vec<(bool, bool)> = l.boots.iter().map(|r| (r.started_from, r.taken)).collect();
    assert_eq!(marks, [(true, true), (false, false)]);
}

#[test]
fn when_the_loader_named_nothing_it_says_it_cannot_tell_keeps_todays_choice_and_waits_longer() {
    let a = boot("/dev/sda1", 900_000, Some(REL), "a-01");
    let n = boot("/dev/nvme0n1p1", 900_000, None, "b-01");
    // today's rule: the first in scan order
    let l = listing(vec![a, n], vec![], &BootPick::Order { dev: "/dev/sda1".into() }, None).unwrap();
    assert!(!l.certain);
    assert_eq!(l.hold_ms, HOLD_GUESS_MS);
    assert_eq!(l.boots.iter().filter(|r| r.taken).count(), 1);
    assert!(l.boots[0].taken && !l.boots[0].started_from && !l.boots[1].started_from);
    let text = screen_lines(&l, Some(8)).join("\n");
    assert!(text.contains("cannot tell which one the computer started from"), "{text}");
    // a named partition that no volume carries is a guess too
    let m = listing(vec![boot("/dev/sda1", 1, None, "a-01"), boot("/dev/sdb1", 1, None, "c-01")], vec![], &BootPick::NoMatch { partuuid: "zz".into(), first: Some("/dev/sda1".into()) }, None).unwrap();
    assert!(!m.certain && m.boots[0].taken);
}

#[test]
fn of_two_data_volumes_only_the_one_that_was_taken_is_taken_and_none_taken_is_said_in_words() {
    let a = boot("/dev/sda1", 900_000, Some(REL), "a-01");
    let n = boot("/dev/nvme0n1p1", 900_000, None, "b-01");
    let ds = vec![data("/dev/nvme0n1p2", 5_000_000), data("/dev/sda2", 30_000_000)];
    let l = listing(vec![a.clone(), n.clone()], ds.clone(), &loader("/dev/sda1", "a-01"), Some("/dev/sda2")).unwrap();
    let t: Vec<(&str, bool)> = l.datas.iter().map(|r| (r.found.dev.as_str(), r.taken)).collect();
    assert_eq!(t, [("/dev/sda2", true), ("/dev/nvme0n1p2", false)]);
    let none = listing(vec![a], ds, &loader("/dev/sda1", "a-01"), None).unwrap();
    assert!(none.datas.iter().all(|r| !r.taken));
    let text = screen_lines(&none, None).join("\n");
    assert!(text.contains("no data volume on the boot disk"), "{text}");
}

#[test]
fn the_screen_shows_name_version_disk_type_model_size_label_and_the_marks() {
    let a = boot("/dev/sda1", 62_000_000, Some(REL), "a-01");
    let n = boot("/dev/nvme0n1p1", 900_000, Some("VERSION=0.1.0-alpha.9\nVARIANT=pc-x86_64\n"), "b-01");
    let l = listing(vec![a, n], vec![data("/dev/sda2", 30_000_000), data("/dev/nvme0n1p2", 5_000_000)], &loader("/dev/sda1", "a-01"), Some("/dev/sda2")).unwrap();
    let lines = screen_lines(&l, Some(3));
    let text = lines.join("\n");
    for want in ["IYAKKI 0.1.0-alpha.14 (pc-x86_64)", "IYAKKI 0.1.0-alpha.9", "USB stick", "SanDisk Ultra Fit", "internal NVMe disk", "KXG60ZNV512G TOSHIBA", "29.6 GB", "IYAKKI-BOOT", "IYAKKI-DATA", "sda1", "nvme0n1p1", "started from", "Starting in 3 s"] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    assert!(lines.iter().any(|x| x.contains("sda1") && x.contains("started from") && x.contains("TAKEN")), "{text}");
    assert!(lines.iter().any(|x| x.contains("nvme0n1p1") && x.contains("left alone")), "{text}");
    assert!(lines.iter().all(|x| x.is_ascii() && x.len() <= 100), "plain ASCII, no line over 100 columns:\n{text}");
    // a volume without a release file says so instead of a made-up version
    let u = listing(vec![boot("/dev/sda1", 1_000_000, None, "a-01"), boot("/dev/sdb1", 1_000_000, Some(REL), "c-01")], vec![], &loader("/dev/sda1", "a-01"), None).unwrap();
    assert!(screen_lines(&u, None).join("\n").contains("version not known"));
    // a data volume names the system on its disk
    assert!(text.lines().any(|x| x.contains("sda2") && x.contains("IYAKKI 0.1.0-alpha.14")), "{text}");
}

#[test]
fn the_screen_says_how_to_choose_another_drive_since_no_key_is_read_yet() {
    let l = listing(vec![boot("/dev/sda1", 1, None, "a-01"), boot("/dev/sdb1", 1, None, "c-01")], vec![], &loader("/dev/sda1", "a-01"), None).unwrap();
    let text = screen_lines(&l, Some(2)).join("\n");
    assert!(text.contains("boot menu"), "{text}");
    assert!(!text.to_lowercase().contains("press"), "no key promise while no key is read:\n{text}");
}

#[test]
fn two_boot_volumes_with_one_disk_id_are_listed_as_a_guess_and_neither_is_said_to_be_the_one_it_started_from() {
    // two sticks written from one image carry one MBR disk id (one partuuid): the loader's id names both, the first stage cannot tell which one the
    // firmware started from (QEMU proof 2026-12-05, RC5: the list was never shown and the start said 'the one the computer started from')
    let a = boot("/dev/sda1", 900_000, Some(REL), "41465300-01");
    let b = boot("/dev/sdb1", 900_000, Some(REL), "41465300-01");
    let l = listing(vec![b.clone(), a.clone()], vec![], &loader("/dev/sda1", "41465300-01"), None).unwrap();
    assert!(!l.certain, "a shared id is no certainty");
    assert_eq!(l.hold_ms, HOLD_GUESS_MS);
    assert!(l.boots.iter().all(|r| !r.started_from), "no row may claim to be the one it started from");
    assert!(l.boots[0].taken && !l.boots[1].taken, "the automatic choice stays the first in order");
    let text = screen_lines(&l, Some(8)).join("\n");
    assert!(text.contains("cannot tell which one the computer started from"), "{text}");
    assert!(text.contains("same disk id"), "the screen says why: {text}");
    assert!(!text.contains("the one the computer started from."), "no false certainty: {text}");
    // a shared id on a volume that is NOT the loader's does not make the loader's certain pick a guess
    let c = boot("/dev/sdc1", 900_000, Some(REL), "b-01");
    let d = boot("/dev/sdd1", 900_000, Some(REL), "b-01");
    let k = listing(vec![a, c, d], vec![], &loader("/dev/sda1", "41465300-01"), None).unwrap();
    assert!(k.certain && k.boots[0].started_from, "only the loader's own id counts");
    // an id shown in capitals is the same id
    let e = boot("/dev/sda1", 1, None, "ABCD0001-01");
    let f = boot("/dev/sdb1", 1, None, "abcd0001-01");
    assert!(!listing(vec![e, f], vec![], &loader("/dev/sda1", "abcd0001-01"), None).unwrap().certain);
}
