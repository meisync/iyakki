//! The `voice` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::{SecretsPort, VoicePort};
use iyakki_shared::voice::SpeechEngine;

fn rig(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    (FakeB::new(admin, temp_dir(tag)), app_on(&format!("{tag}-app"), Tab::Voice))
}

#[test]
fn the_switches_are_saved_in_the_settings_file_and_each_is_said() {
    let (p, mut a) = rig("b-vo-switch", true);
    let before = p.voice_ops().voice_settings();
    a.handle_voice(&Key::Char('a'), &p);
    assert_eq!(p.voice_ops().voice_settings().auto_send, !before.auto_send);
    a.handle_voice(&Key::Char('K'), &p);
    assert_eq!(p.voice_ops().voice_settings().keep_listening, !before.keep_listening);
    a.handle_voice(&Key::Char('r'), &p);
    assert_eq!(p.voice_ops().voice_settings().speak_replies, !before.speak_replies);
    assert!(said(&a).is_some_and(|m| m.contains("Read replies aloud")));
    p.busy.store(true, Ordering::SeqCst);
    a.handle_voice(&Key::Char('a'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("busy")));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_and_the_refusal_is_audited() {
    let (p, mut a) = rig("b-vo-user", false);
    let before = p.voice_ops().voice_settings();
    for c in ['a', 'u', 'K', 'W', 'r', 'S', 'V', 'e', 'f'] {
        a.handle_voice(&Key::Char(c), &p);
    }
    assert_eq!(p.voice_ops().voice_settings(), before);
    assert!(p.audited().iter().filter(|(a, _)| a == "settings.denied").count() >= 9);
    p.voice_allowed.store(false, Ordering::SeqCst);
    a.handle_voice(&Key::Char('m'), &p);
    assert!(p.audited().iter().any(|(a, s)| a == "voice.denied" && s == "test"));
    assert!(failed(&a).is_some_and(|m| m.contains("not enabled for your account")));
}

#[test]
fn the_engine_forms_save_an_endpoint_keep_its_key_in_the_vault_and_audit_by_name() {
    let (p, mut a) = rig("b-vo-engine", true);
    let key = "sk-test-0123456789abcdef";
    let f = Form::new("e").choice("Type", &["HTTP", "Command"], 0).text("URL", "http://127.0.0.1:8080/v1/audio/transcriptions", "").text("Model", "tiny.en", "").secret("Key", "").text("Language", "en", "");
    let mut f = f;
    f.set_value(3, key);
    a.save_speech_engine(&p, &f, true).unwrap();
    assert!(matches!(p.voice_ops().voice_settings().stt, Some(SpeechEngine::Http { .. })));
    assert!(p.secret_has_ref("vault:stt-key"));
    assert!(!p.audited().iter().any(|(_, s)| s.contains(key)));
    assert!(p.audited().iter().any(|(a, _)| a == "settings.voice.stt"));
    let bad = Form::new("e").choice("Type", &["HTTP", "Command"], 0).text("URL", "not a url", "").text("Model", "", "").secret("Key", "").text("Voice", "", "");
    assert!(a.save_speech_engine(&p, &bad, false).is_err());
    let browser = Form::new("e").choice("Type", &["HTTP", "Command", "Browser"], 2).text("URL", "", "").text("Model", "", "").secret("Key", "").text("Voice", "", "");
    a.save_speech_engine(&p, &browser, false).unwrap();
    assert!(matches!(p.voice_ops().voice_settings().tts, Some(SpeechEngine::Browser)));
    p.vault_locked.store(true, Ordering::SeqCst);
    assert!(a.save_speech_engine(&p, &f, true).unwrap_err().contains("vault is locked"));
}

#[test]
fn the_wording_fixer_goes_through_the_port_and_re_checking_the_engines_asks_the_host_tts() {
    let (p, mut a) = rig("b-vo-fix", true);
    a.handle_voice(&Key::Char('W'), &p);
    assert!(p.voice_ops().voice_settings().fix_wording);
    assert!(p.audited().iter().any(|(a, s)| a == iyakki_shared::dictfix::AUDIT && s == "on"));
    a.handle_voice(&Key::Char('k'), &p);
    assert!(failed(&a).is_some_and(|m| m.contains("switched off in this build")));
    p.ai.tts.enabled.store(true, Ordering::SeqCst);
    a.handle_voice(&Key::Char('k'), &p);
    assert_eq!(p.ai.tts.rechecked.load(Ordering::SeqCst), 1);
    assert!(said(&a).is_some_and(|m| m.contains("Looking for speech engines")));
}

#[test]
fn cycling_the_pause_and_the_speed_and_the_highlight_is_saved_and_audited() {
    let (p, mut a) = rig("b-vo-cycle", true);
    let v = p.voice_ops().voice_settings();
    a.handle_voice(&Key::Char('U'), &p);
    a.handle_voice(&Key::Char('f'), &p);
    a.handle_voice(&Key::Char('h'), &p);
    let w = p.voice_ops().voice_settings();
    assert_ne!(w.pause_ms, v.pause_ms);
    assert_ne!(w.speed_pct, v.speed_pct);
    assert_ne!(w.highlight, v.highlight);
    let acts: Vec<String> = p.audited().into_iter().map(|(a, _)| a).collect();
    assert_eq!(acts, vec!["settings.voice.pause", "settings.voice.speed", "settings.voice.highlight"]);
}

#[test]
fn the_page_draws_with_and_without_a_found_engine_for_both_kinds_of_person_at_five_sizes() {
    let (p, mut a) = rig("b-vo-draw", true);
    for admin in [true, false] {
        p.admin.store(admin, Ordering::SeqCst);
        for tts_enabled in [false, true] {
            p.ai.tts.enabled.store(tts_enabled, Ordering::SeqCst);
            for (w, h) in SIZES {
                let (mut g, r) = blank(w, h);
                a.render_voice(&mut g, r, 1.0, &p);
            }
        }
    }
    assert!(p.ai.tts.ensured.load(Ordering::SeqCst) > 0, "the page asks the engines to be looked for");
}
