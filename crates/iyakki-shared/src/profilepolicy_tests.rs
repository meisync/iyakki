use super::*;




#[test]
fn test_sanitized_checkpoint_minutes() {
    let mut p = Policy::default();
    p.checkpoint_minutes = 25 * 60;
    let p = p.sanitized();
    assert_eq!(p.checkpoint_minutes, 24 * 60);
}


#[test]
fn test_sanitized_with_clean_sites() {
    let mut p = Policy::default();
    p.clear_sites_on_exit = vec!["EXAMPLE.COM".to_string(), "example.com".to_string(), "invalid".to_string()];
    p.never_persist = vec!["EXAMPLE.COM".to_string(), "example.com".to_string(), "invalid".to_string()];
    let p = p.sanitized();
    assert_eq!(p.clear_sites_on_exit, vec!["example.com".to_string()]);
    assert_eq!(p.never_persist, vec!["example.com".to_string()]);
}

#[test]
fn test_sanitized_truncates_lists() {
    let mut p = Policy::default();
    p.clear_sites_on_exit = (0..MAX_SITES + 1).map(|i| format!("site{}.com", i)).collect();
    p.never_persist = (0..MAX_SITES + 1).map(|i| format!("site{}.com", i)).collect();
    let p = p.sanitized();
    assert_eq!(p.clear_sites_on_exit.len(), MAX_SITES);
    assert_eq!(p.never_persist.len(), MAX_SITES);
}

#[test]
fn test_sanitized_sorts_lists() {
    let mut p = Policy::default();
    p.clear_sites_on_exit = vec!["z.com".to_string(), "a.com".to_string()];
    p.never_persist = vec!["z.com".to_string(), "a.com".to_string()];
    let p = p.sanitized();
    assert_eq!(p.clear_sites_on_exit, vec!["a.com".to_string(), "z.com".to_string()]);
    assert_eq!(p.never_persist, vec!["a.com".to_string(), "z.com".to_string()]);
}

#[test]
fn test_sanitized_dedups_lists() {
    let mut p = Policy::default();
    p.clear_sites_on_exit = vec!["example.com".to_string(), "example.com".to_string()];
    p.never_persist = vec!["example.com".to_string(), "example.com".to_string()];
    let p = p.sanitized();
    assert_eq!(p.clear_sites_on_exit, vec!["example.com".to_string()]);
    assert_eq!(p.never_persist, vec!["example.com".to_string()]);
}

#[test]
fn test_summary_default() {
    let p = Policy::default();
    let s = p.summary();
    assert_eq!(s, "Timed checkpoint: every 10 min while the data changes\nSeal when the screen locks: no\nCookies left out at sign-out: no\nSite data left out at sign-out: none\nNever kept: none");
}

#[test]
fn test_summary_custom() {
    let mut p = Policy::default();
    p.checkpoint_minutes = 0;
    p.lock_seal = true;
    p.clear_cookies_on_exit = true;
    p.clear_sites_on_exit = vec!["example.com".to_string()];
    p.never_persist = vec!["example.com".to_string()];
    let s = p.summary();
    assert_eq!(s, "Timed checkpoint: off\nSeal when the screen locks: yes\nCookies left out at sign-out: yes\nSite data left out at sign-out: example.com\nNever kept: example.com");
}

#[test]
fn test_beat_eq() {
    assert_eq!(Beat::Nothing, Beat::Nothing);
    assert_eq!(Beat::Unchanged, Beat::Unchanged);
    assert_eq!(Beat::Written, Beat::Written);
    assert_eq!(Beat::Failed("error".to_string()), Beat::Failed("error".to_string()));
}

#[test]
fn test_beat_ne() {
    assert_ne!(Beat::Nothing, Beat::Unchanged);
    assert_ne!(Beat::Written, Beat::Failed("error".to_string()));
}

#[test]
fn test_beat_clone() {
    let b = Beat::Failed("error".to_string());
    let c = b.clone();
    assert_eq!(b, c);
}

#[test]
fn test_policy_path() {
    let path = Policy::path(Path::new("/home/pat"), "user");
    assert_eq!(path, Path::new("/home/pat").join("web-profile").join("user.policy.json"));
}

#[test]
fn test_serde_roundtrip() {
    let p1 = Policy::default();
    let s = serde_json::to_string(&p1).unwrap();
    let p2: Policy = serde_json::from_str(&s).unwrap();
    assert_eq!(p1, p2);
}

#[test]
fn test_serde_with_custom_values() {
    let mut p1 = Policy::default();
    p1.checkpoint_minutes = 30;
    p1.lock_seal = true;
    p1.clear_cookies_on_exit = true;
    p1.clear_sites_on_exit = vec!["example.com".to_string()];
    p1.never_persist = vec!["example.com".to_string()];
    let s = serde_json::to_string(&p1).unwrap();
    let p2: Policy = serde_json::from_str(&s).unwrap();
    assert_eq!(p1, p2);
}

#[test]
fn test_policy_load_default_on_file_error() {
    let p = Policy::load(Path::new("/home/pat"), "user");
    assert_eq!(p, Policy::default());
}



#[test]
fn test_beat_debug() {
    let b = Beat::Failed("error".to_string());
    assert_eq!(format!("{:?}", b), "Failed(\"error\")");
}

#[test]
fn test_policy_default_checkpoint_minutes() {
    assert_eq!(DEFAULT_CHECKPOINT_MINUTES, 10);
}

#[test]
fn test_policy_max_sites() {
    assert_eq!(MAX_SITES, 200);
}
