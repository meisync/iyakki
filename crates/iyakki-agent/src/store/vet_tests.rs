//! Unit tests for the package vetting checks that need no files: the licence list, the report text and the secret scan.

use super::*;

#[test]
fn only_the_listed_permissive_licences_pass_and_the_spacing_is_ignored() {
    assert!(permissive("MIT"));
    assert!(permissive(" Apache-2.0 "));
    assert!(!permissive("GPL-3.0"));
    assert!(!permissive("mit"));
    assert!(!permissive(""));
}

#[test]
fn a_report_with_no_problems_is_ok_and_says_so_after_its_facts_and_warnings() {
    let r = Report { problems: vec![], warnings: vec!["w1".into()], facts: vec!["kind app".into()] };
    assert!(r.ok());
    assert_eq!(r.text(), "kind app\nwarning: w1\nresult: ok to package and publish");
}

#[test]
fn a_report_with_a_problem_is_not_ok_and_the_problem_is_listed_first_in_the_text() {
    let r = Report { problems: vec!["bad".into()], ..Default::default() };
    assert!(!r.ok());
    assert_eq!(r.text(), "PROBLEM: bad\nresult: NOT ok, fix the problems above");
}

#[test]
fn a_private_key_block_is_found_on_its_line_and_named_without_the_key() {
    let text = "fn main() {}\n-----BEGIN RSA PRIVATE KEY-----\nMIIB\n";
    assert_eq!(secrets_scan(text), vec![(2, "a private key")]);
}

#[test]
fn well_known_token_shapes_are_named_by_their_kind() {
    assert_eq!(secrets_scan(&format!("KEY={}{}", "AKIA", "ABCDEFGHIJKLMNOP")), vec![(1, "an AWS access key")]);
    assert_eq!(secrets_scan(&format!("let t = \"{}{}\";", "ghp_", "0123456789abcdef")), vec![(1, "an access token")]);
    assert_eq!(secrets_scan(&format!("id: {}{}", "sk-", "a".repeat(32))), vec![(1, "an API key")]);
    assert_eq!(secrets_scan(&format!("Authorization: Bearer {}", "b".repeat(24))), vec![(1, "a bearer token")]);
}

#[test]
fn a_hard_coded_literal_is_found_but_a_placeholder_or_a_lookup_is_not() {
    assert_eq!(secrets_scan("x\ny\npassword = \"Fake1234567890abcdefXY\""), vec![(3, "a hard-coded secret")]);
    assert!(secrets_scan("password = os.environ[\"X\"]").is_empty());
    assert!(secrets_scan("api_key: \"your-key-here-123456789012\"").is_empty());
    assert!(secrets_scan("let name = \"hello world\";").is_empty());
}
