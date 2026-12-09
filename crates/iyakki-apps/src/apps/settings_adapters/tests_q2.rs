//! Tests of the real Settings ports added by the second "Settings rest" lane: the one Devices pane that the Display and Sound areas share (F-SDK-642) with the card
//! mixers, the volume control of each card and the hardware-volume check of the Sound page (F-SDK-420, 422), the speech engines of this computer, the reading engine
//! and voice chooser, the test sentence and the voice helper of the Voice page (F-SDK-561, 563), and the Overview list of what needs attention (F-SDK-461).
//! The machine is a made-up one: `FakeHardware` for the cards and the backlight, the fake core for the outputs, the old page fakes for the rest. Jobs are waited
//! for with `wait_until`, never slept on.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use iyakki_app_settings_screen::ports::DisplayPort;
use iyakki_app_settings_sound_keys::ports::{SoundPort, VOLUME_MODES};
use iyakki_app_settings_system::ports::OverviewPort;
use crate::apps::settings::apps_port::VoiceOps;
use iyakki_app_settings_voice::ports::{self as vp, JobPort, VoicePort};
use iyakki_core_api::hardware::{Backlight, Card, Screen, Volume};
use iyakki_core_api::soundtypes::Output;
use iyakki_core_fake::{FakeCore, FakeHardware};
use iyakki_shared::hostengines as he;
use iyakki_testkit::wait_until;

use super::devices::SharedDevices;
use super::tests::world;
use super::{overview, screen, sound_keys, voice, Env};
use crate::apps::devices::{DeviceEnv, DevicesPane};
use crate::apps::settings::b_fakes_tests::FakeB;

const WAIT: Duration = Duration::from_secs(10);

/// A pane over a made-up machine: one backlight at 50 %, one sound card with a Master control at 60 %, and a fake core whose one output uses that card.
fn made_up_pane() -> (SharedDevices, Arc<FakeHardware>, Arc<FakeCore>) {
    let hw = Arc::new(FakeHardware::new());
    hw.set(|s| {
        s.screen = Screen { framebuffer: None, outputs: vec![], backlights: vec![Backlight { name: "intel_backlight".into(), value: 50, max: 100 }] };
        s.cards = vec![(Card { index: 0, name: "PCH".into(), long_name: "HDA Intel PCH".into() }, Some(Volume { control: "Master".into(), percent: 60, muted: false }))];
    });
    let core = Arc::new(FakeCore::new());
    let mut o = Output::system_default();
    o.card_id = "PCH".into();
    o.card_name = "HDA Intel PCH".into();
    o.hw_volume = Some("Master".into());
    core.sound_fake().set_outputs(vec![o]);
    let mut pane = DevicesPane::new(DeviceEnv::real());
    pane.set_core(core.clone());
    pane.set_hardware(hw.clone());
    (SharedDevices::over(pane), hw, core)
}

/// An `Env` whose Devices pane is the made-up one.
fn machine(tag: &str, admin: bool) -> (Env, Arc<FakeHardware>) {
    let (mut env, _fake) = world(tag, admin);
    let (pane, hw, _core) = made_up_pane();
    env.devices = pane;
    (env, hw)
}

// ---- one pane for Display and Sound (F-SDK-642) -----------------------------------------------------------------------------------------------------------------

#[test]
fn the_display_and_the_sound_areas_are_given_the_very_same_devices_pane() {
    let (env, _hw) = machine("q2-same", true);
    let d = screen::RealDisplay::new(&env);
    let s = sound_keys::RealSound::new(&env);
    assert!(d.shared().is_same_as(&env.devices) && s.shared().is_same_as(&env.devices) && d.shared().is_same_as(s.shared()), "one pane, not one each");
    let ports = (screen::ports(&env), sound_keys::ports(&env));
    drop(ports);
    let (other, _) = machine("q2-same-other", true);
    assert!(!other.devices.is_same_as(&env.devices), "two hosts have two panes");
}

#[test]
fn two_panes_over_one_machine_read_what_the_one_shared_pane_reads() {
    // the open question of the plan (2.5): two instances read the same as one shared instance
    let (env, hw) = machine("q2-equal", true);
    let shared_display = screen::RealDisplay::new(&env);
    let shared_sound = sound_keys::RealSound::new(&env);
    let mut own = env.clone();
    let (own_pane, _, _) = made_up_pane();
    // the second instance is built over the same made-up machine
    own_pane.with(|p| p.set_hardware(hw.clone()));
    own.devices = own_pane;
    let own_display = screen::RealDisplay::new(&own);
    let own_sound = sound_keys::RealSound::new(&own);
    assert_eq!(shared_display.brightness(), Some(50));
    assert_eq!(shared_display.brightness(), own_display.brightness());
    assert_eq!(shared_display.screens_line(), own_display.screens_line());
    assert_eq!(shared_sound.info().cards, own_sound.info().cards);
    assert_eq!(shared_sound.info().controls, own_sound.info().controls);
    assert_eq!(shared_sound.info().outputs, own_sound.info().outputs);
}

