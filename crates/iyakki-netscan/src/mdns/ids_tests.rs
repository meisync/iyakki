//! D-DEVNAME-BASE36-1211: the new device label (`iyakki-` and 8 base36 characters from a salted hash of the machine id and the
//! first wired MAC). Everything here runs on any platform: the readers are fakes or a temp folder shaped like `/`.
use super::*;
use std::collections::HashSet;

struct Fake {
    id: Option<&'static str>,
    ifs: Vec<(&'static str, &'static str)>,
}
impl IdReader for Fake {
    fn machine_id(&self) -> Option<String> {
        self.id.map(str::to_string)
    }
    fn interfaces(&self) -> Vec<(String, String)> {
        self.ifs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }
}

fn is_base36_label(l: &str) -> bool {
    l.len() == 15 && l.starts_with("iyakki-") && l[7..].bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

#[test]
fn the_label_is_iyakki_and_eight_lowercase_base36_characters_and_the_same_pair_gives_the_same_label() {
    let a = label_from_ids("0123456789abcdef0123456789abcdef", "aa:bb:cc:dd:ee:ff");
    assert!(is_base36_label(&a), "{a}");
    assert_eq!(a, label_from_ids("0123456789abcdef0123456789abcdef", "aa:bb:cc:dd:ee:ff"));
    // upper case and dashes in the MAC are the same MAC
    assert_eq!(a, label_from_ids("0123456789abcdef0123456789abcdef", "AA-BB-CC-DD-EE-FF"));
    assert_ne!(a, label_from_ids("0123456789abcdef0123456789abcdee", "aa:bb:cc:dd:ee:ff"));
    assert_ne!(a, label_from_ids("0123456789abcdef0123456789abcdef", "aa:bb:cc:dd:ee:fe"));
    assert!(is_device_label(&a));
}

#[test]
fn neither_the_mac_nor_the_machine_id_can_be_read_back_from_the_label() {
    let l = label_from_ids("0123456789abcdef0123456789abcdef", "aa:bb:cc:dd:ee:ff");
    let body = &l[7..];
    for part in ["aabbccddeeff", "ddeeff", "01234567", "89abcdef", "aabbcc"] {
        assert!(!body.contains(part), "{l} shows {part}");
    }
    // the salt matters: the label is not a plain hash of the pair that anyone could compute without it
    use sha2::{Digest, Sha256};
    let plain = Sha256::digest(b"0123456789abcdef0123456789abcdefaabbccddeeff");
    let n = plain.iter().take(8).fold(0u64, |a, b| (a << 8) | *b as u64);
    assert_ne!(body, format!("{n:x}").chars().take(8).collect::<String>());
}

#[test]
fn a_few_thousand_random_pairs_give_no_collision_and_only_base36_characters() {
    let mut s: u64 = 0x9e3779b97f4a7c15;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let mut seen = HashSet::new();
    for _ in 0..5000 {
        let id = format!("{:016x}{:016x}", next(), next());
        let m = next();
        let mac = format!("{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", m as u8, (m >> 8) as u8, (m >> 16) as u8, (m >> 24) as u8, (m >> 32) as u8, (m >> 40) as u8);
        let l = label_from_ids(&id, &mac);
        assert!(is_base36_label(&l), "{l}");
        assert!(seen.insert(l.clone()), "collision on {l}");
    }
    // all 36 symbols are used (the whole alphabet, not just hex)
    let used: HashSet<u8> = seen.iter().flat_map(|l| l[7..].bytes()).collect();
    assert!(used.len() == 36, "only {} symbols", used.len());
}

#[test]
fn the_old_six_hex_label_stays_valid_and_other_shapes_are_not_labels() {
    assert!(is_device_label("iyakki-0a1b2c") && is_device_label("iyakki-0z9a8b7c") && is_device_label("iyakki-0123abcd"));
    for bad in ["iyakki-0A1B2C", "iyakki-0a1b2", "iyakki-0a1b2c3", "iyakki-0z9a8b7C", "iyakki-0z9a8b7c1", "iyakki-0z9a8b7!", "iyakki-alice1", "laptop", "iyakki-0a1b2c-2", "iyakki-0z9a8b7c-2", "other-0z9a8b7c"] {
        assert!(!is_device_label(bad), "{bad}");
    }
}

fn pair(n: &str, m: &str) -> (String, String) {
    (n.to_string(), m.to_string())
}

#[test]
fn the_first_wired_interface_by_name_is_chosen_and_virtual_ones_are_skipped() {
    let v = vec![
        pair("lo", "00:00:00:00:00:00"),
        pair("docker0", "02:42:ac:11:00:01"),
        pair("br-1234", "02:42:aa:aa:aa:aa"),
        pair("veth1a2b", "ee:ee:ee:ee:ee:01"),
        pair("flannel.1", "ee:ee:ee:ee:ee:02"),
        pair("cni0", "ee:ee:ee:ee:ee:03"),
        pair("virbr0", "52:54:00:00:00:01"),
        pair("wlan0", "11:11:11:11:11:11"),
        pair("enp5s0", "AA:BB:CC:00:00:02"),
        pair("eth1", "aa:bb:cc:00:00:01"),
    ];
    // eth1 sorts before enp5s0? no: "enp5s0" < "eth1"
    assert_eq!(pick_wired_mac(&v).as_deref(), Some("aa:bb:cc:00:00:02"));
    assert_eq!(pick_wired_mac(&v[..8]), None, "wlan0 and the virtual ones are not wired");
    assert_eq!(pick_wired_mac(&[pair("eth0", "00:00:00:00:00:00"), pair("eth1", "not a mac")]), None, "an all-zero or malformed address is not a MAC");
    assert_eq!(pick_wired_mac(&[pair("eth0", "ff:ff:ff:ff:ff:ff")]), None);
    assert_eq!(pick_wired_mac(&[]), None);
}

#[test]
fn the_reader_makes_the_derived_label_and_falls_back_to_random_bytes_when_an_id_is_missing() {
    let ok = Fake { id: Some("abc123"), ifs: vec![("lo", "00:00:00:00:00:00"), ("eth0", "aa:bb:cc:dd:ee:01")] };
    let l = label_from_reader(&ok, [1, 2, 3]);
    assert_eq!(l, label_from_ids("abc123", "aa:bb:cc:dd:ee:01"));
    assert!(is_base36_label(&l));
    let no_id = Fake { id: None, ifs: vec![("eth0", "aa:bb:cc:dd:ee:01")] };
    assert_eq!(label_from_reader(&no_id, [0x0a, 0x1b, 0x2c]), "iyakki-0a1b2c");
    let empty_id = Fake { id: Some("  "), ifs: vec![("eth0", "aa:bb:cc:dd:ee:01")] };
    assert_eq!(label_from_reader(&empty_id, [0x0a, 0x1b, 0x2c]), "iyakki-0a1b2c");
    let no_wire = Fake { id: Some("abc123"), ifs: vec![("wlan0", "aa:bb:cc:dd:ee:01"), ("docker0", "02:42:00:00:00:01")] };
    assert_eq!(label_from_reader(&no_wire, [0x0a, 0x1b, 0x2c]), "iyakki-0a1b2c");
}

#[test]
fn the_folder_reader_reads_a_root_shaped_like_slash_and_only_physical_interfaces() {
    let root = std::env::temp_dir().join(format!("iyakki-ids-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("etc")).unwrap();
    std::fs::write(root.join("etc/machine-id"), "deadbeefdeadbeefdeadbeefdeadbeef\n").unwrap();
    for (n, mac, phys) in [("eth0", "aa:bb:cc:dd:ee:01", true), ("eth9", "aa:bb:cc:dd:ee:09", false), ("lo", "00:00:00:00:00:00", false)] {
        let d = root.join("sys/class/net").join(n);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("address"), format!("{mac}\n")).unwrap();
        if phys {
            std::fs::create_dir_all(d.join("device")).unwrap();
        }
    }
    let r = FsIds { root: root.clone() };
    assert_eq!(r.machine_id().as_deref(), Some("deadbeefdeadbeefdeadbeefdeadbeef"));
    let l = label_from_reader(&r, [9, 9, 9]);
    assert_eq!(l, label_from_ids("deadbeefdeadbeefdeadbeefdeadbeef", "aa:bb:cc:dd:ee:01"), "eth9 has no device entry, so it is virtual");
    let none = FsIds { root: root.join("nowhere") };
    assert_eq!(label_from_reader(&none, [9, 9, 9]), "iyakki-090909");
    let _ = std::fs::remove_dir_all(&root);
}
