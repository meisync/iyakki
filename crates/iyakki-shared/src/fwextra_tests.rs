//! The firmware helper's pure parts: the pinned manifest's text, the file names it may hold, the kernel log lines that ask for a
//! file, the version families, the plan grouped by vendor with its licence classes, the digest of what the person agreed to,
//! and the WHENCE excerpt. Nothing reads the disk, the network or the sysfs tree: the directory and download paths are not used.

use super::*;

const H64_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const H64_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const H64_D: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const COMMIT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A small manifest in the pinned file's own format.
fn fixture() -> String {
    format!(
        "# test manifest\n\
         tag 20261019\n\
         commit {COMMIT}\n\
         base https://example.org/fw/\n\
         snapshot 1000 {H64_A} https://example.org/snap.tar.gz\n\
         doc 10 {H64_A} WHENCE\n\
         doc 5 {H64_D} LICENSES/GPL-2.0\n\
         file 4 {H64_C} GPL-2.0 iwlwifi-cc-a0-72.ucode\n\
         file 4 {H64_C} GPL-2.0 iwlwifi-cc-a0-70.ucode\n\
         file 6 {H64_D} LICENCE.nvidia nvidia/tu10x/gsp.bin\n\
         file 3 {H64_C} GPL-2.0 x/z.bin\n\
         link x/y.bin z.bin\n\
         link a.bin a.bin\n"
    )
}

fn manifest() -> Manifest {
    parse_manifest(&fixture()).unwrap()
}

fn req(name: &str, driver: &str, device: &str) -> Request {
    Request { name: name.into(), driver: driver.into(), device: device.into() }
}

fn wifi_card() -> Dev {
    Dev { bus: "pci", id: "0000:00:14.3".into(), vendor: 0x8086, device: 0x2723, class: 0x028000, driver: "iwlwifi".into() }
}

#[test]
fn parse_manifest_reads_the_header_docs_files_and_links() {
    let m = manifest();
    assert_eq!(m.tag, "20261019");
    assert_eq!(m.commit, COMMIT);
    assert_eq!(m.base, "https://example.org/fw");
    assert_eq!((m.snapshot_size, m.snapshot_sha256.as_str()), (1000, H64_A));
    assert_eq!(m.snapshot_url, "https://example.org/snap.tar.gz");
    assert_eq!(m.docs.get("WHENCE"), Some(&(10, H64_A.to_string())));
    let f = &m.files["nvidia/tu10x/gsp.bin"];
    assert_eq!((f.size, f.tokens.as_slice()), (6, &["LICENCE.nvidia".to_string()][..]));
    assert_eq!(m.links.get("x/y.bin").map(String::as_str), Some("z.bin"));
}

#[test]
fn parse_manifest_names_the_line_of_a_line_it_does_not_understand() {
    let text = fixture().replace("link x/y.bin z.bin", "bogus line here");
    let err = parse_manifest(&text).unwrap_err();
    assert!(err.starts_with("firmware manifest, line 12: not understood"), "{err}");
}

#[test]
fn parse_manifest_needs_whence_files_a_tag_and_a_commit() {
    let no_whence = fixture().replace(&format!("doc 10 {H64_A} WHENCE\n"), "");
    assert!(parse_manifest(&no_whence).is_err(), "WHENCE is required");
    let no_files: String = fixture().lines().filter(|l| !l.starts_with("file ")).collect::<Vec<_>>().join("\n");
    assert_eq!(parse_manifest(&no_files).unwrap_err(), "firmware manifest: a tag, a commit, a base address, the snapshot hash, WHENCE and files are required");
}

#[test]
fn parse_manifest_refuses_a_zero_size_file_and_a_bad_hash() {
    let zero = fixture().replace("file 4 ", "file 0 ");
    assert_eq!(parse_manifest(&zero).unwrap_err(), "firmware manifest, line 8: a size or a sha256 is not valid");
    let bad_doc = fixture().replace(&format!("doc 5 {H64_D} LICENSES/GPL-2.0"), "doc 5 notahash LICENSES/GPL-2.0");
    assert_eq!(parse_manifest(&bad_doc).unwrap_err(), "firmware manifest, line 7: a sha256 is not valid");
}