#[test]
fn a_change_made_through_display_is_seen_by_sound_on_its_next_read_because_the_pane_is_shared() {
    let (env, hw) = machine("q2-shared-change", true);
    let mut display = screen::RealDisplay::new(&env);
    let sound = sound_keys::RealSound::new(&env);
    assert_eq!(sound.info().cards[0].percent, 60);
    // the machine changes behind the pane's back (a card level moved by something else)
    hw.set(|s| s.cards[0].1.as_mut().unwrap().percent = 30);
    // Display changes the backlight: the shared pane looks at the machine again, and Sound sees the new card level too
    display.set_brightness(70).unwrap();
    assert!(hw.calls().contains(&"set_brightness(intel_backlight,70)".to_string()));
    assert_eq!(sound.info().cards[0].percent, 30, "the refresh Display caused reaches Sound");
    assert_eq!(display.brightness(), Some(70));
}

#[test]
fn the_choice_sound_saves_is_shown_by_the_shared_pane_to_every_area() {
    let (env, _hw) = machine("q2-sound-prefs", true);
    let mut sound = sound_keys::RealSound::new(&env);
    sound.set_volume(35).unwrap();
    let rows = env.devices.with(|p| p.rows(crate::apps::devices::DevTab::Sound, 0));
    let level = rows.iter().find(|r| r.title == "IYAKKI volume").and_then(|r| r.slider).map(|s| s.value);
    assert_eq!(level, Some(35), "the pane the other areas read already knows the volume Sound saved");
}

// ---- the card mixers, the volume control and the hardware check (F-SDK-420, 422) --------------------------------------------------------------------------------

