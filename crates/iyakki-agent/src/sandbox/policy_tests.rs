//! Unit tests for the sandbox policy: the switched-off policy and how a tenant's values are read into it.

use super::*;
use serde_json::json;

fn values(v: Value) -> BTreeMap<String, Value> {
    v.as_object().unwrap().iter().map(|(k, x)| (k.clone(), x.clone())).collect()
}

#[test]
fn the_switched_off_policy_refuses_every_tier_and_keeps_the_defaults_that_are_safe() {
    let p = SandboxPolicy::off();
    assert!(!p.enabled);
    assert!(p.tiers.is_empty());
    assert!(!p.allows_tier(Tier::Job));
    assert_eq!(p.max.cpu_m, 0);
    assert_eq!(p.max.output_kib, 0);
    assert_eq!(p.cli_role, "tenant_admin");
    assert_eq!(p.audit_retention_days, 90);
    assert_eq!(p.k3s_environment, "dev");
    assert_eq!(p.proxy, ProxyTarget::default());
    assert!(p.namespace.is_empty());
}

#[test]
fn the_proxy_target_default_is_the_egress_service_on_port_3128() {
    let t = ProxyTarget::default();
    assert_eq!(t.app_label, "iyakki-egress");
    assert_eq!(t.service, "iyakki-egress");
    assert_eq!(t.port, 3128);
}

#[test]
fn an_empty_configuration_reads_as_the_documented_defaults() {
    let p = SandboxPolicy::from_values(true, &BTreeMap::new());
    assert!(p.enabled);
    assert!(p.tiers.is_empty());
    assert_eq!(p.cli_role, "tenant_admin");
    assert_eq!(p.per_person, 1);
    assert_eq!(p.per_team, 1);
    assert_eq!(p.queue_timeout_secs, 1);
    assert_eq!(p.browser_download_mib, 64);
    assert_eq!(p.browser_session_secs, 300);
    assert_eq!(p.max.output_kib, 256);
    assert_eq!(p.max.cpu_m, 0);
    assert!(!p.browser_named_profile);
    assert!(p.network_modes.is_empty());
}

#[test]
fn unknown_tier_names_are_dropped_and_the_rest_keep_their_order() {
    let p = SandboxPolicy::from_values(true, &values(json!({"tiers": ["job", "bogus", "wasm"]})));
    assert_eq!(p.tiers, vec![Tier::Job, Tier::Wasm]);
    assert!(p.allows_tier(Tier::Wasm));
    assert!(!p.allows_tier(Tier::Browser));
}

#[test]
fn the_browser_tier_needs_the_browser_flag() {
    let off = SandboxPolicy::from_values(true, &values(json!({"tiers": ["job", "browser"]})));
    assert_eq!(off.tiers, vec![Tier::Job]);
    let on = SandboxPolicy::from_values(true, &values(json!({"tiers": ["job", "browser"], "browser": true})));
    assert_eq!(on.tiers, vec![Tier::Job, Tier::Browser]);
    assert!(on.browser);
}

#[test]
fn the_namespace_tier_needs_the_user_namespace_acknowledgement() {
    let no_ack = SandboxPolicy::from_values(true, &values(json!({"tiers": ["namespace", "job"]})));
    assert_eq!(no_ack.tiers, vec![Tier::Job]);
    let ack = SandboxPolicy::from_values(true, &values(json!({"tiers": ["namespace", "job"], "userns_ack": true})));
    assert_eq!(ack.tiers, vec![Tier::Namespace, Tier::Job]);
    assert!(ack.userns_ack);
}

#[test]
fn a_direct_network_mode_is_dropped_whatever_the_configuration_says() {
    let p = SandboxPolicy::from_values(true, &values(json!({"network_modes": ["none", "direct", "proxy", "nonsense"]})));
    assert_eq!(p.network_modes, vec![NetMode::None, NetMode::Proxy]);
}

#[test]
fn the_limits_are_read_as_numbers_and_the_output_cap_is_fixed() {
    let p = SandboxPolicy::from_values(true, &values(json!({"max_cpu_m": 2000, "max_mem_mib": 4096, "max_pids": 128, "max_seconds": 600, "max_workspace_mib": 1024, "output_kib": 1})));
    assert_eq!(p.max.cpu_m, 2000);
    assert_eq!(p.max.mem_mib, 4096);
    assert_eq!(p.max.pids, 128);
    assert_eq!(p.max.seconds, 600);
    assert_eq!(p.max.workspace_mib, 1024);
    assert_eq!(p.max.output_kib, 256, "the output cap is not configurable");
}

#[test]
fn the_named_browser_profile_is_only_the_word_named() {
    let named = SandboxPolicy::from_values(true, &values(json!({"browser_profile": "named"})));
    assert!(named.browser_named_profile);
    let other = SandboxPolicy::from_values(true, &values(json!({"browser_profile": "shared"})));
    assert!(!other.browser_named_profile);
}

#[test]
fn text_settings_are_read_and_default_when_missing() {
    let p = SandboxPolicy::from_values(true, &values(json!({"runtime_class": "gvisor", "cli_role": "admin", "k3s_environment": "prod", "browser_image": "img:1", "cli_image": "tools:2"})));
    assert_eq!(p.runtime_class.as_deref(), Some("gvisor"));
    assert_eq!(p.cli_role, "admin");
    assert_eq!(p.k3s_environment, "prod");
    assert_eq!(p.browser_image, "img:1");
    assert_eq!(p.cli_image, "tools:2");
    let bare = SandboxPolicy::from_values(true, &BTreeMap::new());
    assert_eq!(bare.runtime_class, None);
    assert_eq!(bare.browser_image, "");
}

#[test]
fn the_lists_of_registries_domains_and_patterns_are_read_as_strings() {
    let p = SandboxPolicy::from_values(true, &values(json!({"allowed_registries": ["docker.io", 7], "browser_domains": ["example.com"], "approval_patterns": ["kubectl apply"]})));
    assert_eq!(p.allowed_registries, vec!["docker.io".to_string()]);
    assert_eq!(p.browser_domains, vec!["example.com".to_string()]);
    assert_eq!(p.approval_patterns, vec!["kubectl apply".to_string()]);
}