#[test]
fn parse_manifest_leaves_out_unsafe_paths_and_absolute_link_targets_without_an_error() {
    let text = fixture() + &format!("file 4 {H64_C} GPL-2.0 ../escape.bin\nlink x/w.bin /etc/passwd\n");
    let m = parse_manifest(&text).unwrap();
    assert!(!m.files.contains_key("../escape.bin"));
    assert!(!m.links.contains_key("x/w.bin"));
}

#[test]
fn the_pinned_manifest_text_parses_and_carries_the_pinned_tag() {
    let m = parse_manifest(MANIFEST).expect("the pinned manifest parses");
    assert_eq!(m.tag, TAG);
    assert!(m.files.len() > 0 && m.docs.contains_key("WHENCE"));
}

#[test]
fn hex_takes_only_lowercase_hex_of_the_exact_length() {
    assert!(hex("00ff", 4));
    assert!(!hex("00FF", 4), "upper case is not accepted");
    assert!(!hex("00ff", 3));
    assert!(!hex("00fg", 4));
}

#[test]
fn safe_name_refuses_absolute_dotted_and_odd_names() {
    assert!(safe_name("lib/fw-1.2_x,y+z.bin"));
    assert!(!safe_name("/etc/x"));
    assert!(!safe_name("a/../b"));
    assert!(!safe_name(".hidden"));
    assert!(!safe_name("a b.bin"), "no space in a manifest name");
    assert!(!safe_name(""));
}

#[test]
fn normalise_collapses_slashes_and_dots_and_refuses_escapes() {
    assert_eq!(normalise("a//b/./c"), Some("a/b/c".to_string()));
    assert_eq!(normalise("a/x/../b"), Some("a/b".to_string()));
    assert_eq!(normalise("../x"), None);
    assert_eq!(normalise("./"), None);
}

#[test]
fn a_manifest_url_joins_the_base_path_and_pins_the_commit() {
    assert_eq!(manifest().url("x/z.bin"), format!("https://example.org/fw/x/z.bin?id={COMMIT}"));
}

#[test]
fn resolve_follows_a_link_in_its_own_folder_to_the_file() {
    let m = manifest();
    let r = m.resolve("x/y.bin").unwrap();
    assert_eq!((r.requested.as_str(), r.path.as_str()), ("x/y.bin", "x/z.bin"));
    assert_eq!(m.resolve("nope.bin"), None);
    assert_eq!(m.resolve("../y.bin"), None, "an unsafe request is never resolved");
}

#[test]
fn resolve_gives_up_on_a_link_that_points_at_itself() {
    assert_eq!(manifest().resolve("a.bin"), None);
}

#[test]
fn line_body_strips_the_syslog_or_bracket_prefix() {
    assert_eq!(line_body("Nov 1 host kernel: iwlwifi x"), "iwlwifi x");
    assert_eq!(line_body("[  1.250] iwlwifi y"), "iwlwifi y");
    assert_eq!(line_body("plain text"), "plain text");
}

#[test]
fn driver_and_device_read_the_first_word_and_a_pci_address() {
    assert_eq!(driver_and_device("iwlwifi 0000:00:14.3: loading"), ("iwlwifi".to_string(), "0000:00:14.3".to_string()));
    assert_eq!(driver_and_device("btusb usb1-2: x"), ("btusb".to_string(), String::new()), "a USB path is not taken as a device here");
    assert_eq!(driver_and_device("Direct firmware load for x"), (String::new(), String::new()));
    assert_eq!(driver_and_device("/usr/bin/x y"), (String::new(), String::new()));
    assert_eq!(driver_and_device(""), (String::new(), String::new()));
}

#[test]
fn clean_token_and_token_after_take_the_name_out_of_a_sentence() {
    assert_eq!(clean_token("\"a.bin\","), "a.bin");
    assert_eq!(clean_token("(x)"), "x");
    assert_eq!(token_after("firmware: failed to load fw/a.bin, retry", "firmware: failed to load "), Some("fw/a.bin"));
    assert_eq!(token_after("nothing here", "firmware: failed to load "), None);
}