#[test]
fn each_sound_card_with_a_mixer_is_listed_with_its_control_level_and_mute_and_is_changed_through_the_hardware() {
    let (env, hw) = machine("q2-cards", true);
    let mut s = sound_keys::RealSound::new(&env);
    let cards = s.info().cards;
    assert_eq!(cards.len(), 1);
    assert_eq!((cards[0].index, cards[0].percent, cards[0].muted, cards[0].control.as_str()), (0, 60, false, "Master"));
    assert!(cards[0].label.contains("HDA Intel PCH"), "{:?}", cards[0]);
    assert!(s.set_card_volume(0, 85).unwrap().contains("85"));
    assert_eq!(s.info().cards[0].percent, 85);
    assert!(s.toggle_card_mute(0).unwrap().contains("Muted"));
    assert!(s.info().cards[0].muted);
    assert!(s.toggle_card_mute(0).is_ok() && !s.info().cards[0].muted);
    let calls = hw.calls();
    assert!(calls.contains(&"set_volume(0,85)".to_string()) && calls.iter().filter(|c| c.starts_with("change_volume(0,None)")).count() == 2, "{calls:?}");
    assert!(s.set_card_volume(7, 10).unwrap_err().contains("no volume control"));
    assert!(s.toggle_card_mute(7).unwrap_err().contains("no volume control"));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_no_card_volume_control_or_check() {
    let (env, hw) = machine("q2-cards-plain", false);
    let mut s = sound_keys::RealSound::new(&env);
    assert_eq!(s.set_card_volume(0, 10).unwrap_err(), "Only administrators change this.");
    assert_eq!(s.toggle_card_mute(0).unwrap_err(), "Only administrators change this.");
    assert_eq!(s.set_volume_mode("PCH", 2).unwrap_err(), "Only administrators change this.");
    assert_eq!(s.start_hw_check("PCH").unwrap_err(), "Only administrators change this.");
    assert!(hw.calls().is_empty(), "nothing reached the hardware");
}

#[test]
fn the_volume_control_of_a_card_is_listed_and_chosen_through_the_sound_settings() {
    let (env, _hw) = machine("q2-volmode", true);
    let mut s = sound_keys::RealSound::new(&env);
    let c = s.info().controls;
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!((c[0].card_id.as_str(), c[0].mode, c[0].control.as_str()), ("PCH", 0, "Master"));
    assert!(c[0].label.contains("HDA Intel PCH") && c[0].using.contains("hardware control"), "{:?}", c[0]);
    assert_eq!(s.set_volume_mode("PCH", 2).unwrap(), "Volume control: Software.");
    let c = s.info().controls;
    assert_eq!(c[0].mode, 2);
    assert!(c[0].using.contains("software volume"), "{:?}", c[0]);
    assert!(s.set_volume_mode("PCH", 9).is_err());
    assert_eq!(VOLUME_MODES[c[0].mode], "Software");
}

#[test]
fn the_hardware_check_plays_on_a_worker_hands_its_tones_back_once_and_the_answer_sets_the_mode() {
    let (env, f) = {
        let (mut env, fake) = world("q2-hwcheck", true);
        let (pane, _hw, _core) = made_up_pane();
        env.devices = pane;
        (env, fake)
    };
    let mut s = sound_keys::RealSound::new(&env);
    assert!(s.start_hw_check("PCH").unwrap().contains("playing two tones"));
    let mut done = None;
    wait_until(WAIT, || {
        done = done.take().or_else(|| s.take_hw_check());
        done.is_some()
    });
    let (card, r) = done.unwrap();
    assert_eq!((card.as_str(), r.as_deref()), ("PCH", Ok("Played two tones.")));
    assert!(f.sound_jobs.lock().unwrap().iter().any(|l| l == "hw check 0,0 Master"), "{:?}", f.sound_jobs.lock().unwrap());
    assert!(s.take_hw_check().is_none(), "handed over once");
    assert!(s.answer_hw_check("PCH", false).unwrap().contains("software volume is used"));
    assert_eq!(s.info().controls[0].mode, 2);
    assert!(s.answer_hw_check("PCH", true).unwrap().contains("hardware volume is used"));
    assert_eq!(s.info().controls[0].mode, 1);
    assert!(s.start_hw_check("nonsense").unwrap_err().contains("no hardware volume"));
}

// ---- the speech engines, the reading engine and voice, the test sentence and the voice helper (F-SDK-561, 563) ---------------------------------------------------

fn report() -> Arc<he::Report> {
    let v = |id: &str, name: &str, langs: &[&str]| he::HVoice { id: id.into(), name: name.into(), langs: langs.iter().map(|l| l.to_string()).collect() };
    Arc::new(he::Report {
        engines: vec![
            he::Engine { kind: he::Kind::Piper, program: "/usr/bin/piper".into(), voices: vec![v("en1", "Amy", &["en-us"]), v("en2", "Ryan", &["en-us"]), v("ta1", "Valluvar", &["ta"])], problem: None },
            he::Engine { kind: he::Kind::Espeak, program: "/usr/bin/espeak".into(), voices: vec![], problem: Some("it has no voice files".into()) },
        ],
        missing: vec![(he::Kind::Festival, "festival is not installed".into())],
        at: std::time::SystemTime::now(),
    })
}

fn speech(tag: &str, admin: bool) -> (Env, Rc<FakeB>) {
    let cx = crate::apps::tests::cx_with_admin_store(tag);
    cx.services.on_login("root", "rootpass12", true);
    let mut env = cx.settings_env();
    if !admin {
        env.admin = false;
        env.policy = iyakki_sec::policy::Role::User.template();
    }
    let fake = Rc::new(FakeB::new(admin, env.dir.join("fakeb")));
    std::fs::create_dir_all(&fake.dir).unwrap();
    env.voice = fake.clone();
    env.settings = crate::apps::settings::apps_port::BasePort::settings_ref(&*fake);
    fake.ai.tts.enabled.store(true, std::sync::atomic::Ordering::SeqCst);
    *fake.ai.tts.found.lock().unwrap() = Some(report());
    (env, fake)
}

#[test]
fn the_engines_found_on_this_computer_are_listed_with_what_each_can_do_and_why_one_cannot() {
    let (env, _f) = speech("q2-speech-list", true);
    let v = voice::RealVoice::new(&env);
    let h = v.host_speech(0);
    assert!(h.enabled && !h.scanning);
    let by = |id: &str| h.engines.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("{id}: {:?}", h.engines));
    assert!(by("piper").usable && by("piper").line.contains("3 voices") && by("piper").line.contains("speaks English"), "{:?}", by("piper"));
    assert!(!by("espeak").usable && by("espeak").line == "it has no voice files");
    assert!(!by("festival").usable && by("festival").line.contains("not installed"), "a missing engine is listed with why");
    assert_eq!((h.lang.as_str(), h.voice.as_str(), h.helper.as_deref()), ("English", "automatic", Some("not open")));
    assert!(!h.sentence.is_empty());
    let ta = v.host_speech(1);
    assert!(ta.engines.iter().find(|e| e.id == "piper").unwrap().line.contains("speaks Tamil"), "the language changes what an engine says");
    assert_ne!(ta.sentence, h.sentence, "the test sentence is the language's own");
    // looking for engines switched off in this build: the page says so
    let (off, f) = speech("q2-speech-off", true);
    f.ai.tts.enabled.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(!voice::RealVoice::new(&off).host_speech(0).enabled);
}

