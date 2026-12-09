// Tests of the Raspberry Pi 5 Wi-Fi and Bluetooth firmware item (fwrpi5.rs, F-SDK-7510..7512). Written before the code (TDD-RULE.md).
use super::*;
use crate::fwpack::{self, Source};

fn tmp(tag: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into())).join(format!("iyakki-fwrpi5-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn put(sys: &std::path::Path, rel: &str, text: &str) {
    let p = sys.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

const WIFI_FAIL: &str = "[    4.1] brcmfmac mmc1:0001:1: Direct firmware load for brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.bin failed with error -2\n[    4.2] brcmfmac mmc1:0001:1: Direct firmware load for brcm/brcmfmac43455-sdio.bin failed with error -2\n";
const BT_FAIL: &str = "[    9.0] Bluetooth: hci0: BCM: chip id 107\n[    9.1] Bluetooth: hci0: Opcode 0x1003 failed: -38\n";

#[test]
fn the_item_is_a_firmware_pack_of_its_own_with_the_pi_table_not_the_linux_firmware_one() {
    let d = fwpack::def_for_pack("fw-rpi5").expect("the Def of the Raspberry Pi 5 pack");
    assert_eq!(d.source, Source::Rpi5);
    assert_eq!(d.table_id, "rpi5");
    assert!(d.title.contains("Raspberry Pi 5") && d.title.contains("Wi-Fi") && d.title.contains("Bluetooth"), "{}", d.title);
    assert!(d.pci.is_empty() && d.usb.is_empty(), "the chip is on the SDIO bus; the board is found by its model name");
    assert!(d.licence_note.contains("Cypress") && d.licence_note.contains("Not yet read by a person"), "the unread-licence sentence is shown with the consent");
    // the linux-firmware table has no such pack: the Pi's pins are a table of their own
    assert!(fwpack::table().pack("rpi5").is_none());
    let t = table();
    assert!(t.pack("rpi5").is_some());
    assert_eq!(d.files().id, "rpi5");
}

#[test]
fn the_pins_name_two_licence_texts_four_files_and_every_address_is_a_pinned_vendor_commit() {
    let t = table();
    let p = t.pack("rpi5").unwrap();
    assert_eq!(p.docs.len(), 2, "one licence text per vendor repository");
    let dests: Vec<&str> = p.files.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(dests, ["brcm/brcmfmac43455-sdio.bin", "brcm/brcmfmac43455-sdio.clm_blob", "brcm/brcmfmac43455-sdio.txt", "brcm/BCM4345C0.hcd"]);
    assert_ne!(p.docs[0].path, p.docs[1].path, "the two licence texts are kept under two names");
    for e in p.docs.iter().chain(&p.files) {
        let u = t.url(&e.path);
        assert!(url_allowed(&u), "{u}");
        assert!(u.starts_with("https://raw.githubusercontent.com/RPi-Distro/"), "{u}");
        let commit = u.split('/').nth(5).unwrap();
        assert!(fwpack::valid_hex(commit, 40), "the commit is in the address: {u}");
        assert!(e.size > 0 && fwpack::valid_hex(&e.sha256, 64));
    }
    // sizes and checksums that the README of the pack states: the Wi-Fi image is the big one
    assert_eq!(p.files[0].size, 609_309);
    assert_eq!(p.files[3].size, 63_806);
}

#[test]
fn only_the_two_pinned_vendor_repositories_over_https_are_allowed_as_a_source() {
    let t = table();
    let good = t.url("brcm/BCM4345C0.hcd");
    assert!(url_allowed(&good));
    assert!(!url_allowed(&good.replacen("https://", "http://", 1)), "no plain http");
    assert!(!url_allowed("https://raw.githubusercontent.com/someone/else/0123456789abcdef0123456789abcdef01234567/x.bin"), "another repository");
    assert!(!url_allowed("https://raw.githubusercontent.com/RPi-Distro/firmware-nonfree/main/x.bin"), "a branch is not a pin");
    assert!(!url_allowed("https://evil.example/RPi-Distro/firmware-nonfree/5d2295b633d94641253e16ba90fc847436fc9d4a/x.bin"));
    assert!(!url_allowed("https://raw.githubusercontent.com.evil.example/RPi-Distro/bluez-firmware/924fde7d1f0613d796e4512ac44ac33e4b91c4e3/x"));
}

#[test]
fn the_model_named_variants_are_added_with_the_same_bytes_and_every_name_is_a_legal_pack_path() {
    let plain: Vec<(String, Vec<u8>)> = vec![
        ("brcm/brcmfmac43455-sdio.bin".into(), vec![1; 700]),
        ("brcm/brcmfmac43455-sdio.clm_blob".into(), vec![2; 90]),
        ("brcm/brcmfmac43455-sdio.txt".into(), vec![3; 80]),
        ("brcm/BCM4345C0.hcd".into(), vec![4; 300]),
    ];
    let all = with_variants(plain.clone());
    let names: Vec<&str> = all.iter().map(|f| f.0.as_str()).collect();
    for want in [
        "brcm/brcmfmac43455-sdio.bin",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.bin",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.clm_blob",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.txt",
        "brcm/BCM4345C0.hcd",
        "brcm/BCM4345C0.raspberrypi,5-model-b.hcd",
    ] {
        assert!(names.contains(&want), "{want} missing in {names:?}");
    }
    assert_eq!(all.len(), 8);
    for (n, b) in &all {
        let (_, orig) = plain.iter().find(|p| p.1 == *b).expect("a variant carries the bytes of its plain file");
        let _ = orig;
        // the driver pack rules (drivers/pack.rs safe_rel_path) accept the comma in the name
        assert!(iyakki_drivers::pack::safe_rel_path(n), "{n} is refused by the driver pack rules");
    }
    // a whole pack with those names passes the pack's own validation (sizes, base64, checksums, duplicates)
    let def = fwpack::def_for_pack("fw-rpi5").unwrap();
    let p = fwpack::build_pack(table(), def, &all, &[("LICENCE.cypress.wifi.copyright".into(), b"licence".to_vec())]);
    p.validate().expect("the pack is valid with comma names");
}

#[test]
fn the_wifi_and_bluetooth_log_rules_read_only_the_boards_own_chip() {
    assert!(log_wants_wifi(WIFI_FAIL));
    assert!(!log_wants_wifi("brcmfmac: brcmf_fw_alloc_request: using brcm/brcmfmac43455-sdio for chip BCM4345/6\n"), "loaded fine");
    assert!(!log_wants_wifi("brcmfmac 0000:03:00.0: Direct firmware load for brcm/brcmfmac43602-pcie.bin failed with error -2\n"), "a Mac's chip is another pack");
    assert!(log_wants_bluetooth(BT_FAIL));
    assert!(!log_wants_bluetooth("Bluetooth: hci1: Opcode 0x1003 failed: -38\n"), "a USB dongle is hci1");
    assert!(!log_wants_bluetooth(""));
}

#[test]
fn only_a_pi_5_is_a_candidate_and_the_card_shows_when_the_log_asks_or_the_pack_is_there() {
    let sys = tmp("model");
    assert!(!is_pi5(&sys), "no device tree: not a Pi");
    put(&sys, "firmware/devicetree/base/model", "Raspberry Pi 4 Model B Rev 1.5\0");
    assert!(!is_pi5(&sys));
    put(&sys, "firmware/devicetree/base/model", "Raspberry Pi 5 Model B Rev 1.0\0");
    assert!(is_pi5(&sys), "the name ends with a NUL byte in the device tree");
    let d = fwpack::def_for_pack("fw-rpi5").unwrap();
    assert!(fwpack::present_in(&sys, d), "the hardware check of the install job is the board");
    // offered: log asks, or already installed (so it can be removed), never on another board
    assert!(offered(&sys, WIFI_FAIL, false) && offered(&sys, BT_FAIL, false));
    assert!(!offered(&sys, "[1.0] all fine\n", false), "nothing missing in the log");
    assert!(offered(&sys, "[1.0] all fine\n", true), "installed: the card stays so it can be removed");
    put(&sys, "firmware/devicetree/base/model", "Raspberry Pi 4 Model B Rev 1.5\0");
    assert!(!offered(&sys, WIFI_FAIL, false) && !offered(&sys, WIFI_FAIL, true), "not a Pi 5: never");
    let _ = std::fs::remove_dir_all(&sys);
}

#[test]
fn the_acceptance_names_both_licence_texts_and_both_commits_so_a_new_pin_asks_again() {
    let d = fwpack::def_for_pack("fw-rpi5").unwrap();
    let data = tmp("accept");
    assert!(fwpack::accepted(&data, d).is_none());
    fwpack::accept(&data, d, "admin", 7).unwrap();
    let a = fwpack::accepted(&data, d).expect("recorded");
    assert_eq!(a.by, "admin");
    // another commit of the Bluetooth repository (same texts, other address) is another pin: the question comes again
    let mut other = table().clone();
    let doc = other.packs[0].docs[1].path.clone();
    other.urls.insert(doc, "https://raw.githubusercontent.com/RPi-Distro/bluez-firmware/0000000000000000000000000000000000000000/debian/copyright".into());
    assert!(fwpack::accepted_in(&other, &data, d).is_none());
    assert!(fwpack::accepted_in(table(), &data, d).is_some());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn only_the_plain_pi_5_model_names_qualify_not_a_pi_500_a_compute_module_or_a_model_with_a_longer_number() {
    let sys = tmp("neighbours");
    for (model, want) in [
        ("Raspberry Pi 5 Model B Rev 1.1\0", true),
        ("Raspberry Pi 5\0", true),
        ("Raspberry Pi 500 Rev 1.0\0", false),
        ("Raspberry Pi Compute Module 5 Rev 1.0\0", false),
        ("Raspberry Pi 4 Model B Rev 1.5\0", false),
        ("Raspberry Pi 3 Model B Plus\0", false),
        ("", false),
    ] {
        put(&sys, "firmware/devicetree/base/model", model);
        assert_eq!(is_pi5(&sys), want, "model {model:?}");
        assert_eq!(offered(&sys, WIFI_FAIL, false), want, "the card follows the model {model:?}");
    }
    let _ = std::fs::remove_dir_all(&sys);
}

#[test]
fn a_log_line_must_name_the_boards_file_and_the_failure_on_the_same_line() {
    // the file name on one line and the word "failed" on another is not a missing file
    assert!(!log_wants_wifi("[1.0] brcmfmac: loading brcm/brcmfmac43455-sdio.bin\n[1.1] something else failed\n"));
    assert!(!log_wants_bluetooth("[1.0] Bluetooth: hci0: BCM: chip id 107\n[1.1] other: Opcode 0x1003 failed\n"));
    // a log with both problems and noise between them is still read line by line
    let both = format!("{WIFI_FAIL}[5.0] noise\n{BT_FAIL}");
    assert!(log_wants_wifi(&both) && log_wants_bluetooth(&both));
    // the plain-name fallback line alone (the second line the kernel prints) is enough
    assert!(log_wants_wifi("[4.2] brcmfmac: Direct firmware load for brcm/brcmfmac43455-sdio.bin failed with error -2\n"));
}

#[test]
fn the_variants_leave_the_licence_texts_and_files_outside_brcm_alone_and_keep_every_byte() {
    let all = with_variants(vec![("LICENCE.x".into(), vec![9; 4]), ("other/file.bin".into(), vec![8; 4]), ("brcm/noext".into(), vec![7; 4])]);
    let names: Vec<&str> = all.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["LICENCE.x", "other/file.bin", "brcm/noext"], "only a brcm/ file with an extension gets a model-named copy");
    let two = with_variants(vec![("brcm/a.b.bin".into(), vec![1, 2, 3])]);
    assert_eq!(two.len(), 2);
    assert_eq!(two[1].0, "brcm/a.b.raspberrypi,5-model-b.bin", "the last dot splits the name");
    assert_eq!(two[0].1, two[1].1);
}