#[test]
fn parse_log_lists_each_missing_file_once_in_the_order_of_the_log() {
    let log = "Nov 1 kernel: iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-cc-a0-72.ucode failed with error -2\n\
               [ 2.0] ath11k: firmware: failed to load ath11k/WCN.bin\n\
               Nov 1 kernel: usb 1-1: new device\n\
               Nov 1 kernel: iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-cc-a0-72.ucode failed with error -2\n";
    let got = parse_log(log, &manifest());
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], req("iwlwifi-cc-a0-72.ucode", "iwlwifi", "0000:00:14.3"));
    assert_eq!(got[1], req("ath11k/WCN.bin", "ath11k", ""));
}

#[test]
fn parse_log_reads_the_gpu_fetch_line_and_a_loose_line_only_for_a_served_name() {
    let log = "Nov 1 kernel: i915 0000:00:02.0: GT0: GuC firmware i915/mtl_guc_70.bin: fetch failed -ENOENT\n\
               Nov 1 kernel: Driver foo: firmware missing iwlwifi-cc-a0-72.ucode and unknown.bin\n";
    let got = parse_log(log, &manifest());
    let names: Vec<&str> = got.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["i915/mtl_guc_70.bin", "iwlwifi-cc-a0-72.ucode"], "unknown.bin is not in the release, so it is not asked for");
    assert_eq!(got[0].driver, "i915");
}

#[test]
fn family_key_groups_numbered_ucode_versions_and_ignores_other_names() {
    assert_eq!(family_key("iwlwifi-cc-a0-72.ucode"), Some("iwlwifi-cc-a0-*.ucode".to_string()));
    assert_eq!(family_key("a-7.ucode"), Some("a-*.ucode".to_string()));
    assert_eq!(family_key("brcm.ucode"), None, "no version number");
    assert_eq!(family_key("fw-72.bin"), None, "only .ucode files have versions");
}

#[test]
fn needs_keeps_the_first_served_version_and_lists_the_rest_as_alternatives() {
    let reqs = vec![req("iwlwifi-cc-a0-72.ucode", "iwlwifi", ""), req("iwlwifi-cc-a0-70.ucode", "iwlwifi", ""), req("x/z.bin", "x", "")];
    let (needs_v, alts) = needs(&reqs, &manifest());
    assert_eq!(needs_v.len(), 2);
    assert_eq!(needs_v[0].shown, "iwlwifi-cc-a0-*.ucode");
    assert_eq!(needs_v[0].resolved.as_ref().unwrap().path, "iwlwifi-cc-a0-72.ucode");
    assert_eq!(needs_v[1].shown, "x/z.bin");
    assert_eq!(alts, vec!["iwlwifi-cc-a0-70.ucode".to_string()]);
}

#[test]
fn needs_lists_a_version_the_release_lacks_only_when_no_other_version_is_served() {
    let missing = vec![req("iwlwifi-cc-a0-99.ucode", "iwlwifi", "")];
    let (v, alts) = needs(&missing, &manifest());
    assert_eq!(v.len(), 1);
    assert!(v[0].resolved.is_none());
    assert!(alts.is_empty());
    let mixed = vec![req("iwlwifi-cc-a0-99.ucode", "iwlwifi", ""), req("iwlwifi-cc-a0-72.ucode", "iwlwifi", "")];
    let (v2, alts2) = needs(&mixed, &manifest());
    assert_eq!(v2.len(), 1);
    assert_eq!(v2[0].resolved.as_ref().unwrap().path, "iwlwifi-cc-a0-72.ucode");
    assert_eq!(alts2, vec!["iwlwifi-cc-a0-99.ucode".to_string()]);
}

#[test]
fn family_of_gives_the_group_of_a_known_path_and_an_other_group_otherwise() {
    assert_eq!(family_of("iwlwifi-cc-a0-72.ucode"), ("intel-wifi".to_string(), "Intel Wi-Fi".to_string()));
    assert_eq!(family_of("nvidia/tu10x/gsp.bin").0, "nvidia");
    assert_eq!(family_of("foo/bar.bin"), ("other-foo".to_string(), "Other (foo)".to_string()));
}

