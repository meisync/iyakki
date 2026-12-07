//! Unit tests for the component manifest: names, versions, ranges, entries and the signed document's shape.

use super::*;

fn sha(c: &str) -> String {
    c.repeat(64 / c.len())
}

fn entry(component: &str, version: &str) -> Entry {
    Entry {
        component: component.into(),
        version: version.into(),
        sha256: sha("ab"),
        size: 10,
        requires: BTreeMap::new(),
        channel: "stable".into(),
        built_from: String::new(),
        delta: vec![],
        install_path: String::new(),
        added: 0,
    }
}

fn record(component: &str, version: &str) -> Record {
    Record { entry: entry(component, version), owner: "admin".into(), yanked: None, purged: false }
}

#[test]
fn a_component_name_is_lowercase_two_to_twenty_four_long() {
    assert!(valid_component_name("kernel"));
    assert!(valid_component_name("kernel-layer"));
    assert!(valid_component_name("ab"));
    assert!(!valid_component_name("k"));
    assert!(!valid_component_name("Kernel"));
    assert!(!valid_component_name("1core"));
    assert!(!valid_component_name("core_x"));
    assert!(!valid_component_name(&"a".repeat(25)));
    assert!(valid_component_name(&"a".repeat(24)));
}

#[test]
fn a_sha_is_sixty_four_lowercase_hex_characters() {
    assert!(is_sha(&sha("0")));
    assert!(is_sha(&sha("f")));
    assert!(!is_sha(&sha("A")));
    assert!(!is_sha(&sha("g")));
    assert!(!is_sha(&"a".repeat(63)));
    assert!(!is_sha(&"a".repeat(65)));
}

#[test]
fn a_version_is_digits_and_dots_with_an_optional_pre_part() {
    assert!(valid_version("1107"));
    assert!(valid_version("6.12.5"));
    assert!(valid_version("0.1.0-alpha.3"));
    assert!(!valid_version(""));
    assert!(!valid_version("1..2"));
    assert!(!valid_version("1.2.x"));
    assert!(!valid_version("v1.2"));
}

#[test]
fn an_install_path_is_a_boot_or_efi_path_or_a_plain_absolute_path() {
    assert!(valid_install_path("boot/bzImage"));
    assert!(valid_install_path("EFI/BOOT/bootx64.efi"));
    assert!(valid_install_path("/usr/bin/iyakki"));
    assert!(!valid_install_path("/"));
    assert!(!valid_install_path("etc/passwd"));
    assert!(!valid_install_path("boot/../x"));
    assert!(!valid_install_path("/usr/bin/a b"));
    assert!(!valid_install_path("/usr/bin/a;rm"));
}

#[test]
fn the_default_install_path_is_known_for_four_components_only() {
    assert_eq!(default_install_path("kernel"), Some("boot/bzImage"));
    assert_eq!(default_install_path("boot"), Some("boot/initrd-lean"));
    assert_eq!(default_install_path("base"), Some("boot/root.sfs"));
    assert_eq!(default_install_path("core"), Some("/usr/bin/iyakki"));
    assert_eq!(default_install_path("kernel-layer"), None);
    assert_eq!(default_install_path("apps"), None);
}

#[test]
fn only_the_core_and_the_kernel_layer_restart_services_and_the_rest_restart_the_machine() {
    assert_eq!(restart_of("core"), Restart::Services);
    assert_eq!(restart_of("kernel-layer"), Restart::Services);
    assert_eq!(restart_of("kernel"), Restart::Machine);
    assert_eq!(restart_of("boot"), Restart::Machine);
    assert_eq!(restart_of("base"), Restart::Machine);
    assert_eq!(restart_of("anything-else"), Restart::Machine);
}

#[test]
fn a_star_range_matches_every_version_and_keeps_its_text() {
    let r = Range::parse(" * ").unwrap();
    assert_eq!(r.text(), "*");
    assert!(r.matches("0.0.1"));
    assert!(r.matches("6.12.5"));
}

#[test]
fn a_bare_version_range_is_exact() {
    let r = Range::parse("1107").unwrap();
    assert!(r.matches("1107"));
    assert!(!r.matches("1108"));
    assert!(!r.matches("1106"));
}

