//! Unit tests for the router tool argument checks: scope names, flags and whole numbers.

use super::*;
use serde_json::json;

#[test]
fn an_empty_scope_is_accepted() {
    assert!(scope_ok(""));
}

#[test]
fn a_workspace_or_fleet_scope_with_a_name_is_accepted() {
    assert!(scope_ok("workspace:main"));
    assert!(scope_ok("fleet:lab 1"));
}

#[test]
fn a_scope_of_another_kind_or_without_a_name_is_refused() {
    assert!(!scope_ok("team:ops"));
    assert!(!scope_ok("workspace:"));
    assert!(!scope_ok("workspace"));
}

#[test]
fn a_scope_name_with_a_slash_or_over_sixty_characters_is_refused() {
    assert!(!scope_ok("fleet:a/b"));
    assert!(!scope_ok(&format!("workspace:{}", "a".repeat(61))));
    assert!(scope_ok(&format!("workspace:{}", "a".repeat(60))));
}

#[test]
fn a_flag_is_true_false_or_absent() {
    assert_eq!(flag(&json!({"x": true}), "x"), Ok(Some(true)));
    assert_eq!(flag(&json!({"x": false}), "x"), Ok(Some(false)));
    assert_eq!(flag(&json!({}), "x"), Ok(None));
    assert_eq!(flag(&json!({"x": null}), "x"), Ok(None));
}

#[test]
fn a_flag_given_as_text_is_refused() {
    assert_eq!(flag(&json!({"x": "yes"}), "x"), Err("x is true or false".to_string()));
}

#[test]
fn a_number_is_a_whole_unsigned_value_or_absent() {
    assert_eq!(number(&json!({"n": 7}), "n"), Ok(Some(7)));
    assert_eq!(number(&json!({}), "n"), Ok(None));
    assert_eq!(number(&json!({"n": null}), "n"), Ok(None));
}

#[test]
fn a_negative_or_fractional_number_is_refused() {
    assert_eq!(number(&json!({"n": -1}), "n"), Err("n is a whole number".to_string()));
    assert_eq!(number(&json!({"n": 1.5}), "n"), Err("n is a whole number".to_string()));
}
