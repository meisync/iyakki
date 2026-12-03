use super::*;

#[test]
fn test_default_rules() {
    let rules = Rules::default();
    assert_eq!(rules.quiet, None);
    assert_eq!(rules.digest_min, None);
    assert_eq!(rules.offset_min, 0);
    assert_eq!(rules.escalate_after_secs, None);
    assert_eq!(rules.escalate_min, Severity::High);
}

#[test]
fn test_local_secs_basic() {
    assert_eq!(local_secs(0, 0), 0);
    assert_eq!(local_secs(3600, 0), 3600);
    assert_eq!(local_secs(86400, 0), 0);
}

#[test]
fn test_local_secs_offset() {
    assert_eq!(local_secs(0, 30), 1800);
    assert_eq!(local_secs(3600, -30), 1800);
    assert_eq!(local_secs(86400, 30), 1800);
}

#[test]
fn test_local_day_basic() {
    assert_eq!(local_day(0, 0), 0);
    assert_eq!(local_day(86400, 0), 1);
    assert_eq!(local_day(172800, 0), 2);
}


#[test]
fn test_in_quiet_no_quiet() {
    let rules = Rules::default();
    assert_eq!(rules.in_quiet(0), false);
}

#[test]
fn test_in_quiet_empty_quiet() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 0, end_min: 0 }),
        ..Default::default()
    };
    assert_eq!(rules.in_quiet(0), false);
}

#[test]
fn test_in_quiet_normal() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 10, end_min: 20 }),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.in_quiet(10 * 60), true);
    assert_eq!(rules.in_quiet(19 * 60 + 59), true);
    assert_eq!(rules.in_quiet(20 * 60), false);
    assert_eq!(rules.in_quiet(9 * 60 + 59), false);
}

#[test]
fn test_in_quiet_crossing_midnight() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 59, end_min: 10 }),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.in_quiet(59 * 60), true);
    assert_eq!(rules.in_quiet(0), true);
    assert_eq!(rules.in_quiet(9 * 60 + 59), true);
    assert_eq!(rules.in_quiet(10 * 60), false);
}

#[test]
fn test_quiet_end_no_quiet() {
    let rules = Rules::default();
    assert_eq!(rules.quiet_end(0), 0);
}

#[test]
fn test_quiet_end_not_in_quiet() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 10, end_min: 20 }),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.quiet_end(5 * 60), 5 * 60);
    assert_eq!(rules.quiet_end(21 * 60), 21 * 60);
}

#[test]
fn test_quiet_end_in_quiet() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 10, end_min: 20 }),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.quiet_end(15 * 60), 20 * 60);
}

#[test]
fn test_digest_due_none_digest() {
    let rules = Rules::default();
    assert_eq!(rules.digest_due(0, 0), None);
}

#[test]
fn test_digest_due_digest_min_not_reached() {
    let rules = Rules {
        digest_min: Some(10),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.digest_due(5 * 60, 0), None);
}



#[test]
fn test_route_skip() {
    let rules = Rules::default();
    assert_eq!(rules.route(Severity::Low, Severity::High, 0), Route::Skip);
}

#[test]
fn test_route_digest() {
    let rules = Rules {
        digest_min: Some(10),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.route(Severity::Low, Severity::Low, 0), Route::Digest);
}

#[test]
fn test_route_send_now() {
    let rules = Rules::default();
    assert_eq!(rules.route(Severity::Critical, Severity::Low, 0), Route::Send(0));
}

#[test]
fn test_route_send_delayed() {
    let rules = Rules {
        quiet: Some(Quiet { start_min: 0, end_min: 10 }),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.route(Severity::High, Severity::Low, 5 * 60), Route::Send(10 * 60));
}





#[test]
fn test_route_skip_with_low_severity() {
    let rules = Rules {
        digest_min: Some(10),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.route(Severity::Low, Severity::High, 0), Route::Skip);
}

#[test]
fn test_route_digest_with_low_severity() {
    let rules = Rules {
        digest_min: Some(10),
        offset_min: 0,
        ..Default::default()
    };
    assert_eq!(rules.route(Severity::Low, Severity::Low, 0), Route::Digest);
}

#[test]
fn test_route_send_now_with_critical() {
    let rules = Rules::default();
    assert_eq!(rules.route(Severity::Critical, Severity::Low, 0), Route::Send(0));
}