#[test]
fn a_greater_or_equal_range_is_open_upwards() {
    let r = Range::parse(">=6.12").unwrap();
    assert!(r.matches("6.12"));
    assert!(r.matches("7"));
    assert!(!r.matches("6.11.9"));
}

#[test]
fn a_dotted_pair_is_from_the_first_version_up_to_but_not_including_the_second() {
    let r = Range::parse("6.12..6.13").unwrap();
    assert!(r.matches("6.12"));
    assert!(r.matches("6.12.9"));
    assert!(!r.matches("6.13"));
    assert!(!r.matches("6.11"));
}

#[test]
fn comma_and_space_joined_comparators_must_all_hold() {
    let r = Range::parse(">=6.12, <7").unwrap();
    assert!(r.matches("6.99"));
    assert!(!r.matches("7.0"));
    assert!(!r.matches("6.11"));
}

#[test]
fn a_pre_release_sorts_before_its_release_and_by_its_number() {
    let r = Range::parse(">=0.1.0-alpha.1").unwrap();
    assert!(r.matches("0.1.0-alpha.3"));
    assert!(r.matches("0.1.0"));
    assert!(Range::parse("<0.1.0").unwrap().matches("0.1.0-alpha.3"));
}

#[test]
fn a_range_that_is_empty_or_malformed_is_refused() {
    assert!(Range::parse("").is_err());
    assert!(Range::parse("   ").is_err());
    assert!(Range::parse(">").is_err());
    assert!(Range::parse(">=bad").is_err());
    assert!(Range::parse("6.12..bad").is_err());
    let e = Range::parse("zz").unwrap_err();
    assert!(e.contains("\"zz\" is not a version"), "{e}");
}

#[test]
fn check_requires_accepts_an_empty_map_and_a_valid_range_for_a_component() {
    assert_eq!(check_requires(&BTreeMap::new(), "core"), Ok(()));
    let mut r = BTreeMap::new();
    r.insert("kernel".to_string(), ">=6.12".to_string());
    assert_eq!(check_requires(&r, "core"), Ok(()));
}

#[test]
fn check_requires_refuses_a_component_that_requires_itself_and_a_bad_name() {
    let mut r = BTreeMap::new();
    r.insert("kernel".to_string(), ">=6.12".to_string());
    assert_eq!(check_requires(&r, "kernel"), Err("requires: kernel cannot require itself".to_string()));
    let mut bad = BTreeMap::new();
    bad.insert("Kernel".to_string(), ">=1".to_string());
    assert!(check_requires(&bad, "core").unwrap_err().contains("\"Kernel\" is not a name"));
}

#[test]
fn check_requires_takes_an_exact_text_for_a_name_that_is_not_a_component() {
    let mut ok = BTreeMap::new();
    ok.insert("abi".to_string(), "v2".to_string());
    assert_eq!(check_requires(&ok, "core"), Ok(()));
    let mut blank = BTreeMap::new();
    blank.insert("abi".to_string(), "   ".to_string());
    assert!(check_requires(&blank, "core").unwrap_err().starts_with("requires abi: give the exact value"));
}

#[test]
fn check_requires_refuses_more_than_eight_names() {
    let r: BTreeMap<String, String> = (0..9).map(|i| (format!("n{i}"), "x".to_string())).collect();
    assert_eq!(check_requires(&r, "core"), Err("requires lists at most 8 names".to_string()));
}

#[test]
fn check_entry_accepts_a_complete_entry() {
    assert_eq!(check_entry(&entry("core", "1107")), Ok(()));
}

#[test]
fn check_entry_refuses_a_component_name_or_version_that_is_not_valid() {
    assert_eq!(check_entry(&entry("Core", "1107")), Err("\"Core\" is not a component name".to_string()));
    let e = check_entry(&entry("core", "1.x")).unwrap_err();
    assert_eq!(e, "core \"1.x\": not a version (digits and dots, optional -pre)");
}

#[test]
fn check_entry_needs_a_sha_and_a_non_zero_size() {
    let mut no_size = entry("core", "1107");
    no_size.size = 0;
    assert_eq!(check_entry(&no_size).unwrap_err(), "core 1107: needs the SHA-256 and the size of its artifact");
    let mut bad_sha = entry("core", "1107");
    bad_sha.sha256 = "zz".into();
    assert!(check_entry(&bad_sha).is_err());
}

