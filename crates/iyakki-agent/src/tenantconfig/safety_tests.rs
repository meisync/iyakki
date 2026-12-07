//! Unit tests for the safety rules that are pure: the overall severity, the unacknowledged warnings, the key look-alike check,
//! address ranges and the server-side-request-forgery check.

use super::*;

fn warning(code: &'static str, severity: &'static str) -> Warning {
    Warning { code, severity, field: "f".into(), text: "t".into() }
}

#[test]
fn the_overall_severity_is_the_worst_one_present() {
    assert_eq!(highest(&[]), "none");
    assert_eq!(highest(&[warning("a", "info")]), "info");
    assert_eq!(highest(&[warning("a", "info"), warning("b", "warn")]), "warn");
    assert_eq!(highest(&[warning("b", "warn"), warning("c", "block")]), "block");
}

#[test]
fn a_warning_is_unacknowledged_until_the_admin_names_its_code() {
    let w = vec![warning("x.one", "warn"), warning("x.two", "warn"), warning("x.info", "info")];
    assert_eq!(unacknowledged(&w, &["x.one".to_string()]), vec!["x.two"]);
    assert_eq!(unacknowledged(&w, &[]), vec!["x.one", "x.two"]);
    let twice = vec![warning("x.same", "warn"), warning("x.same", "warn")];
    assert_eq!(unacknowledged(&twice, &[]), vec!["x.same"]);
}

#[test]
fn a_range_covers_its_addresses_and_a_name_pattern_covers_its_subdomains() {
    assert!(range_covers("10.0.0.0/8", "10.1.2.3"));
    assert!(!range_covers("10.0.0.0/8", "11.0.0.1"));
    assert!(range_covers("10.0.0.0/0", "203.0.113.5"));
    assert!(!range_covers("10.0.0.0/33", "10.0.0.1"));
    assert!(range_covers("*.example.com", "a.example.com"));
    assert!(!range_covers("*.example.com", "example.com"));
    assert!(range_covers("example.com", "example.com"));
    assert!(!range_covers("10.0.0.0/8", "example.com"));
}

#[test]
fn a_secret_looking_value_is_one_with_a_known_prefix_or_a_credential_in_the_url() {
    assert!(looks_like_key("sk-abcdefghijklmnop"));
    assert!(!looks_like_key("sk-short"));
    assert!(looks_like_key("https://x.example/?token=1"));
    assert!(looks_like_key("https://user@x.example/path"));
    assert!(!looks_like_key("https://x.example/path"));
    assert!(!looks_like_key("plain words here"));
}

#[test]
fn metadata_and_link_local_addresses_are_refused_whatever_the_tenant_lists() {
    let cfg = Config::default();
    let internal = vec!["169.254.0.0/16".to_string()];
    assert_eq!(ssrf_problem("169.254.169.254", &cfg, &internal, &[], false).as_deref(), Some("metadata and link-local addresses are never allowed"));
    assert_eq!(ssrf_problem("metadata.google.internal", &cfg, &[], &[], false).as_deref(), Some("metadata and link-local addresses are never allowed"));
}

#[test]
fn loopback_is_refused_unless_the_tenant_allows_the_same_host() {
    let cfg = Config::default();
    assert_eq!(ssrf_problem("localhost", &cfg, &[], &[], false).as_deref(), Some("loopback is only for development when the tenant allows the same host"));
    assert_eq!(ssrf_problem("127.0.0.1", &cfg, &[], &[], true), None);
}

#[test]
fn an_address_the_tenant_denies_is_refused_before_the_internal_list_is_read() {
    let cfg = Config::default();
    let internal = vec!["192.0.2.0/24".to_string()];
    assert_eq!(ssrf_problem("192.0.2.9", &cfg, &internal, &["192.0.2.0/24".to_string()], false).as_deref(), Some("the tenant denies this address range"));
    assert_eq!(ssrf_problem("192.0.2.9", &cfg, &internal, &[], false), None);
    assert_eq!(ssrf_problem("198.51.100.7", &cfg, &internal, &[], false).as_deref(), Some("the address is not on the tenant's list of allowed internal hosts"));
}
