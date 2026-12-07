use super::*;
use serde_json::json;

#[test]
fn test_text_filters_control_chars() {
    let v = json!({"version": "test\x01\x02\x03"});
    assert_eq!(text(&v, "version", 40), "test");
}

#[test]
fn test_text_truncates_at_max() {
    let v = json!({"version": "a".repeat(50)});
    assert_eq!(text(&v, "version", 40), "a".repeat(40));
}

#[test]
fn test_text_handles_missing_key() {
    let v = json!({});
    assert_eq!(text(&v, "version", 40), "");
}





#[test]
fn test_verify_returns_error_on_invalid_json() {
    let invalid_json = b"{invalid json";
    let result = verify(invalid_json, "key123");
    assert!(result.is_err());
}

#[test]
fn test_verify_returns_error_on_missing_key_or_sig() {
    let doc = json!({"version": "1.0", "key": "", "sig": ""});
    let result = verify(doc.to_string().as_bytes(), "key123");
    assert!(result.is_err());
}

#[test]
fn test_verify_returns_error_on_wrong_key() {
    let doc = json!({"version": "1.0", "key": "wrongkey", "sig": "sig123"});
    let result = verify(doc.to_string().as_bytes(), "key123");
    assert!(result.is_err());
}

#[test]
fn test_verify_returns_error_on_missing_version() {
    let doc = json!({"version": "", "key": "key123", "sig": "sig123"});
    let result = verify(doc.to_string().as_bytes(), "key123");
    assert!(result.is_err());
}

#[test]
fn test_url_for_catalog_handles_catalog_url() {
    let url = url_for_catalog("https://example.com/store/catalog.json");
    assert_eq!(url, "https://example.com/store/v1/system.json");
}

#[test]
fn test_url_for_catalog_handles_base_url() {
    let url = url_for_catalog("https://example.com/store/");
    assert_eq!(url, "https://example.com/store/v1/system.json");
}

#[test]
fn test_is_store_announcement_returns_true_for_correct_path() {
    assert!(is_store_announcement("https://example.com/store/v1/system.json"));
}

#[test]
fn test_is_store_announcement_returns_false_for_wrong_path() {
    assert!(!is_store_announcement("https://example.com/store/v1/catalog.json"));
}