#[test]
fn check_entry_limits_built_from_to_one_hundred_twenty_characters() {
    let mut e = entry("core", "1107");
    e.built_from = "b".repeat(120);
    assert_eq!(check_entry(&e), Ok(()));
    e.built_from = "b".repeat(121);
    assert_eq!(check_entry(&e), Err("built_from is at most 120 characters".to_string()));
}

#[test]
fn check_entry_refuses_an_install_path_an_update_may_not_write() {
    let mut e = entry("core", "1107");
    e.install_path = "etc/x".into();
    let err = check_entry(&e).unwrap_err();
    assert!(err.contains("install_path \"etc/x\" is not a path an update may write"), "{err}");
    e.install_path = "boot/bzImage".into();
    assert_eq!(check_entry(&e), Ok(()));
}

#[test]
fn check_entry_allows_eight_deltas_and_refuses_nine() {
    let d = |from: String| Delta { from_sha256: from, sha256: sha("cd"), size: 5 };
    let mut e = entry("core", "1107");
    e.delta = (0..8).map(|i| d(format!("{:064x}", i + 1))).collect();
    assert_eq!(check_entry(&e), Ok(()));
    e.delta.push(d(format!("{:064x}", 99)));
    assert_eq!(check_entry(&e), Err("at most 8 deltas per version".to_string()));
}

#[test]
fn check_entry_refuses_a_delta_from_the_entry_itself_or_a_repeated_base() {
    let mut e = entry("core", "1107");
    e.delta = vec![Delta { from_sha256: sha("ab"), sha256: sha("cd"), size: 5 }];
    assert_eq!(check_entry(&e).unwrap_err(), "core 1107: a delta from itself or two deltas from the same version");
    let base = sha("12");
    e.delta = vec![Delta { from_sha256: base.clone(), sha256: sha("cd"), size: 5 }, Delta { from_sha256: base, sha256: sha("ef"), size: 6 }];
    assert_eq!(check_entry(&e).unwrap_err(), "core 1107: a delta from itself or two deltas from the same version");
}

#[test]
fn check_entry_refuses_a_delta_with_no_size() {
    let mut e = entry("core", "1107");
    e.delta = vec![Delta { from_sha256: sha("12"), sha256: sha("cd"), size: 0 }];
    assert_eq!(check_entry(&e).unwrap_err(), "core 1107: a delta needs from_sha256, sha256 and size");
}

#[test]
fn a_release_label_needs_a_version_and_a_short_variant_name() {
    let ok = ReleaseLabel { version: "0.1.0-alpha.3".into(), variant: "pc".into() };
    assert_eq!(ok.check(), Ok(()));
    let bad_version = ReleaseLabel { version: "x".into(), variant: "pc".into() };
    assert!(bad_version.check().unwrap_err().contains("is not a version"));
    let empty_variant = ReleaseLabel { version: "1".into(), variant: String::new() };
    assert!(empty_variant.check().unwrap_err().contains("is 1 to 24 letters"));
    let spaced = ReleaseLabel { version: "1".into(), variant: "a b".into() };
    assert!(spaced.check().is_err());
}

#[test]
fn the_signed_document_lists_live_components_in_order_and_keeps_yanks_apart() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let mut yanked = record("core", "1105");
    yanked.yanked = Some("bad build".into());
    let mut purged = record("base", "3");
    purged.purged = true;
    let records = vec![record("core", "1107"), record("kernel", "6.12.5"), record("core", "1106"), yanked, purged];
    let doc: Value = serde_json::from_str(&build_doc("store-1", 4, 1_700_000_000, &records, &key)).unwrap();
    assert_eq!(doc["v"], 1);
    assert_eq!(doc["id"], "store-1");
    assert_eq!(doc["serial"], 4);
    let names: Vec<(String, String)> = doc["components"].as_array().unwrap().iter().map(|c| (c["component"].as_str().unwrap().to_string(), c["version"].as_str().unwrap().to_string())).collect();
    assert_eq!(names, vec![("core".to_string(), "1106".to_string()), ("core".to_string(), "1107".to_string()), ("kernel".to_string(), "6.12.5".to_string())]);
    let y = doc["yanked"].as_array().unwrap();
    assert_eq!(y.len(), 1);
    assert_eq!(y[0]["version"], "1105");
    assert_eq!(y[0]["reason"], "bad build");
    assert!(doc.get("release").is_none());
    assert!(doc["sig"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
}