#[test]
fn vendor_and_card_names_come_from_the_pci_ids() {
    assert_eq!(vendor_name(0x8086), "Intel");
    assert_eq!(vendor_name(0x1234), "");
    assert_eq!(known_name(0x8086, 0x2723), Some("Wi-Fi 6 AX200"));
    assert_eq!(known_name(0x8086, 0x1111), None);
    assert_eq!(dev_phrase(&wifi_card()), "your Wi-Fi card Intel Wi-Fi 6 AX200 (8086:2723)");
    let unknown = Dev { bus: "pci", id: "0000:01:00.0".into(), vendor: 0x1234, device: 0x5678, class: 0x030000, driver: String::new() };
    assert_eq!(dev_phrase(&unknown), "your graphics card (1234:5678)");
}

#[test]
fn class_label_reads_the_pci_class_and_recognises_usb_bluetooth() {
    let usb_bt = Dev { bus: "usb", id: "1-2".into(), vendor: 0x0a5c, device: 0x21e8, class: 0xe00101, driver: String::new() };
    assert_eq!(class_label(&usb_bt), "Bluetooth adapter");
    assert_eq!(class_label(&Dev { class: 0x020000, ..usb_bt.clone() }), "Ethernet card", "the class wins over the bus");
    assert_eq!(class_label(&Dev { bus: "pci", class: 0x040300, ..usb_bt }), "audio device");
}

#[test]
fn owner_finds_a_card_by_address_first_and_by_driver_second() {
    let devs = vec![wifi_card()];
    assert_eq!(owner(&req("f", "", "0000:00:14.3"), &devs).map(|d| d.device), Some(0x2723));
    assert!(owner(&req("f", "iwlwifi", "0000:99:00.0"), &devs).is_some(), "the driver that asked owns the card");
    assert!(owner(&req("f", "", ""), &devs).is_none());
}

#[test]
fn token_notes_give_the_licence_class_and_a_plain_line() {
    assert_eq!(token_note("LICENCE.iwlwifi_firmware").0, Class::Free);
    assert_eq!(token_note("LICENCE.mediatek").0, Class::VendorOnly);
    assert_eq!(token_note("LICENCE.tigon").0, Class::OldWording);
    assert_eq!(token_note("GPL-2.0").0, Class::Free);
    assert_eq!(token_note("Unheard-of.txt").0, Class::Agreement);
    assert!(token_note("LICENCE.nvidia").1.contains("only with processors designed by NVIDIA"));
}

#[test]
fn licence_classes_sort_from_free_to_vendor_only() {
    assert!(Class::Free < Class::OldWording && Class::OldWording < Class::Agreement && Class::Agreement < Class::VendorOnly);
}

#[test]
fn doc_paths_finds_the_licence_text_of_a_gpl_token_in_the_release() {
    let m = manifest();
    assert_eq!(doc_paths(&["GPLv2".to_string()], &m), vec!["LICENSES/GPL-2.0".to_string()]);
    assert!(doc_paths(&["LICENCE.unlisted".to_string()], &m).is_empty());
}

#[test]
fn build_plan_groups_by_vendor_and_puts_separate_groups_last() {
    let reqs = vec![req("nvidia/tu10x/gsp.bin", "nouveau", ""), req("iwlwifi-cc-a0-72.ucode", "iwlwifi", "0000:00:14.3")];
    let plan = build_plan(&reqs, &[wifi_card()], &manifest());
    assert_eq!(plan.groups.len(), 2);
    assert_eq!(plan.groups[0].key, "intel-wifi");
    assert_eq!(plan.groups[1].key, "nvidia");
    assert!(plan.groups[1].separate && !plan.groups[0].separate);
    assert_eq!(plan.groups[1].needs, NVIDIA_NEEDS);
    assert!(plan.unknown.is_empty() && plan.alternatives.is_empty());
    assert_eq!(plan.groups[0].files[0].why, "your Wi-Fi card Intel Wi-Fi 6 AX200 (8086:2723) needs iwlwifi-cc-a0-*.ucode");
    assert_eq!(plan.groups[1].class(), Class::VendorOnly);
    assert_eq!(plan.groups[0].class(), Class::Free);
}

