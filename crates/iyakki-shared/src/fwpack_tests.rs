use super::*;
use std::collections::HashSet;

const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn sample_table() -> String {
    format!("# pinned\ncommit {COMMIT}\nbase https://example.org/fw/\npack fw-test\ndoc 10 {SHA} LICENCE\nfile 20 {SHA} firmware/test.bin\n")
}

#[test]
fn valid_hex_accepts_lowercase_of_exact_length() {
    assert!(valid_hex(COMMIT, 40));
    assert!(valid_hex("00ff", 4));
}

#[test]
fn valid_hex_rejects_uppercase_length_and_other_chars() {
    assert!(!valid_hex("00FF", 4));
    assert!(!valid_hex("00ff", 3));
    assert!(!valid_hex("00fg", 4));
}

#[test]
fn hex16_reads_plain_and_prefixed_values() {
    assert_eq!(hex16("14c3"), Some(0x14c3));
    assert_eq!(hex16("0x10ec"), Some(0x10ec));
    assert_eq!(hex16("  10ec  "), Some(0x10ec));
}

#[test]
fn hex16_rejects_garbage_and_overflow() {
    assert_eq!(hex16("zz"), None);
    assert_eq!(hex16("12345"), None);
    assert_eq!(hex16(""), None);
}

#[test]
fn parse_table_reads_commit_base_and_files() {
    let t = parse_table(&sample_table()).unwrap();
    assert_eq!(t.commit, COMMIT);
    assert_eq!(t.base, "https://example.org/fw");
    assert_eq!(t.packs.len(), 1);
    assert_eq!(t.packs[0].id, "fw-test");
    assert_eq!(t.packs[0].docs.len(), 1);
    assert_eq!(t.packs[0].files.len(), 1);
}

#[test]
fn parse_table_keeps_entry_size_and_path() {
    let t = parse_table(&sample_table()).unwrap();
    let f = &t.packs[0].files[0];
    assert_eq!(f.size, 20);
    assert_eq!(f.path, "firmware/test.bin");
    assert_eq!(f.sha256, SHA);
    assert_eq!(t.packs[0].docs[0].path, "LICENCE");
}

#[test]
fn parse_table_skips_blank_and_comment_lines() {
    let text = format!("\n# a note\n{}", sample_table());
    assert!(parse_table(&text).is_ok());
}

#[test]
fn parse_table_rejects_missing_commit() {
    let text = format!("base https://example.org/fw\npack fw-test\ndoc 10 {SHA} LICENCE\nfile 20 {SHA} a.bin\n");
    let err = parse_table(&text).unwrap_err();
    assert!(err.contains("a commit, a base address"), "{err}");
}

#[test]
fn parse_table_rejects_unknown_line_with_its_number() {
    let err = parse_table("bogus line\n").unwrap_err();
    assert_eq!(err, "restricted-firmware table, line 1: not understood");
}

#[test]
fn parse_table_rejects_zero_size() {
    let text = format!("commit {COMMIT}\nbase https://example.org/fw\npack fw-test\ndoc 0 {SHA} LICENCE\n");
    let err = parse_table(&text).unwrap_err();
    assert_eq!(err, "restricted-firmware table, line 4: a size, a sha256 or a path is not valid");
}

#[test]
fn parse_table_rejects_non_numeric_size() {
    let text = format!("commit {COMMIT}\nbase https://example.org/fw\npack fw-test\ndoc ten {SHA} LICENCE\n");
    let err = parse_table(&text).unwrap_err();
    assert_eq!(err, "restricted-firmware table, line 4: the size is not a number");
}

#[test]
fn parse_table_rejects_bad_sha() {
    let text = format!("commit {COMMIT}\nbase https://example.org/fw\npack fw-test\ndoc 5 abc LICENCE\n");
    assert!(parse_table(&text).is_err());
}

#[test]
fn parse_table_rejects_file_before_any_pack() {
    let text = format!("commit {COMMIT}\nbase https://example.org/fw\nfile 20 {SHA} a.bin\n");
    let err = parse_table(&text).unwrap_err();
    assert_eq!(err, "restricted-firmware table, line 3: a file before any pack");
}

#[test]
fn parse_table_rejects_http_base() {
    let text = format!("commit {COMMIT}\nbase http://example.org/fw\npack fw-test\ndoc 10 {SHA} LICENCE\nfile 20 {SHA} a.bin\n");
    assert!(parse_table(&text).is_err());
}

#[test]
fn table_pack_lookup() {
    let t = parse_table(&sample_table()).unwrap();
    assert!(t.pack("fw-test").is_some());
    assert!(t.pack("fw-other").is_none());
}

#[test]
fn table_url_pins_the_commit() {
    let t = Table { commit: "abc".into(), base: "https://h/x".into(), packs: vec![], ..Default::default() };
    assert_eq!(t.url("a.bin"), "https://h/x/a.bin?id=abc");
}

#[test]
fn pack_files_total_bytes_of_definition() {
    let t = parse_table(&sample_table()).unwrap();
    let p = t.pack("fw-test").unwrap();
    let total: u64 = p.files.iter().chain(&p.docs).map(|e| e.size).sum();
    assert_eq!(total, 30);
}

#[test]
fn def_for_pack_finds_known_pack() {
    let d = def_for_pack("fw-qualcomm-bt").unwrap();
    assert_eq!(d.table_id, "qualcomm-bt");
}

#[test]
fn def_for_pack_unknown_is_none() {
    assert!(def_for_pack("fw-unknown").is_none());
}

#[test]
fn def_pack_ids_are_unique() {
    let ids: HashSet<&str> = DEFS.iter().map(|d| d.pack_id).collect();
    assert_eq!(ids.len(), DEFS.len());
}

#[test]
fn def_from_item_id_matches_def_for_pack() {
    let a = Def::from_item_id("fw-mediatek").map(|d| d.table_id);
    let b = def_for_pack("fw-mediatek").map(|d| d.table_id);
    assert_eq!(a, b);
    assert!(a.is_some());
}

#[test]
fn reboot_pending_needs_install_reboot_and_recent_time() {
    let o = Outcome { at: 1000, installed: true, reboot_needed: true, ..Default::default() };
    assert!(reboot_pending(&o, 1100, 200));
    assert!(!reboot_pending(&o, 1100, 50));
}

#[test]
fn reboot_pending_false_when_not_installed() {
    let o = Outcome { at: 1000, installed: false, reboot_needed: true, ..Default::default() };
    assert!(!reboot_pending(&o, 1100, 200));
}

#[test]
fn reboot_pending_false_when_no_reboot_needed() {
    let o = Outcome { at: 1000, installed: true, reboot_needed: false, ..Default::default() };
    assert!(!reboot_pending(&o, 1100, 200));
}