#[test]
fn the_reading_engine_goes_round_automatic_and_each_working_engine_and_is_an_administrators_choice() {
    let (env, f) = speech("q2-speech-engine", true);
    let v = voice::RealVoice::new(&env);
    assert_eq!(v.cycle_engine(0).unwrap(), "Text to speech: piper (neural voices).");
    assert!(matches!(f.voice.voice_settings().tts, Some(iyakki_shared::voice::SpeechEngine::Host { ref engine, .. }) if engine == "piper"));
    assert!(v.host_speech(0).engines.iter().find(|e| e.id == "piper").unwrap().chosen);
    assert_eq!(v.cycle_engine(0).unwrap(), "Text to speech: automatic.", "espeak cannot be used, so the next one is automatic again");
    assert!(f.voice.voice_settings().tts.is_none());
    let (plain, _f) = speech("q2-speech-engine-plain", false);
    assert_eq!(voice::RealVoice::new(&plain).cycle_engine(0).unwrap_err(), "Only administrators change this.");
}

#[test]
fn a_voice_of_the_chosen_engine_is_picked_for_the_language_shown_and_goes_round_to_automatic() {
    let (env, f) = speech("q2-speech-voice", true);
    let v = voice::RealVoice::new(&env);
    assert!(v.cycle_voice(0).unwrap_err().contains("choose an engine"), "no engine chosen and none found automatically");
    v.cycle_engine(0).unwrap();
    assert_eq!(v.cycle_voice(0).unwrap(), "Text to speech: voice Amy.");
    assert!(matches!(f.voice.voice_settings().tts, Some(iyakki_shared::voice::SpeechEngine::Host { voice: Some(ref id), .. }) if id == "en1"));
    assert_eq!(v.host_speech(0).voice, "Amy");
    assert_eq!(v.cycle_voice(0).unwrap(), "Text to speech: voice Ryan.");
    assert_eq!(v.cycle_voice(0).unwrap(), "Text to speech: voice automatic.");
    // Tamil has its own voice: only the voices of the language are offered
    assert_eq!(v.cycle_voice(1).unwrap(), "Text to speech: voice Valluvar.");
}

#[test]
fn looking_again_asks_the_scan_and_says_when_looking_is_off() {
    let (env, f) = speech("q2-speech-recheck", true);
    let v = voice::RealVoice::new(&env);
    assert_eq!(v.recheck_engines().unwrap(), "Looking for speech engines again.");
    assert_eq!(f.ai.tts.rechecked.load(std::sync::atomic::Ordering::SeqCst), 1);
    f.ai.tts.enabled.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(v.recheck_engines().unwrap_err().contains("switched off"));
}

#[test]
fn the_test_sentence_waits_for_an_engine_and_for_the_account_and_runs_as_a_job() {
    let (env, f) = speech("q2-speech-say", true);
    let v = voice::RealVoice::new(&env);
    assert!(v.start_speak_test(0).unwrap_err().contains("No speech engine is ready"), "nothing chosen and nothing found automatically");
    *f.ai.tts.found.lock().unwrap() = None;
    assert!(v.start_speak_test(0).unwrap_err().contains("Still looking"), "while the look runs it says so");
    *f.ai.tts.found.lock().unwrap() = Some(report());
    v.cycle_engine(0).unwrap();
    v.start_speak_test(0).unwrap();
    let mut result = None;
    wait_until(WAIT, || {
        result = result.take().or_else(|| v.take_done());
        result.is_some()
    });
    assert!(result.unwrap().is_err(), "the made-up agent has no engine behind it, so the job ends with its sentence and does not hang");
    let (plain, pf) = speech("q2-speech-say-plain", false);
    pf.voice_allowed.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(voice::RealVoice::new(&plain).start_speak_test(0).unwrap_err(), "Voice is not enabled for your account.");
}

