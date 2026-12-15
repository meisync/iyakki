//! The `wake_phrase` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::VoicePort;

fn rig(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    (FakeB::new(admin, temp_dir(tag)), app_on(&format!("{tag}-app"), Tab::Voice))
}

#[test]
fn the_wake_phrase_is_opt_in_audited_by_name_and_only_for_an_administrator() {
    let (p, mut a) = rig("b-wk-on", true);
    assert!(!p.voice_ops().voice_settings().my_wake);
    a.handle_voice(&Key::Char('M'), &p);
    assert!(p.voice_ops().voice_settings().my_wake);
    assert!(said(&a).is_some_and(|m| m.contains("experimental")));
    a.handle_voice(&Key::Char('M'), &p);
    assert!(!p.voice_ops().voice_settings().my_wake);
    assert_eq!(p.audited().iter().map(|(_, s)| s.as_str()).collect::<Vec<_>>(), ["wake-on", "wake-off"]);
    p.admin.store(false, Ordering::SeqCst);
    a.handle_voice(&Key::Char('M'), &p);
    assert!(!p.voice_ops().voice_settings().my_wake);
}

#[test]
fn a_refusal_of_the_wake_service_is_shown_and_nothing_is_audited() {
    let (p, mut a) = rig("b-wk-refuse", true);
    *p.voice.refusal.lock().unwrap() = Some("My IYAKKI is off, or there is no trained model file.".into());
    a.handle_voice(&Key::Char('M'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("trained model")));
    assert!(p.audited().is_empty() && !p.voice_ops().voice_settings().my_wake);
}

#[test]
fn sensitivity_cycles_and_the_three_experimental_switches_save_and_audit() {
    let (p, mut a) = rig("b-wk-sens", true);
    let s0 = p.voice_ops().voice_settings().my_wake_sens;
    a.handle_voice(&Key::Char('N'), &p);
    assert_eq!(p.voice_ops().voice_settings().my_wake_sens, (s0.min(2) + 1) % 3);
    let v = p.voice_ops().voice_settings();
    for c in ['T', 'L', 'A', 'E'] {
        a.handle_voice(&Key::Char(c), &p);
    }
    let w = p.voice_ops().voice_settings();
    assert_eq!((w.my_wake_confirm, w.my_cloud_stream, w.spoken_approvals, w.echo_cancel), (!v.my_wake_confirm, !v.my_cloud_stream, !v.spoken_approvals, !v.echo_cancel));
    assert_eq!(p.audited().len(), 5);
    assert!(p.audited().iter().all(|(a, _)| a.starts_with("voice.") || a.starts_with("settings.")), "{:?}", p.audited());
    let rows = SettingsApp::vo_wake_rows(&p);
    assert_eq!(rows.len(), 2);
    assert!(!SettingsApp::vo_echo_row(&p).1.is_empty() && !SettingsApp::vo_spoken_row(&p).1.is_empty());
}
