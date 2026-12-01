use super::*;

#[test]
fn test_check_sentence_error() {
    let line = StoreLine {
        store: "test".to_string(),
        newer: 5,
        checked_at: 1234567890,
        error: "network error".to_string(),
    };
    assert_eq!(check_sentence(&line), "Components from test: could not check (network error).");
}

#[test]
fn test_check_sentence_up_to_date() {
    let line = StoreLine {
        store: "test".to_string(),
        newer: 0,
        checked_at: 1234567890,
        error: "".to_string(),
    };
    assert_eq!(check_sentence(&line), "Components from test: up to date.");
}

#[test]
fn test_check_sentence_newer() {
    let line = StoreLine {
        store: "test".to_string(),
        newer: 3,
        checked_at: 1234567890,
        error: "".to_string(),
    };
    assert_eq!(check_sentence(&line), "Components from test: 3 newer.");
}

#[test]
fn test_outcome_label_applied() {
    assert_eq!(Outcome::Applied.label(), "Installed");
}

#[test]
fn test_outcome_label_refused() {
    assert_eq!(Outcome::Refused.label(), "Refused, nothing was changed");
}

#[test]
fn test_outcome_label_failed() {
    assert_eq!(Outcome::Failed.label(), "Failed");
}

#[test]
fn test_outcome_label_rolled_back() {
    assert_eq!(Outcome::RolledBack.label(), "Failed and rolled back");
}

#[test]
fn test_ago_text_just_now() {
    assert_eq!(ago_text(0), "just now");
    assert_eq!(ago_text(89), "just now");
}

#[test]
fn test_ago_text_minutes() {
    assert_eq!(ago_text(90), "1 minutes ago");
    assert_eq!(ago_text(5399), "89 minutes ago");
}



#[test]
fn test_next_channel_stable() {
    assert_eq!(next_channel("stable"), "beta");
}

#[test]
fn test_next_channel_beta() {
    assert_eq!(next_channel("beta"), "nightly");
}

#[test]
fn test_next_channel_nightly() {
    assert_eq!(next_channel("nightly"), "stable");
}

#[test]
fn test_human_bytes() {
    assert_eq!(human(0), "0 B");
    assert_eq!(human(1023), "1023 B");
}

#[test]
fn test_human_kilobytes() {
    assert_eq!(human(1024), "1.0 KB");
    assert_eq!(human(1048575), "1024.0 KB");
}

#[test]
fn test_human_megabytes() {
    assert_eq!(human(1048576), "1.0 MB");
    assert_eq!(human(1073741823), "1024.0 MB");
}

#[test]
fn test_human_gigabytes() {
    assert_eq!(human(1073741824), "1.00 GB");
    assert_eq!(human(2147483648), "2.00 GB");
}
