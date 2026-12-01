//! The `sound` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::voicedesk::{Mic, T2Mic};

fn sound_app() -> SettingsApp {
    let cx = crate::apps::tests::cx_with_admin_store("dfake-snd");
    let (env, _) = super::super::tests::fake_machine("dfake-snd");
    SettingsApp::new(&cx).on(Tab::Sound).with_hardware(env)
}

fn mic(id: &str, label: &str) -> Mic {
    Mic { id: id.into(), label: label.into(), usb: true }
}

fn audit_names(p: &FakeDevicePort) -> Vec<String> {
    p.audited().into_iter().map(|l| l.0).collect()
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing() {
    let p = FakeDevicePort::new(false, "snd-deny");
    let mut a = sound_app();
    let before = p.sound.lock().unwrap().clone();
    for k in ['M', 'W', 'B', 'o', '+', '-', 'm'] {
        assert!(a.sound_key(&Key::Char(k), &p), "{k}");
    }
    assert_eq!(*p.sound.lock().unwrap(), before);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("administrators")));
    assert!(audit_names(&p).iter().all(|n| n == "settings.denied"));
    assert!(a.modal.is_none(), "no list of outputs for a person who may not choose");
}

#[test]
fn the_volume_steps_mutes_unmutes_and_is_audited() {
    let p = FakeDevicePort::new(true, "snd-vol");
    let mut a = sound_app();
    let v0 = p.sound.lock().unwrap().volume_pct as i32;
    a.sound_key(&Key::Char('-'), &p);
    assert_eq!(p.sound.lock().unwrap().volume_pct as i32, (v0 - 5).max(0));
    a.sound_key(&Key::Char('m'), &p);
    assert!(p.sound.lock().unwrap().muted);
    assert!(a.status().is_some_and(|s| s.0.contains("muted")));
    a.sound_key(&Key::Char('+'), &p);
    assert!(!p.sound.lock().unwrap().muted, "louder also unmutes");
    a.sound_set_volume(&p, 250);
    assert_eq!(p.sound.lock().unwrap().volume_pct, 100, "never above 100");
    assert_eq!(audit_names(&p), ["settings.sound.volume"; 4]);
}

#[test]
fn the_mixer_the_browser_route_and_the_highlight_offset_save_and_are_audited() {
    let p = FakeDevicePort::new(true, "snd-switches");
    let mut a = sound_app();
    let before = p.sound.lock().unwrap().clone();
    let (mixer0, web0) = (before.mixer, before.web_mix);
    a.sound_key(&Key::Char('M'), &p);
    assert_eq!(p.sound.lock().unwrap().mixer, !mixer0);
    a.sound_key(&Key::Char('W'), &p);
    assert_eq!(p.sound.lock().unwrap().web_mix, !web0);
    a.sound_set_highlight_offset(&p, 9000);
    assert_eq!(p.sound.lock().unwrap().highlight_offset_ms, 500, "kept in its range");
    a.sound_set_boost(&p, "card0", 6);
    assert_eq!(p.sound.lock().unwrap().boost_for("card0"), 6);
    assert_eq!(audit_names(&p), ["settings.sound.mixer", "settings.sound.web_mix", "settings.sound.highlight_offset", "settings.sound.boost"]);
}

#[test]
fn a_refused_save_shows_the_reason_and_audits_nothing() {
    let p = FakeDevicePort::new(true, "snd-refuse");
    let mut a = sound_app();
    let mixer0 = p.sound.lock().unwrap().mixer;
    *p.sound_refuses.lock().unwrap() = Some("The settings file cannot be written.".into());
    a.sound_key(&Key::Char('M'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("cannot be written")));
    a.sound_pick(&p, "Automatic (follows what is connected)");
    assert!(a.status().is_some_and(|s| !s.1));
    assert!(p.audited().is_empty());
    assert_eq!(p.sound.lock().unwrap().mixer, mixer0);
}

#[test]
fn choosing_the_output_opens_the_list_and_a_pick_is_kept() {
    let p = FakeDevicePort::new(true, "snd-out");
    let mut a = sound_app();
    a.sound_key(&Key::Char('o'), &p);
    assert!(matches!(a.modal, Some(Modal::Pick(PickKind::SoundOutput, _))));
    a.sound_pick(&p, "HDMI · ready  [PCH:3]");
    assert_eq!(p.sound.lock().unwrap().output, "PCH:3");
    a.sound_pick(&p, "Automatic (follows what is connected)");
    assert_eq!(p.sound.lock().unwrap().output, "");
    assert_eq!(p.audited(), vec![("settings.sound.output".to_string(), "PCH:3".to_string()), ("settings.sound.output".to_string(), "automatic".to_string())]);
}

