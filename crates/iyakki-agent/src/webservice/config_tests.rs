//! Unit tests for the web service configuration: parsing, the refusals of `check`, overrides and the network-block parser.

use super::*;

fn with(f: impl FnOnce(&mut ServiceConfig)) -> ServiceConfig {
    let mut c = ServiceConfig::default();
    f(&mut c);
    c
}

#[test]
fn the_default_configuration_is_loopback_on_port_8444_and_passes_the_check() {
    let c = ServiceConfig::default();
    assert_eq!(c.listen, "127.0.0.1:8444");
    assert_eq!(c.profile, "agent-api");
    assert_eq!(c.limits.requests_per_minute, 60);
    let checked = c.check().unwrap();
    assert_eq!(checked.addr.to_string(), "127.0.0.1:8444");
}

#[test]
fn an_empty_document_reads_as_the_defaults_and_an_unknown_key_is_refused() {
    assert_eq!(ServiceConfig::parse("{}").unwrap(), ServiceConfig::default());
    let e = ServiceConfig::parse("{\"bogus\": 1}").unwrap_err();
    assert!(e.starts_with("service config:"), "{e}");
}

#[test]
fn a_listen_address_must_be_an_ip_and_a_port() {
    let e = with(|c| c.listen = "localhost:8444".into()).check().unwrap_err();
    assert!(e.starts_with("listen: \"localhost:8444\" is not ip:port"), "{e}");
}

#[test]
fn a_non_loopback_address_needs_the_lan_opt_in_and_a_list_of_networks() {
    let no_lan = with(|c| c.listen = "0.0.0.0:8444".into()).check().unwrap_err();
    assert!(no_lan.starts_with("listen: 0.0.0.0:8444 is not a loopback address"), "{no_lan}");
    let no_list = with(|c| {
        c.listen = "0.0.0.0:8444".into();
        c.lan = true;
    })
    .check()
    .unwrap_err();
    assert!(no_list.starts_with("lan is on but \"allow_from\" is empty"), "{no_list}");
    let ok = with(|c| {
        c.listen = "0.0.0.0:8444".into();
        c.lan = true;
        c.allow_from = vec!["192.168.1.0/24".into()];
    })
    .check();
    assert!(ok.is_ok());
}

#[test]
fn the_whole_internet_is_never_an_allowed_network() {
    let e = with(|c| {
        c.listen = "0.0.0.0:8444".into();
        c.lan = true;
        c.allow_from = vec!["0.0.0.0/0".into()];
    })
    .check()
    .unwrap_err();
    assert_eq!(e, "allow_from: the whole internet is not accepted; name a network");
}

#[test]
fn a_certificate_needs_its_key_and_the_other_way_round() {
    let e = with(|c| c.tls.cert = "/etc/x.pem".into()).check().unwrap_err();
    assert_eq!(e, "tls: give both cert and key, or neither");
}

#[test]
fn a_cors_origin_is_an_exact_origin_without_a_wildcard_or_a_trailing_slash() {
    assert!(with(|c| c.cors_origins = vec!["https://app.example".into()]).check().is_ok());
    let slash = with(|c| c.cors_origins = vec!["https://app.example/".into()]).check().unwrap_err();
    assert!(slash.starts_with("cors_origins: \"https://app.example/\" is not an exact origin"), "{slash}");
    let star = with(|c| c.cors_origins = vec!["*".into()]).check().unwrap_err();
    assert!(star.starts_with("cors_origins: \"*\""), "{star}");
}

#[test]
fn every_limit_must_be_above_zero_and_the_body_cap_is_eight_mebibytes() {
    let zero = with(|c| c.limits.logins_per_minute = 0).check().unwrap_err();
    assert_eq!(zero, "limits: every limit must be above zero");
    let big = with(|c| c.limits.max_body_bytes = (8 << 20) + 1).check().unwrap_err();
    assert_eq!(big, "limits: max_body_bytes above 8 MiB is not accepted");
    assert!(with(|c| c.limits.max_body_bytes = 8 << 20).check().is_ok());
}

#[test]
fn a_high_risk_tool_that_the_profile_does_not_offer_is_refused_by_name() {
    let e = with(|c| c.enable_tools = vec!["no_such_tool".into()]).check().unwrap_err();
    assert!(e.starts_with("enable_tools: \"no_such_tool\" is not a tool this profile can offer"), "{e}");
}

#[test]
fn the_overrides_beat_the_file_but_an_empty_override_is_ignored() {
    let base = ServiceConfig::default();
    let o = base.clone().with_overrides(Some("cloud"), Some("127.0.0.1:9000"));
    assert_eq!(o.profile, "cloud");
    assert_eq!(o.listen, "127.0.0.1:9000");
    let kept = base.clone().with_overrides(Some(""), None);
    assert_eq!(kept, base);
}

#[test]
fn a_network_block_is_an_address_and_a_length_no_longer_than_its_family_allows() {
    assert_eq!(parse_cidr("192.168.1.0/24").unwrap(), ("192.168.1.0".parse().unwrap(), 24));
    assert_eq!(parse_cidr("::1/128").unwrap(), ("::1".parse().unwrap(), 128));
    assert_eq!(parse_cidr("192.168.1.0/33").unwrap_err(), "length too long");
    assert_eq!(parse_cidr("192.168.1.0").unwrap_err(), "not a network block (address/length)");
}

#[test]
fn only_a_loopback_address_counts_as_loopback() {
    assert!(is_loopback("127.0.0.1".parse().unwrap()));
    assert!(!is_loopback("192.0.2.1".parse().unwrap()));
}
