//! Unit tests of the browser QA nodes: which kinds they are, the host of an address, the hosts a flow names, and the checks the
//! validator makes of each node's settings. Pure: no browser is started.

use super::*;
use crate::kinds::Registry;
use crate::model::{Flow, Node};
use serde_json::json;

/// The error messages a registered kind reports for `cfg` in a flow with no other nodes.
fn msgs(kind: &str, cfg: Value) -> Vec<String> {
    let reg = Registry::builtin();
    let k = reg.get(kind).unwrap();
    k.validate(&Node::new("n", kind, cfg), &Flow::new("f", "F")).into_iter().map(|i| i.msg).collect()
}

#[test]
fn only_the_br_kinds_are_browser_qa_kinds() {
    assert!(is_browser_qa("br_open"));
    assert!(is_browser_qa("br_compare"));
    assert!(!is_browser_qa("http"));
    assert!(!is_browser_qa("browser"));
}

#[test]
fn url_host_is_lower_case_without_port_or_user_name() {
    assert_eq!(url_host("https://Example.TEST:8443/a?b=1"), "example.test");
    assert_eq!(url_host("https://user:pw@192.0.2.1/x"), "192.0.2.1");
}

#[test]
fn an_open_node_needs_an_address_that_is_http_or_https_without_a_password() {
    assert_eq!(msgs("br_open", json!({})), vec!["give the address to open"]);
    assert_eq!(msgs("br_open", json!({"url": "ftp://a.test/"})), vec!["only http and https addresses can be opened"]);
    assert_eq!(
        msgs("br_open", json!({"url": "https://user:pw@192.0.2.1/"})),
        vec!["no user name or password in an address: use Type text with vault:NAME on the sign-in form"]
    );
    assert_eq!(msgs("br_open", json!({"url": "https:///x"})), vec!["the address has no host"]);
}

#[test]
fn a_selector_must_be_present_and_usable() {
    assert_eq!(msgs("br_click", json!({"selector": "  "})), vec!["give a CSS selector"]);
    assert_eq!(msgs("br_click", json!({"selector": "#a\n#b"})), vec!["that selector is not usable (a line break, or longer than 500 characters)"]);
    assert_eq!(msgs("br_click", json!({"selector": "a".repeat(501)})), vec!["that selector is not usable (a line break, or longer than 500 characters)"]);
    assert!(msgs("br_click", json!({"selector": "a".repeat(500)})).is_empty());
}

#[test]
fn typing_needs_text_and_a_selector() {
    assert_eq!(msgs("br_type", json!({"selector": "#q"})), vec!["give the text to type (vault:NAME takes it from your vault)"]);
    assert_eq!(msgs("br_type", json!({"selector": "#q", "text": null})), vec!["give the text to type (vault:NAME takes it from your vault)"]);
    assert_eq!(msgs("br_type", json!({"text": "x"})), vec!["give a CSS selector"]);
    assert!(msgs("br_type", json!({"selector": "#q", "text": "x"})).is_empty());
}
