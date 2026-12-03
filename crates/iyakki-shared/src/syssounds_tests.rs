use super::*;

#[test]
fn test_min_offset_db_constant() {
    assert_eq!(MIN_OFFSET_DB, -30);
}

#[test]
fn test_max_offset_db_constant() {
    assert_eq!(MAX_OFFSET_DB, 0);
}

#[test]
fn test_default_offset_db_constant() {
    assert_eq!(DEFAULT_OFFSET_DB, -12);
}

#[test]
fn test_system_sounds_default() {
    let actual = SystemSounds::default();
    let expected = SystemSounds {
        enabled: true,
        offset_db: DEFAULT_OFFSET_DB,
        login: true,
        logout: true,
        notify: true,
        job_done: true,
    };
    assert_eq!(actual, expected);
}

#[test]
fn test_system_sounds_validate_ok() {
    let ss = SystemSounds { offset_db: -15, ..SystemSounds::default() };
    assert!(ss.validate().is_ok());
}

#[test]
fn test_system_sounds_validate_bad_offset_too_low() {
    let ss = SystemSounds { offset_db: -31, ..SystemSounds::default() };
    assert!(ss.validate().is_err());
}

#[test]
fn test_system_sounds_validate_bad_offset_too_high() {
    let ss = SystemSounds { offset_db: 1, ..SystemSounds::default() };
    assert!(ss.validate().is_err());
}

#[test]
fn test_system_sounds_allows_disabled() {
    let mut ss = SystemSounds::default();
    ss.enabled = false;
    assert!(!ss.allows(Cue::Login));
}

#[test]
fn test_system_sounds_allows_enabled_but_cue_off() {
    let mut ss = SystemSounds::default();
    ss.login = false;
    assert!(!ss.allows(Cue::Login));
}

#[test]
fn test_system_sounds_allows_enabled_and_cue_on() {
    let ss = SystemSounds::default();
    assert!(ss.allows(Cue::Login));
}

#[test]
fn test_system_sounds_get_login() {
    let ss = SystemSounds { login: false, ..SystemSounds::default() };
    assert!(!ss.get(Cue::Login));
}

#[test]
fn test_system_sounds_get_logout() {
    let ss = SystemSounds { logout: false, ..SystemSounds::default() };
    assert!(!ss.get(Cue::Logout));
}

#[test]
fn test_system_sounds_get_notify() {
    let ss = SystemSounds { notify: false, ..SystemSounds::default() };
    assert!(!ss.get(Cue::Notify));
}

#[test]
fn test_system_sounds_get_job_done() {
    let ss = SystemSounds { job_done: false, ..SystemSounds::default() };
    assert!(!ss.get(Cue::JobDone));
}

#[test]
fn test_system_sounds_set_login() {
    let mut ss = SystemSounds::default();
    ss.set(Cue::Login, false);
    assert!(!ss.login);
}