#[test]
fn the_speaker_test_plays_its_tone_on_the_core_mixer_not_in_the_ui_program() {
    let (mut env, _f) = speech("q2-speech-speaker", true);
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    env.core = core.clone();
    let v = voice::RealVoice::new(&env);
    v.start_test(vp::VoiceTest::Speaker).unwrap();
    let mut result = None;
    wait_until(WAIT, || {
        result = result.take().or_else(|| v.take_done());
        result.is_some()
    });
    assert!(result.unwrap().is_ok());
    let played = core.mixer_fake().played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert!(played[0].2 <= 44 + 22_050 * 2, "the tone is at most one second");
}

#[test]
fn the_voice_helper_opens_in_the_browser_and_closes_again_and_says_when_there_is_none() {
    let (env, f) = speech("q2-speech-helper", true);
    let v = voice::RealVoice::new(&env);
    assert!(v.toggle_helper().unwrap_err().contains("no browser"));
    f.ai.tts.helper_ok.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(v.toggle_helper().unwrap().contains("Opening the voice helper"));
    assert_eq!(v.host_speech(0).helper.as_deref(), Some("waiting for the browser"));
    *f.ai.tts.helper.lock().unwrap() = Some(iyakki_shared::voicehelper::HelperState::Connected);
    assert_eq!(v.host_speech(0).helper.as_deref(), Some("connected"));
    assert_eq!(v.toggle_helper().unwrap(), "Voice helper disconnected.");
    assert_eq!(v.host_speech(0).helper.as_deref(), Some("not open"));
    f.ai.tts.enabled.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(v.toggle_helper().unwrap_err().contains("no voice helper"));
    assert_eq!(v.host_speech(0).helper, None, "a build without one shows no line");
    let _ = vp::SPEECH_LANGS;
}

// ---- the Overview (F-SDK-461) -----------------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_overview_names_what_needs_attention_with_the_page_that_fixes_it_and_keeps_to_what_the_account_has() {
    let (env, _hw) = machine("q2-overview", true);
    let o = overview::port(&env);
    let list = o.attention();
    assert!(list.iter().all(|a| !a.title.is_empty() && !a.why.is_empty() && !a.page.is_empty()), "{list:?}");
    assert!(list.iter().any(|a| a.page == "models" && a.title == "No AI model is chosen"), "an administrator is told when no model is chosen: {list:?}");
    assert!(list.iter().all(|a| a.page != "bluetooth"), "the made-up machine has a Bluetooth controller with no firmware problem");
    // a plain account is not pointed at the pages of an administrator
    let (plain, _hw) = machine("q2-overview-plain", false);
    let list = overview::port(&plain).attention();
    assert!(list.iter().all(|a| !["models", "firewall", "sessionlog"].contains(&a.page.as_str())), "{list:?}");
    assert!(env.overview.allows_doctor() == o.allows_doctor());
}

#[test]
fn the_overview_says_so_when_the_model_is_chosen_and_the_audit_log_is_the_panels_job() {
    let (env, _hw) = machine("q2-overview-model", true);
    let mut cfg = iyakki_shared::providers::ProviderCfg::new("p1", iyakki_shared::providers::Kind::Ollama);
    cfg.enabled = true;
    cfg.models = vec!["alpha".into()];
    env.settings_update(&mut |s| s.put_provider(cfg.clone())).unwrap();
    env.settings_update(&mut |s| s.chat = Some(iyakki_story_model::pictures::ModelChoice { provider: "p1".into(), model: "alpha".into() })).unwrap();
    let list = overview::port(&env).attention();
    assert!(list.iter().all(|a| a.page != "models"), "{list:?}");
    assert!(env.audit_log.recent(50).iter().all(|l| !l.contains("overview")), "the adapter writes no audit line of its own");
}

// ---- what waits for a locked vault (F-SDK-3704) ---------------------------------------------------------------------------------------------------------------

use crate::apps::settings::account_port::FakeAcct;
use iyakki_app_settings_account::ports::VaultPort;

#[test]
fn the_vault_port_lists_what_waits_for_a_locked_vault_one_line_each_and_nothing_while_it_is_open() {
    let (mut env, _f) = world("q2-vaultwait", true);
    let acct = Rc::new(FakeAcct::new(true));
    env.vault_p = acct.clone();
    let v = super::account::ports(&env).1;
    *acct.waiting_items.lock().unwrap() = vec!["Wi-Fi password".to_string(), "MQTT password".to_string()];
    acct.user_unlocked.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(v.waiting_items().is_empty(), "an open vault has nothing waiting");
    acct.user_unlocked.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(v.waiting_items(), vec!["Wi-Fi password".to_string(), "MQTT password".to_string()]);
    assert!(v.waiting_items().iter().all(|i| i.ends_with("password")), "names only, never a value");
}