#[test]
fn a_plan_selects_the_vendor_files_and_adds_a_separate_group_only_when_named() {
    let plan = build_plan(&[req("nvidia/tu10x/gsp.bin", "nouveau", ""), req("iwlwifi-cc-a0-72.ucode", "iwlwifi", "")], &[], &manifest());
    assert_eq!(plan.select(&[]).files.len(), 1);
    assert_eq!(plan.select(&["nvidia".to_string()]).files.len(), 2);
}

#[test]
fn a_plan_lists_its_groups_licences_and_missing_names_as_lines() {
    let plan = build_plan(&[req("iwlwifi-cc-a0-72.ucode", "iwlwifi", ""), req("nothere/none.bin", "x", "")], &[], &manifest());
    let lines = plan.lines();
    assert!(lines.contains(&"Intel Wi-Fi: 1 file(s), 0 KB. Free to redistribute with notice".to_string()), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("    licence GPL-2.0 (Free to redistribute with notice): ")));
    assert!(lines.contains(&format!("not in linux-firmware {TAG}: nothere/none.bin (nothing to download for it)")));
    assert!(!plan.is_empty());
    assert!(Plan::default().is_empty());
}

#[test]
fn a_selection_is_the_distinct_files_and_its_digest_changes_with_the_content() {
    let f = |path: &str, sha: &str| PlanFile { requested: path.into(), path: path.into(), size: 4, sha256: sha.into(), tokens: vec![], driver: String::new(), why: String::new() };
    let one = Selection { files: vec![f("a.bin", H64_C), f("a.bin", H64_C)] };
    assert_eq!(one.unique().len(), 1, "a link and its target are one file");
    let d1 = one.digest(&manifest());
    assert_eq!(d1.len(), 64);
    assert_eq!(d1, one.digest(&manifest()), "the digest is stable");
    let other = Selection { files: vec![f("a.bin", H64_D)] };
    assert_ne!(d1, other.digest(&manifest()));
}

#[test]
fn the_whence_excerpt_keeps_only_the_blocks_that_name_a_chosen_file() {
    let whence = "Driver: a\nFile: iwlwifi-cc-a0-72.ucode\n-----\nDriver: b\nFile: other.bin\n";
    let out = whence_excerpt(whence, &["iwlwifi-cc-a0-72.ucode".to_string()]);
    assert!(out.starts_with(&format!("WHENCE entries of linux-firmware {TAG}")));
    assert!(out.contains("Driver: a\nFile: iwlwifi-cc-a0-72.ucode"));
    assert!(!out.contains("other.bin"));
}

#[test]
fn check_bytes_compares_the_length_and_the_sha256() {
    let abc_sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(check_bytes("x", 3, abc_sha, b"abc"), Ok(()));
    assert_eq!(check_bytes("x", 4, abc_sha, b"abc"), Err("x has 3 bytes, not the expected 4".to_string()));
    assert!(check_bytes("x", 3, H64_A, b"abc").unwrap_err().starts_with("x has sha256 ba7816bf"));
}

#[test]
fn hex_numbers_and_tar_header_fields_read_their_digits() {
    assert_eq!(hex_u("0x8086"), Some(0x8086));
    assert_eq!(hex_u(" 1f "), Some(31));
    assert_eq!(hex_u("zz"), None);
    assert_eq!(octal(b"0000644\0junk"), 0o644);
    assert_eq!(octal(b""), 0);
    assert_eq!(cstr(b"name\0junk"), "name");
    assert_eq!(cstr(b"no-nul"), "no-nul");
}

#[test]
fn reload_list_names_each_loaded_driver_once_and_skips_gpu_drivers() {
    let files = vec![req("a", "iwlwifi", ""), req("b", "iwlwifi", ""), req("c", "amdgpu", ""), req("d", "", ""), req("e", "ath11k_pci", "")];
    let loaded = |d: &str| d != "ath11k_pci";
    assert_eq!(reload_list_of(&files, &loaded), vec!["iwlwifi".to_string()]);
}
