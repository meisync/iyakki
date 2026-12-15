use super::*;

#[test]
fn bump_label_patch() {
    assert_eq!(Bump::Patch.label(), "patch");
}

#[test]
fn bump_label_minor() {
    assert_eq!(Bump::Minor.label(), "minor");
}

#[test]
fn bump_label_major() {
    assert_eq!(Bump::Major.label(), "major");
}

#[test]
fn bump_from_label_patch() {
    assert_eq!(Bump::from_label("patch"), Some(Bump::Patch));
}

#[test]
fn bump_from_label_minor() {
    assert_eq!(Bump::from_label("minor"), Some(Bump::Minor));
}

#[test]
fn bump_from_label_major() {
    assert_eq!(Bump::from_label("major"), Some(Bump::Major));
}

#[test]
fn bump_from_label_case_insensitive() {
    assert_eq!(Bump::from_label("PATCH"), Some(Bump::Patch));
}

#[test]
fn bump_from_label_unknown() {
    assert_eq!(Bump::from_label("unknown"), None);
}

#[test]
fn bump_from_label_empty() {
    assert_eq!(Bump::from_label(""), None);
}

#[test]
fn preflight_ok_true() {
    let p = Preflight {
        kind: "app".to_string(),
        name: "test".to_string(),
        version: "1.0.0".to_string(),
        problems: vec![],
        warnings: vec![],
        tests: None,
        changelog_has_version: false,
    };
    assert!(p.ok());
}

#[test]
fn preflight_ok_false() {
    let p = Preflight {
        kind: "app".to_string(),
        name: "test".to_string(),
        version: "1.0.0".to_string(),
        problems: vec!["fix me".to_string()],
        warnings: vec![],
        tests: None,
        changelog_has_version: false,
    };
    assert!(!p.ok());
}

#[test]
fn stop_display_needs_token() {
    let s = Stop::NeedsToken;
    assert_eq!(format!("{}", s), "no publish token for this store yet: enter it in the dialog (it goes into your vault)");
}

#[test]
fn stop_display_needs_key() {
    let s = Stop::NeedsKey;
    assert_eq!(format!("{}", s), "you have no publisher signing key yet: create one first");
}

#[test]
fn stop_display_refused() {
    let s = Stop::Refused("access denied".to_string());
    assert_eq!(format!("{}", s), "access denied");
}
