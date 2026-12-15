use super::*;

#[test]
fn key_id_rejects_empty_and_passphrase_names() {
    assert!(!valid_key_id(""));
    assert!(!valid_key_id("work.passphrase"));
    assert!(!valid_key_id(&"k".repeat(41)));
}

#[test]
fn vault_names_for_a_key() {
    assert_eq!(vault_key("work"), "ssh.work");
    assert_eq!(vault_pass("work"), "ssh.work.passphrase");
}

#[test]
fn host_slug_lowercases_and_turns_port_colon_into_underscore() {
    assert_eq!(host_slug("github.com"), "github.com");
    assert_eq!(host_slug("Gitea.LAN:3000"), "gitea.lan_3000");
    assert_eq!(host_slug("a/b c"), "a_b_c");
    assert_eq!(host_slug("under_score-dash.x"), "under_score-dash.x");
}

#[test]
fn token_and_user_vault_names_use_the_slug() {
    assert_eq!(vault_token("GitHub.com"), "git.token.github.com");
    assert_eq!(vault_token_user("GitHub.com"), "git.user.github.com");
    assert_eq!(vault_token("gitea.lan:3000"), "git.token.gitea.lan_3000");
}

#[test]
fn host_key_rejects_empty_leading_dash_dot_space_and_long() {
    assert!(!valid_host_key(""));
    assert!(!valid_host_key("-x"));
    assert!(!valid_host_key(".x"));
    assert!(!valid_host_key("a b"));
    assert!(!valid_host_key(&"a".repeat(49)));
}

#[test]
fn session_remembers_and_returns_passphrase_by_key_id() {
    let s = Session::default();
    assert!(s.passphrase("work").is_none());
    s.remember_passphrase("work", "pw");
    let got = s.passphrase("work").expect("remembered");
    assert_eq!(got.as_str(), "pw");
    assert!(s.passphrase("home").is_none());
}
