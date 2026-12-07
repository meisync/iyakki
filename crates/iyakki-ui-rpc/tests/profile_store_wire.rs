//! The pure parts of the served browser data store (KI-1097 `profile_store`): the state words, the tenant names and the plain form of a path.
//! Uncompiled when written.

use iyakki_shared::profilestore::Status;
use iyakki_ui_rpc::served_profile_store::{clean_tenant, plain_path, status_of_word, status_word, MAX_TENANT_CHARS};

#[test]
fn every_state_crosses_as_its_word_and_back() {
    for s in [Status::Off, Status::Sealed, Status::Open, Status::NeedsFinish] {
        assert_eq!(status_of_word(status_word(s)), s);
    }
}

#[test]
fn an_unknown_state_word_is_off() {
    assert_eq!(status_of_word("protected-ish"), Status::Off);
    assert_eq!(status_of_word(""), Status::Off);
}

#[test]
fn plain_tenant_names_are_kept() {
    assert_eq!(clean_tenant("acme").unwrap(), "acme");
    assert_eq!(clean_tenant("team-2_a.b").unwrap(), "team-2_a.b");
}

#[test]
fn odd_tenant_names_are_refused() {
    for bad in ["", "a b", "../x", "a/b", "x;y", "naïve"] {
        assert!(clean_tenant(bad).is_err(), "{bad:?}");
    }
    assert!(clean_tenant(&"a".repeat(MAX_TENANT_CHARS + 1)).is_err());
    assert!(clean_tenant(&"a".repeat(MAX_TENANT_CHARS)).is_ok());
}

#[test]
fn a_relative_path_or_one_with_dots_is_refused() {
    for bad in ["", "x.sealed", "./x", "/tmp/../etc/x", "/a/b/../c", "/a\0b"] {
        assert!(plain_path(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_full_plain_path_is_kept() {
    assert_eq!(plain_path("/tmp/iyakki-no-such-file.sealed").unwrap(), std::path::PathBuf::from("/tmp/iyakki-no-such-file.sealed"));
}

#[cfg(unix)]
#[test]
fn a_link_is_refused() {
    let d = std::env::temp_dir().join(format!("iyakki-ps-wire-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("real"), b"x").unwrap();
    std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
    assert!(plain_path(d.join("link").to_str().unwrap()).unwrap_err().contains("link"));
    assert!(plain_path(d.join("real").to_str().unwrap()).is_ok());
    let _ = std::fs::remove_dir_all(&d);
}
