//! Unit tests for the tenant config schema helpers: kind names, vault references, default secret names and the value checks.

use super::*;
use crate::tenantconfig::{Item, DEFAULT_NAME};

fn item(kind: &str, name: &str, ns: Option<&str>) -> Item {
    Item { kind: kind.into(), name: name.into(), namespace: ns.map(Into::into), enabled: true, managed: false, values: Default::default() }
}

#[test]
fn a_kind_is_found_by_its_dotted_id() {
    assert_eq!(kind_from_url("k3s.cluster").map(|k| k.id), Some("k3s.cluster"));
}

#[test]
fn a_kind_is_found_by_its_url_form_with_a_dash() {
    assert_eq!(kind_from_url("k3s-cluster").map(|k| k.id), Some("k3s.cluster"));
    assert_eq!(kind_from_url("storage-quota").map(|k| k.id), Some("storage.quota"));
}

#[test]
fn an_unknown_kind_is_none() {
    assert!(kind_from_url("no-such-kind").is_none());
}

#[test]
fn the_planned_kinds_are_not_built_yet() {
    assert!(PLANNED.contains(&"sso"));
    assert!(kind("sso").is_none());
}

#[test]
fn a_vault_reference_splits_into_namespace_and_name() {
    assert_eq!(SecretRef::parse("vault:models.provider/api-key"), Some(SecretRef { ns: "models.provider".into(), name: "api-key".into() }));
}

#[test]
fn a_vault_reference_text_is_what_it_was_parsed_from() {
    assert_eq!(SecretRef::parse("vault:models/k1").map(|r| r.text()), Some("vault:models/k1".to_string()));
}

#[test]
fn a_team_vault_reference_keeps_the_team_and_name() {
    assert_eq!(SecretRef::parse("vault:team/alpha/key-1"), Some(SecretRef { ns: "team".into(), name: "alpha/key-1".into() }));
    assert_eq!(SecretRef::parse("vault:team/alpha/key-1").map(|r| r.text()), Some("vault:team/alpha/key-1".to_string()));
}

#[test]
fn a_malformed_vault_reference_is_none() {
    assert!(SecretRef::parse("models/x").is_none());
    assert!(SecretRef::parse("vault:Models/x").is_none());
    assert!(SecretRef::parse("vault:models/").is_none());
    assert!(SecretRef::parse("vault:team/alpha").is_none());
    assert!(SecretRef::parse("vault:team/al pha/k").is_none());
}

#[test]
fn a_vault_name_over_ninety_six_characters_is_none() {
    assert!(SecretRef::parse(&format!("vault:models/{}", "a".repeat(97))).is_none());
    assert!(SecretRef::parse(&format!("vault:models/{}", "a".repeat(96))).is_some());
}

#[test]
fn a_default_secret_name_is_the_field_in_the_kind_namespace() {
    let spec = kind("models.provider").unwrap();
    assert_eq!(default_ref(spec, &item("models.provider", DEFAULT_NAME, None), "api_key"), "vault:models.provider/api-key");
}

#[test]
fn a_named_item_is_part_of_its_default_secret_name() {
    let spec = kind("models.provider").unwrap();
    assert_eq!(default_ref(spec, &item("models.provider", "Lab_1", None), "api_key"), "vault:models.provider/lab-1-api-key");
}

#[test]
fn a_secret_of_a_team_item_goes_into_the_team_slice_of_the_vault() {
    let spec = kind("models.provider").unwrap();
    assert_eq!(default_ref(spec, &item("models.provider", DEFAULT_NAME, Some("alpha")), "api_key"), "vault:team/alpha/models-provider-api-key");
}

#[test]
fn a_cluster_credential_must_start_with_its_name_prefix() {
    assert_eq!(k3s_ref_prefix(&item("k3s.cluster", "main", None)), "main-");
    assert_eq!(k3s_ref_prefix(&item("k3s.cluster", "main", Some("alpha"))), "alpha-main-");
}

#[test]
fn a_plain_lowercase_host_is_accepted() {
    assert!(host_ok("example.com"));
    assert!(host_ok("a-b.example.org"));
}

#[test]
fn a_host_with_a_bad_label_or_capitals_is_refused() {
    assert!(!host_ok("-x.com"));
    assert!(!host_ok("x-.com"));
    assert!(!host_ok("Example.com"));
    assert!(!host_ok("a..b"));
    assert!(!host_ok(""));
}

#[test]
fn a_host_pattern_allows_a_leading_wildcard_label() {
    assert!(host_pattern_ok("*.example.com"));
    assert!(host_pattern_ok("*"));
    assert!(!host_pattern_ok("*example.com"));
}

#[test]
fn an_https_url_is_accepted_and_plain_http_is_not_without_cluster_http() {
    assert!(url_ok("https://example.com/path", false));
    assert!(!url_ok("http://example.com", false));
}

#[test]
fn a_url_with_user_info_or_a_six_digit_port_is_refused() {
    assert!(!url_ok("https://user@example.com", false));
    assert!(!url_ok("https://example.com:123456", false));
    assert!(url_ok("https://example.com:12345", false));
}

#[test]
fn a_url_with_a_space_or_over_300_characters_is_refused() {
    assert!(!url_ok("https://example.com/a b", false));
    assert!(!url_ok(&format!("https://example.com/{}", "a".repeat(300)), false));
}

#[test]
fn a_registry_allows_a_wildcard_and_a_numeric_port() {
    assert!(check_str(Check::Registry, "*.example.com:5000"));
    assert!(check_str(Check::Registry, "*"));
    assert!(!check_str(Check::Registry, "example.com:abc"));
}

#[test]
fn a_model_name_uses_its_own_character_set() {
    assert!(check_str(Check::Model, "gpt-4o.mini/v1:beta"));
    assert!(!check_str(Check::Model, "gpt 4o"));
}

#[test]
fn a_label_allows_equals_and_slashes_but_not_spaces() {
    assert!(check_str(Check::Label, "team=ops/x"));
    assert!(!check_str(Check::Label, "a b"));
}

#[test]
fn free_text_refuses_control_characters() {
    assert!(check_str(Check::Free, "hello world"));
    assert!(!check_str(Check::Free, "a\nb"));
}

#[test]
fn a_range_is_an_ipv4_network_with_a_prefix_up_to_32() {
    assert!(check_str(Check::Range, "192.168.0.0/24"));
    assert!(!check_str(Check::Range, "192.168.0.0/33"));
    assert!(!check_str(Check::Range, "10.0.0.256/8"));
    assert!(check_str(Check::Range, "example.com"));
}

#[test]
fn a_host_check_refuses_a_wildcard() {
    assert!(check_str(Check::Host, "example.com"));
    assert!(!check_str(Check::Host, "*.example.com"));
}
