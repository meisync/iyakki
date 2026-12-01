use super::*;

#[test]
fn test_state_ago_seconds() {
    assert_eq!(ago(0), "0 s");
    assert_eq!(ago(30), "30 s");
    assert_eq!(ago(59), "59 s");
}

#[test]
fn test_state_ago_minutes() {
    assert_eq!(ago(60), "1 min");
    assert_eq!(ago(120), "2 min");
    assert_eq!(ago(3599), "59 min");
}

#[test]
fn test_state_ago_hours() {
    assert_eq!(ago(3600), "1 h");
    assert_eq!(ago(7200), "2 h");
    assert_eq!(ago(10000), "2 h");
}

#[test]
fn test_status_line_connected() {
    let status = Status {
        state: State::Connected { since: 1000 },
        ..Default::default()
    };
    assert_eq!(status.line(true, 1060), "connected, 1 min ago");
}

#[test]
fn test_status_line_connecting() {
    let status = Status {
        state: State::Connecting,
        ..Default::default()
    };
    assert_eq!(status.line(true, 0), "connecting…");
}

#[test]
fn test_status_line_stopped_disabled() {
    let status = Status {
        state: State::Stopped,
        ..Default::default()
    };
    assert_eq!(status.line(false, 0), "disabled");
}

#[test]
fn test_status_line_stopped_with_error_and_retry() {
    let status = Status {
        state: State::Stopped,
        error: Some("error".into()),
        retry_at: Some(1000),
        ..Default::default()
    };
    assert_eq!(status.line(true, 900), "retrying in 100 s");
}

#[test]
fn test_status_line_stopped_with_error_no_retry() {
    let status = Status {
        state: State::Stopped,
        error: Some("error".into()),
        ..Default::default()
    };
    assert_eq!(status.line(true, 0), "stopped: needs you");
}

#[test]
fn test_status_line_stopped_no_error() {
    let status = Status {
        state: State::Stopped,
        ..Default::default()
    };
    assert_eq!(status.line(true, 0), "starting…");
}

#[test]
fn test_guard_line_of_empty() {
    assert_eq!(guard_line_of(&[]), None);
}





