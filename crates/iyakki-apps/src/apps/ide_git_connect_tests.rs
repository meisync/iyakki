//! Tests of the Git connect flow's pure helpers: the words for the kind of host and the redaction of a remote address.

use super::*;

#[test]
fn each_kind_of_host_has_its_plain_name() {
    assert_eq!(kind_label(Kind::GitHub), "GitHub");
    assert_eq!(kind_label(Kind::GitLab), "GitLab");
    assert_eq!(kind_label(Kind::Gitea), "Gitea / Forgejo");
    assert_eq!(kind_label(Kind::Other), "Other git host");
}

#[test]
fn a_remote_address_loses_its_password_but_keeps_the_user_host_and_path() {
    assert_eq!(gitsite_redact("https://pat:token123@192.0.2.1/meisync/iyakki.git"), "https://pat@192.0.2.1/meisync/iyakki.git");
}

#[test]
fn a_remote_address_with_only_a_user_and_no_path_keeps_the_user() {
    assert_eq!(gitsite_redact("https://pat:token123@192.0.2.1"), "https://pat@192.0.2.1");
}

#[test]
fn a_remote_address_without_credentials_is_returned_unchanged() {
    assert_eq!(gitsite_redact("https://192.0.2.1/meisync/iyakki.git"), "https://192.0.2.1/meisync/iyakki.git");
}

#[test]
fn an_address_without_a_scheme_is_returned_unchanged() {
    assert_eq!(gitsite_redact("git@192.0.2.1:meisync/iyakki.git"), "git@192.0.2.1:meisync/iyakki.git");
}
