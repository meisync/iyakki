//! Tests of the USB attach card (F-SDK-2464): a card for a new USB drive with a file system, its three choices, the answer to each
//! choice, the encrypted drive that offers only Ignore, the drive that gets no card, and the sentence for an unplug. Every drive here is
//! made up (`mem_disk`); nothing reads `/sys` or touches a real disk.

use iyakki_ui_sdk::disks::{mem_crypt_part, mem_disk, mem_part, CryptKind, Fs, Transport};

use super::usb::{answer, attach_card, unplug_sentence, AttachAnswer, AttachChoice};

/// A USB stick with one FAT32 partition, not the system drive.
fn stick() -> iyakki_ui_sdk::disks::Disk {
    mem_disk("sdb", "SanDisk", "Ultra", "4C530001", 32_000_000_000, Transport::Usb, vec![mem_part("sdb1", 1, Fs::Fat32, "PHOTOS", 31_000_000_000)])
}

#[test]
fn a_usb_drive_with_a_file_system_gets_a_card_with_three_choices() {
    let d = stick();
    let card = attach_card(&d, &[]).expect("a new USB drive gets a card");
    assert_eq!(card.disk, "sdb");
    assert!(card.title.contains("SanDisk Ultra"), "the card names the drive: {}", card.title);
    assert!(card.line.contains("GB"), "the card shows the size: {}", card.line);
    assert!(card.line.contains("FAT32"), "the card shows the file system: {}", card.line);
    assert_eq!(card.choices, vec![AttachChoice::MountAndOpen, AttachChoice::MountOnly, AttachChoice::Ignore]);
}

#[test]
fn the_system_drive_and_a_drive_that_is_not_usb_get_no_card() {
    let mut sys = stick();
    sys.system = true;
    assert!(attach_card(&sys, &[]).is_none(), "the system drive never gets a card");
    let nvme = mem_disk("nvme0n1", "", "", "", 512_000_000_000, Transport::Nvme, vec![mem_part("nvme0n1p1", 1, Fs::Ext4, "", 500_000_000_000)]);
    assert!(attach_card(&nvme, &[]).is_none(), "an internal disk gets no attach card");
}

#[test]
fn a_drive_already_announced_gets_no_card_again() {
    let d = stick();
    assert!(attach_card(&d, &["sdb".to_string()]).is_none(), "a drive is announced once per attach");
}

#[test]
fn a_drive_with_no_usable_file_system_gets_no_card() {
    let blank = mem_disk("sdc", "Generic", "Flash", "0001", 8_000_000_000, Transport::Usb, vec![mem_part("sdc1", 1, Fs::Empty, "", 7_000_000_000)]);
    assert!(attach_card(&blank, &[]).is_none(), "a blank stick has nothing to mount");
}

#[test]
fn mount_and_open_mounts_read_only_and_opens_in_files() {
    let d = stick();
    let card = attach_card(&d, &[]).unwrap();
    let a = answer(&card, &d, AttachChoice::MountAndOpen).expect("the main choice works");
    assert_eq!(a, AttachAnswer::Mount { part: "sdb1".into(), read_only: true, open_in_files: true });
}

#[test]
fn mount_only_is_read_only_and_does_not_open_a_window() {
    let d = stick();
    let card = attach_card(&d, &[]).unwrap();
    let a = answer(&card, &d, AttachChoice::MountOnly).unwrap();
    assert_eq!(a, AttachAnswer::Mount { part: "sdb1".into(), read_only: true, open_in_files: false });
}

#[test]
fn ignore_changes_nothing() {
    let d = stick();
    let card = attach_card(&d, &[]).unwrap();
    assert_eq!(answer(&card, &d, AttachChoice::Ignore).unwrap(), AttachAnswer::Nothing);
}

#[test]
fn an_encrypted_drive_offers_only_ignore_and_says_to_unlock_it_in_disks() {
    let enc = mem_disk("sdd", "Kingston", "DT", "0002", 16_000_000_000, Transport::Usb, vec![mem_crypt_part("sdd1", 1, CryptKind::Luks2, 15_000_000_000)]);
    let card = attach_card(&enc, &[]).expect("an encrypted drive still gets a card, so the person knows it is there");
    assert_eq!(card.choices, vec![AttachChoice::Ignore]);
    assert!(card.line.contains("encrypted"), "the card says it is encrypted: {}", card.line);
    assert!(answer(&card, &enc, AttachChoice::MountAndOpen).is_err(), "a choice that is not offered is refused");
}

#[test]
fn an_unplug_while_open_says_the_drive_was_closed_and_one_that_was_not_open_says_it_was_unplugged() {
    let d = stick();
    let open = unplug_sentence(&d, true);
    assert!(open.contains("SanDisk Ultra") && open.contains("closed"), "open drive sentence: {open}");
    let shut = unplug_sentence(&d, false);
    assert!(shut.contains("unplugged") && !shut.contains("closed"), "closed drive sentence: {shut}");
}
