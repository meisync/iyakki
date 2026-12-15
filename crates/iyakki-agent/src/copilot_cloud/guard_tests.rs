//! The outgoing-text guard of the Copilot cloud route (F-SDK-5950).

use super::guard::*;

#[test]
fn secrets_are_found_by_value_by_token_shape_and_as_key_blocks() {
    assert!(secret_in("a vault-secret-4711 b", &["vault-secret-4711".into()], ""));
    assert!(!secret_in("short", &["abc".into()], ""), "a very short value is not a secret to look for");
    assert!(secret_in("x tok123456 y", &[], "tok123456"));
    assert!(secret_in("ghp_abcdefghijklmnopqrstuvwxyz0123456789", &[], ""));
    assert!(secret_in("github_pat_11ABCDEFG0abcdefghijklmnop_xyz", &[], ""));
    assert!(secret_in("sk-ant-api03-abcdefghijklmnopqrstuvwxyz", &[], ""));
    assert!(secret_in("AKIAABCDEFGHIJKLMNOP", &[], ""));
    assert!(secret_in("-----BEGIN OPENSSH PRIVATE KEY-----\nabc", &[], ""));
    assert!(!secret_in("the ghp_ prefix is documented; sk-ant- too", &[], ""));
    assert!(!secret_in("Row F-SDK-5950: hand work to Copilot", &[], ""));
}

#[test]
fn private_text_is_the_denylist_the_home_path_other_homes_and_other_addresses() {
    let d = std::env::temp_dir().join(format!("deny-{}", std::process::id()));
    std::fs::write(&d, "# comment\n\nsecretname\n").unwrap();
    let scan = private_scan_from_files(Some(&d), "/home/builder1");
    assert!(scan("hello secretname"));
    assert!(scan("path /home/builder1/x"));
    assert!(scan("path /home/somebody/x"));
    assert!(scan("mail me at somebody@example.org"));
    assert!(!scan("/home/admin/project and /home/<name>/x"));
    assert!(!scan("Co-Authored-By: Claude <noreply@anthropic.com>"));
    assert!(!scan("plain words about a row"));
    // no denylist file: only the generic checks
    let none = private_scan_from_files(None, "/");
    assert!(!none("hello secretname") && none("/home/somebody/x"));
    let _ = std::fs::remove_file(&d);
}