#[test]
fn the_test_the_patterns_and_the_hardware_check_run_as_jobs_and_are_audited() {
    let p = FakeDevicePort::new(true, "snd-jobs");
    let mut a = sound_app();
    let finish = |a: &mut SettingsApp| a.job.take().expect("a job was started").rx.recv().unwrap();
    a.sound_key(&Key::Char('t'), &p);
    assert!(matches!(finish(&mut a), JobOut::Msg(Ok(m)) if m.contains("test sound")));
    a.sound_pattern(&p, true);
    assert!(matches!(finish(&mut a), JobOut::Msg(Ok(m)) if m.contains("pattern")));
    a.sound_hw_check(&p, 1, 0, "Master".into(), "card1".into());
    match finish(&mut a) {
        JobOut::HwCheck(id, Ok(_)) => assert_eq!(id, "card1"),
        _ => panic!("expected the hardware check"),
    }
    assert_eq!(p.sound_jobs.lock().unwrap().len(), 3);
    assert_eq!(audit_names(&p), ["settings.sound.test", "settings.sound.pattern", "settings.sound.hwcheck"]);
    // the answer to "did the second tone sound quieter?" is kept per card
    a.sound_hw_answer(&p, &ConfirmKind::SoundHwWorks("card1".into()), false);
    assert_eq!(p.sound.lock().unwrap().volume_mode_for("card1"), iyakki_shared::audioout::VolumeMode::Software);
}

#[test]
fn the_microphone_is_chosen_cycled_and_tested_and_a_silent_one_is_told() {
    let p = FakeDevicePort::new(true, "snd-mic");
    let mut a = sound_app();
    a.sound_key(&Key::Char('i'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("No microphone found")));
    *p.mics.lock().unwrap() = vec![mic("plughw:1,0", "USB mic"), mic("plughw:2,0", "Camera mic")];
    a.sound_key(&Key::Char('i'), &p);
    assert_eq!(p.voice_cfg.lock().unwrap().mic, "plughw:1,0");
    a.sound_key(&Key::Char('i'), &p);
    assert_eq!(p.voice_cfg.lock().unwrap().mic, "plughw:2,0");
    a.sound_key(&Key::Char('i'), &p);
    assert_eq!(p.voice_cfg.lock().unwrap().mic, "", "after the last one, automatic again");
    a.sound_mic_set(&p, "plughw:1,0");
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("USB mic")));
    a.sound_key(&Key::Char('r'), &p);
    assert!(matches!(a.job.take().unwrap().rx.recv().unwrap(), JobOut::Msg(Ok(m)) if m.contains("works")));
    p.mic_peak.store(10, std::sync::atomic::Ordering::SeqCst);
    a.sound_key(&Key::Char('r'), &p);
    assert!(matches!(a.job.take().unwrap().rx.recv().unwrap(), JobOut::Msg(Err(m)) if m.contains("silent")));
    assert!(p.sound_jobs.lock().unwrap()[0].contains("plughw:1,0"), "the command is aimed at the chosen input");
}

#[test]
fn the_t2_microphone_asks_before_it_is_turned_on() {
    let p = FakeDevicePort::new(true, "snd-t2");
    let mut a = sound_app();
    a.sound_t2_mic_apply(&p, true);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("no T2")));
    *p.t2.lock().unwrap() = T2Mic::Off;
    a.sound_t2_mic_apply(&p, true);
    assert_eq!(*p.t2.lock().unwrap(), T2Mic::On);
    a.sound_t2_mic_apply(&p, false);
    assert_eq!(*p.t2.lock().unwrap(), T2Mic::Off);
    assert_eq!(audit_names(&p), ["settings.sound.t2mic", "settings.sound.t2mic"]);
}

#[test]
fn the_bluetooth_route_asks_which_pair_and_stops_again() {
    let p = FakeDevicePort::new(true, "snd-bt");
    let mut a = sound_app();
    a.sound_bluetooth(&p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("No headphones")));
    p.bt_view.lock().unwrap().sinks = vec![("AA:BB".into(), "Buds".into())];
    a.sound_bluetooth(&p);
    assert!(matches!(a.modal, Some(Modal::Confirm(ConfirmKind::BluetoothSound(_), _))));
    a.sound_bluetooth_start(&p, "AA:BB");
    assert!(p.bt_view.lock().unwrap().active);
    a.sound_bluetooth(&p); // sending: the same row stops it
    assert!(!p.bt_view.lock().unwrap().active);
    assert_eq!(*p.bt_calls.lock().unwrap(), ["start AA:BB", "stop"]);
    assert_eq!(p.audited(), vec![("settings.sound.bluetooth".to_string(), "start".to_string()), ("settings.sound.bluetooth".to_string(), "stop".to_string())]);
}
