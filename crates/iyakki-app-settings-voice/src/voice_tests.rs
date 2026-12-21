//! The Voice, Wake phrase, Gemini voice and Alexa panels on the in-memory ports: the state is read through the port, the engine form sends its key once, the
//! tests of the microphone and the speaker are jobs read on the heartbeat and refused (and audited) for an account without voice, every change is the
//! administrator's, and the consent to send sound to Google or Amazon is only ever the person's own answer on its card.

use super::kit_tests::*;
use crate::alexa::AlexaPanel;
use crate::geminivoice::GeminiVoicePanel;
use crate::ports::*;
use crate::voice::VoicePanel;
use crate::voicewake::WakePanel;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const KEY: &str = "sk-CANARY-voice-engine-7731";

fn voice(admin: bool) -> (MemVoice, H<VoicePanel>) {
    let m = MemVoice::new(admin);
    let h = host(crate::voice::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn wake(admin: bool) -> (MemWake, H<WakePanel>) {
    let m = MemWake::new(admin);
    let h = host(crate::voicewake::panel(Box::new(m.clone())), TALL);
    (m, h)
}

// UX words (lane W1, row 32): the Google key line says what to do, in plain words.
#[test]
fn the_gemini_line_says_the_google_key_is_not_saved_and_where_to_add_it() {
    let (m, mut h) = gv(true);
    m.edit(|s| {
        s.enabled = true;
        s.key_stored = false;
    });
    assert!(has_text(&h.record(), "Google key: not saved (add it in Settings, Models)."), "{:?}", h.record().texts());
    assert!(!has_text(&h.record(), "(Settings, Models, Google Gemini)"));
}

fn gv(admin: bool) -> (MemGeminiVoice, H<GeminiVoicePanel>) {
    let m = MemGeminiVoice::new(admin);
    let h = host(crate::geminivoice::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn alexa(admin: bool) -> (MemAlexa, H<AlexaPanel>) {
    let m = MemAlexa::new(admin);
    let h = host(crate::alexa::panel(Box::new(m.clone())), TALL);
    (m, h)
}

// ---- Voice ----

#[test]
fn the_voice_state_is_read_through_the_port() {
    let (_m, mut h) = voice(true);
    let l = h.record();
    assert!(has_text(&l, "Reading aloud with Piper.") && has_text(&l, "Speech-to-text engine") && has_text(&l, "none") && has_text(&l, "Text-to-speech engine") && has_text(&l, "Piper (this computer)"));
    assert!(has_text(&l, "End after a pause") && has_text(&l, "1.5 s") && has_text(&l, "100%") && has_text(&l, "sentence + word"));
    let p = crate::voice::panel(Box::new(MemVoice::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("voice", "VoicePort", "Voice"));
    assert!(p.summary().unwrap().contains("Reading aloud"));
}

#[test]
fn an_engine_is_saved_with_a_key_that_goes_to_the_port_once_and_is_never_shown_or_audited() {
    let (m, mut h) = voice(true);
    key(&mut h, 's');
    assert!(has_text(&h.record(), "Speech-to-text engine"));
    fill(&mut h, &[None, Some("ftp://nope"), Some("whisper-1"), Some(KEY), Some("en")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "must start with http"));
    fill_again(&mut h, &[None, Some("http://127.0.0.1:9000/v1/audio/transcriptions"), Some("whisper-1"), Some(KEY), Some("en")]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.keys(), vec![KEY.to_string()]);
    assert_eq!(m.now().stt, "HTTP endpoint");
    assert!(m.audited().contains(&("settings.voice.stt".to_string(), String::new())));
    let l = h.record();
    assert!(!everything(&l).contains(KEY) && !h.app.p.status().unwrap().1.contains(KEY));
    for (a, d) in m.audited() {
        assert!(!a.contains(KEY) && !d.contains(KEY));
    }
}

#[test]
fn the_reading_voice_may_be_the_browsers_and_an_engine_can_be_cleared() {
    let (m, mut h) = voice(true);
    key(&mut h, 'v');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None, Some(""), None, Some(""), Some("")]);
    assert_eq!(m.now().tts, "browser voice");
    assert!(m.audited().contains(&("settings.voice.tts".to_string(), "browser".to_string())));
    key(&mut h, 'V');
    assert_eq!(m.now().tts, "none");
    assert!(m.audited().contains(&("settings.voice.tts".to_string(), "cleared".to_string())));
}

#[test]
fn the_switches_and_steps_say_what_they_did_and_are_audited() {
    let (m, mut h) = voice(true);
    key(&mut h, 'a');
    assert!(h.app.p.status().unwrap().1.contains("Send at once is on"));
    key(&mut h, 'u');
    assert!(h.app.p.status().unwrap().1.contains("only when you stop it"));
    key(&mut h, 'W');
    assert!(h.app.p.status().unwrap().1.contains("Correct my wording is on"));
    assert!(m.audited().contains(&("voice.fixwording".to_string(), "on".to_string())));
    key(&mut h, 'U');
    assert!(h.app.p.status().unwrap().1.contains("A pause of 2.0 s ends a dictation."));
    assert!(m.audited().contains(&("settings.voice.pause".to_string(), "2000".to_string())));
    key(&mut h, 'f');
    assert!(m.audited().contains(&("settings.voice.speed".to_string(), "125".to_string())));
    key(&mut h, 'h');
    assert!(m.audited().contains(&("settings.voice.highlight".to_string(), "Sentence only".to_string())));
    assert!(has_text(&h.record(), "125%") && has_text(&h.record(), "sentence only"));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_but_tests_their_hardware_as_a_job() {
    let (m, mut h) = voice(false);
    let l = h.record();
    for name in ["Speech-to-text engine", "Commands", "Send at once", "Pause length"] {
        assert!(action_of(&l, name).is_none(), "{name} is not offered");
    }
    key(&mut h, 'a');
    assert!(m.audited().contains(&("settings.denied".to_string(), "Voice".to_string())));
    assert!(!m.now().auto_send);
    tap(&mut h, "Test the microphone");
    assert!(m.audited().contains(&("voice.test".to_string(), "m".to_string())));
    assert!(has_text(&h.record(), "Working: listening to the microphone"));
    tap(&mut h, "Test the speaker");
    assert!(h.app.p.status().unwrap().1.contains("Wait until"), "one job at a time");
    m.finish(Ok("Microphone works: 1.0 s captured, peak level 5000 of 32767.".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "Microphone works") && !has_text(&h.record(), "Working:"));
    tap(&mut h, "Test speech to text");
    m.finish(Err("Microphone opened but it is silent (peak 3).".into()));
    beat(&mut h);
    assert!(!h.app.p.status().unwrap().0);
    assert_eq!(m.tests(), vec![VoiceTest::Mic, VoiceTest::Stt]);
}

#[test]
fn the_speech_engines_of_this_computer_are_listed_with_what_each_can_do_and_why_one_cannot() {
    let (_m, mut h) = voice(true);
    let l = h.record();
    assert!(has_text(&l, "Speech engines on this computer"));
    assert!(has_text(&l, "2 voices \u{b7} speaks English \u{b7} can save audio"), "{:?}", l.texts());
    assert!(has_text(&l, "festival") && has_text(&l, "not installed"), "an engine that cannot be used says why");
    assert!(has_text(&l, "2 to choose from"));
    assert!(has_text(&l, "This is a test sentence in English."));
    assert!(has_text(&l, "Voice helper in the browser: not open"));
}

#[test]
fn the_reading_engine_goes_round_automatic_each_working_engine_and_back_and_is_audited() {
    let (m, mut h) = voice(true);
    tap(&mut h, "Reading engine");
    assert_eq!(m.speech().chosen.as_deref(), Some("piper"));
    assert!(has_text(&h.record(), "chosen") && has_text(&h.record(), "piper"));
    key(&mut h, 'e');
    assert_eq!(m.speech().chosen.as_deref(), Some("espeak"), "festival is not usable, so it is skipped");
    key(&mut h, 'e');
    assert_eq!(m.speech().chosen, None, "after the last one it is automatic again");
    assert_eq!(m.audited().iter().filter(|a| a.0 == "settings.voice.tts").count(), 3);
}

#[test]
fn a_voice_is_chosen_only_once_an_engine_is_chosen_and_goes_round_to_automatic() {
    let (m, mut h) = voice(true);
    tap(&mut h, "Voice");
    assert!(h.app.p.status().unwrap().1.contains("choose an engine of this computer"), "no engine chosen yet");
    key(&mut h, 'e');
    tap(&mut h, "Voice");
    assert_eq!(m.speech().voice.as_deref(), Some("amy"));
    key(&mut h, 'g');
    assert_eq!(m.speech().voice.as_deref(), Some("ryan"));
    key(&mut h, 'g');
    assert_eq!(m.speech().voice, None);
    assert!(has_text(&h.record(), "voice automatic"));
}

#[test]
fn the_language_changes_the_test_sentence_and_the_voices_shown() {
    let (_m, mut h) = voice(false);
    tap(&mut h, "Language");
    let l = h.record();
    assert!(has_text(&l, "Tamil") && has_text(&l, "This is a test sentence in Tamil.") && has_text(&l, "speaks Tamil"));
    for _ in 0..4 {
        key(&mut h, 'l');
    }
    assert!(has_text(&h.record(), "This is a test sentence in English."), "five languages, then round again");
}

#[test]
fn the_test_sentence_is_a_job_that_waits_for_the_account_voice_and_the_one_before() {
    let (m, mut h) = voice(false);
    tap(&mut h, "Test sentence");
    assert!(m.audited().contains(&("voice.test".to_string(), "speak".to_string())));
    assert!(has_text(&h.record(), "Working: speaking"));
    key(&mut h, 'y');
    assert!(h.app.p.status().unwrap().1.contains("Wait until"), "one job at a time");
    m.finish(Ok("Synthesised a sentence with piper and played it.".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "Synthesised a sentence") && !has_text(&h.record(), "Working:"));
    assert_eq!(m.speech().spoken, vec!["English".to_string()]);
    let (m, mut h) = voice(false);
    m.forbid_use();
    key(&mut h, 'y');
    assert!(m.audited().contains(&("voice.denied".to_string(), "speak".to_string())));
    assert!(m.speech().spoken.is_empty());
}

#[test]
fn looking_again_and_the_voice_helper_are_for_everyone_with_voice_and_say_what_happened() {
    let (m, mut h) = voice(false);
    tap(&mut h, "Look again");
    assert_eq!(m.speech().rechecks, 1);
    assert!(m.audited().contains(&("voice.recheck".to_string(), String::new())));
    tap(&mut h, "Open the voice helper");
    assert!(has_text(&h.record(), "Voice helper in the browser: waiting for the browser"));
    assert!(m.audited().contains(&("voice.helper".to_string(), "opened".to_string())));
    tap(&mut h, "Disconnect the voice helper");
    assert!(has_text(&h.record(), "Voice helper in the browser: not open"));
    assert!(m.audited().contains(&("voice.helper".to_string(), "disconnected".to_string())));
    m.refuse(Some("The browser cannot be opened."));
    key(&mut h, 'o');
    assert!(h.app.p.status().unwrap().1.contains("cannot be opened"));
}

#[test]
fn a_person_who_is_not_an_administrator_does_not_choose_the_reading_engine_or_voice() {
    let (m, mut h) = voice(false);
    let l = h.record();
    assert!(action_of(&l, "Reading engine").is_none() && action_of(&l, "Voice").is_none());
    key(&mut h, 'e');
    key(&mut h, 'g');
    assert_eq!(m.speech().chosen, None);
    assert!(m.audited().contains(&("settings.denied".to_string(), "Voice".to_string())));
}

#[test]
fn an_account_without_voice_is_refused_audited_and_told_so() {
    let (m, mut h) = voice(false);
    m.forbid_use();
    assert!(has_text(&h.record(), "Voice is not enabled for your account"));
    tap(&mut h, "Test the microphone");
    assert!(h.app.p.status().unwrap().1.contains("Voice is not enabled for your account"));
    assert!(m.audited().contains(&("voice.denied".to_string(), "test".to_string())));
    assert!(m.tests().is_empty());
}

#[test]
fn the_commands_form_needs_both_commands() {
    let (m, mut h) = voice(true);
    key(&mut h, 'c');
    fill(&mut h, &[Some(""), None]);
    assert!(h.app.p.modal_open());
    fill(&mut h, &[Some("arecord -q -D hw:1"), None]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.now().record_cmd, "arecord -q -D hw:1");
    assert!(m.audited().contains(&("settings.voice.commands".to_string(), String::new())));
}

#[test]
fn the_voice_page_opens_the_pages_of_the_assistants() {
    let (_m, mut h) = voice(true);
    tap(&mut h, "Wake phrase (experimental)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("voicewake".into())));
    tap(&mut h, "Gemini voice (experimental)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("geminivoice".into())));
    tap(&mut h, "Alexa");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("alexa".into())));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- Wake phrase ----

#[test]
fn the_wake_phrase_is_off_labelled_experimental_and_says_why_it_does_not_listen() {
    let (m, mut h) = wake(true);
    let l = h.record();
    assert!(has_text(&l, "EXPERIMENTAL, opt-in and off by default") && has_text(&l, "Wake phrase") && has_text(&l, "experimental") && has_text(&l, "Off"));
    key(&mut h, 'M');
    assert!(m.now().wake_on);
    assert!(h.app.p.status().unwrap().1.contains("The wake phrase (experimental) is on") && h.app.p.status().unwrap().1.contains("may miss you"));
    assert!(m.audited().contains(&("voice.assistant".to_string(), "wake-on".to_string())));
    assert!(has_text(&h.record(), "a red sign shows while it does"));
    m.edit(|s| s.muted = true);
    assert!(has_text(&h.record(), "the microphone is muted, so nothing listens"));
    m.edit(|s| {
        s.muted = false;
        s.paused = Some("Wake phrase paused: a page is using the microphone.".into());
    });
    let l = h.record();
    assert!(has_text(&l, "now paused: a page is using the microphone.") && has_text(&l, "listens again by itself") && !has_text(&l, "Wake phrase paused"));
}

#[test]
fn the_wake_phrase_refuses_with_the_reason_when_there_is_no_model_or_my_iyakki_is_off() {
    let (m, mut h) = wake(true);
    m.edit(|s| s.no_model = Some("no wake model is installed".into()));
    key(&mut h, 'M');
    assert!(!m.now().wake_on && h.app.p.status().unwrap().1.contains("no wake model is installed"));
    assert!(m.audited().is_empty(), "a refusal is not an audited change");
    assert!(has_text(&h.record(), "Off: no wake model is installed"));
    m.edit(|s| s.no_model = None);
    m.edit(|s| s.my_on = false);
    key(&mut h, 'M');
    assert!(h.app.p.status().unwrap().1.contains("Turn on My IYAKKI first"));
}

#[test]
fn the_sensitivity_and_the_other_choices_each_say_what_they_do_and_are_audited() {
    let (m, mut h) = wake(true);
    key(&mut h, 'N');
    assert!(h.app.p.status().unwrap().1.contains("sensitivity: high"));
    key(&mut h, 'N');
    assert!(h.app.p.status().unwrap().1.contains("sensitivity: low"));
    for (k, text, audit) in [('T', "second check of the wake phrase (experimental) is on", "wake-confirm-on"), ('A', "Spoken approvals are on", "spoken-approvals-on"), ('E', "Echo cancellation is on", "echo-cancel-on")] {
        key(&mut h, k);
        assert!(h.app.p.status().unwrap().1.contains(text), "{k}");
        assert!(m.audited().contains(&("voice.assistant".to_string(), audit.to_string())), "{audit}");
    }
    key(&mut h, 'L');
    assert!(h.app.p.status().unwrap().1.contains("A card still asks in every session"));
    assert!(m.audited().contains(&("voice.cloud_stream".to_string(), "allowed".to_string())));
    let w = m.now();
    assert!(w.confirm_on && w.spoken_approvals && w.echo_cancel && w.cloud_stream);
}

#[test]
fn confirm_by_voice_goes_low_risk_default_to_all_ordinary_to_off_says_its_limits_and_is_audited() {
    let (m, mut h) = wake(true);
    assert_eq!(m.now().confirm_voice, 1, "the default is low-risk actions only");
    assert!(has_text(&h.record(), "Confirm by voice"));
    key(&mut h, 'V');
    let said = h.app.p.status().unwrap().1;
    assert!(said.contains("All ordinary actions") && said.contains("always need a tap"), "{said}");
    assert_eq!(m.now().confirm_voice, 2);
    key(&mut h, 'V');
    assert!(h.app.p.status().unwrap().1.contains("Off"));
    key(&mut h, 'V');
    assert!(h.app.p.status().unwrap().1.contains("Low-risk actions only"));
    assert!(m.audited().contains(&("voice.assistant".to_string(), "confirm-by-voice".to_string())));
    let (m, mut h) = wake(false);
    key(&mut h, 'V');
    assert_eq!(m.now().confirm_voice, 1, "only an administrator changes it");
}

#[test]
fn a_person_who_is_not_an_administrator_reads_the_wake_page_and_changes_nothing() {
    let (m, mut h) = wake(false);
    assert!(has_text(&h.record(), "An administrator changes these"));
    assert!(action_of(&h.record(), "Wake phrase on/off").is_none());
    key(&mut h, 'M');
    key(&mut h, 'N');
    assert!(!m.now().wake_on && m.now().sensitivity == 1);
    assert!(m.audited().iter().all(|(a, d)| a == "settings.denied" && d == "Wake phrase"));
    tap(&mut h, "Open Voice");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("voice".into())));
}

// ---- Gemini voice ----

#[test]
fn turning_gemini_voice_on_never_gives_the_consent_and_nothing_is_sent_without_it() {
    let (m, mut h) = gv(true);
    let l = h.record();
    assert!(has_text(&l, "EXPERIMENTAL: off by default") && has_text(&l, "No session is open.") && has_text(&l, "Not given: nothing is sent"));
    key(&mut h, 'o');
    assert!(m.now().enabled);
    assert_eq!(m.now().consent, LiveConsent::Missing, "switching it on is not a yes");
    assert!(h.app.p.status().unwrap().1.contains("Nothing is sent until you say yes"));
    assert!(m.audited().iter().any(|(a, _)| a == "settings.gemini_voice"));
}

#[test]
fn the_consent_card_is_answered_by_the_person_and_taken_back_after_asking() {
    let (m, mut h) = gv(true);
    key(&mut h, 'C');
    assert!(has_text(&h.record(), "Send my microphone to Google? (EXPERIMENTAL)") && has_text(&h.record(), "While a session is open your microphone goes to Google"));
    fill(&mut h, &[None]);
    assert_eq!(m.now().consent, LiveConsent::Missing, "the default answer is No");
    assert!(h.app.p.status().unwrap().1.contains("stays on this computer"));
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    assert!(matches!(m.now().consent, LiveConsent::Given(_)));
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "consent given for the microphone".to_string())));
    key(&mut h, 'C');
    assert!(has_text(&h.record(), "Take your yes back?"));
    tap(&mut h, "Take it back");
    assert_eq!(m.now().consent, LiveConsent::Missing);
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "consent taken back".to_string())));
}

#[test]
fn the_numbers_move_in_steps_and_the_choices_cycle_and_each_change_is_audited() {
    let (m, mut h) = gv(true);
    tap(&mut h, "Increase Session length");
    assert_eq!(m.now().session_secs, 600);
    tap(&mut h, "Decrease Session length");
    tap(&mut h, "Decrease Session length");
    assert_eq!(m.now().session_secs, 120);
    tap(&mut h, "Increase Daily cap of microphone time");
    assert_eq!(m.now().day_cap_secs, 3600);
    tap(&mut h, "Decrease Quiet time");
    assert_eq!(m.now().idle_secs, 10);
    tap(&mut h, "Increase Spoken reply");
    assert_eq!(m.now().spoken_cap_chars, 900);
    tap(&mut h, "Who speaks");
    assert!(m.now().gemini_speaks);
    tap(&mut h, "Language");
    assert_eq!(m.now().language, "en-US");
    tap(&mut h, "Language");
    tap(&mut h, "Previous language");
    tap(&mut h, "Previous language");
    assert_eq!(m.now().language, "", "back to automatic");
    tap(&mut h, "Start key");
    assert_eq!(m.now().shortcut, "Super+G");
    tap(&mut h, "Wake phrase hand-off (experimental, opt-in)");
    assert!(m.now().wake_handoff);
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "A session ends after 600 seconds.".to_string())));
    assert!(m.audited().iter().any(|(_, d)| d.starts_with("The wake phrase (experimental, opt-in) may open")));
}

#[test]
fn stop_now_is_for_everyone_and_says_whether_a_session_was_open() {
    let (m, mut h) = gv(false);
    m.edit(|s| s.session_open = true);
    assert!(has_text(&h.record(), "A session is open: the microphone is open (red sign)."));
    tap(&mut h, "Stop now (Gemini voice assistant)");
    assert_eq!(m.stops(), 1);
    assert!(h.app.p.status().unwrap().1.contains("microphone is shut"));
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "stopped an open session".to_string())));
    tap(&mut h, "Stop now (Gemini voice assistant)");
    assert!(h.app.p.status().unwrap().1.contains("No Gemini voice session was open"));
    assert!(m.audited().contains(&("settings.gemini_voice".to_string(), "stop asked, none was open".to_string())));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_no_gemini_voice_setting() {
    let (m, mut h) = gv(false);
    assert!(action_of(&h.record(), "Increase Session length").is_none() && action_of(&h.record(), "Gemini voice assistant on/off").is_none());
    key(&mut h, 'o');
    key(&mut h, 'v');
    assert!(!m.now().enabled && !m.now().gemini_speaks);
    assert!(m.audited().iter().all(|(a, d)| a == "settings.denied" && d == "Gemini voice"));
    // their own yes is theirs to give and to take back
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    assert!(matches!(m.now().consent, LiveConsent::Given(_)));
}

#[test]
fn a_refusal_of_the_port_is_said() {
    let (m, mut h) = gv(true);
    m.refuse(Some("The settings are busy; try again."));
    key(&mut h, 'o');
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("busy"));
    assert!(m.audited().is_empty());
}

// ---- Alexa ----

#[test]
fn alexa_is_off_optional_and_says_when_the_owner_has_not_set_it_up() {
    let (m, mut h) = alexa(true);
    let l = h.record();
    assert!(has_text(&l, "Optional, off by default") && has_text(&l, "Off (the default)"));
    m.edit(|s| s.configured = false);
    assert!(has_text(&h.record(), "Not available: the owner has not put an Alexa Voice Service product"));
    key(&mut h, 'C');
    assert!(!h.app.p.modal_open() && h.app.p.status().unwrap().1.contains("Alexa is not set up on this computer"));
    assert!(m.audited().is_empty());
}

#[test]
fn alexa_is_switched_by_an_administrator_and_the_yes_is_the_persons_own() {
    let (m, mut h) = alexa(true);
    key(&mut h, 'o');
    assert!(m.now().enabled && m.audited().contains(&("settings.alexa".to_string(), "switched on".to_string())));
    assert!(m.now().consent.is_none(), "switching it on is not a yes");
    key(&mut h, 'C');
    assert!(has_text(&h.record(), "Send my voice to Amazon?") && has_text(&h.record(), "Amazon's assistant is not IYAKKI's"));
    fill(&mut h, &[None]);
    assert!(m.now().consent.is_none(), "the default answer is No");
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    assert!(m.now().consent.is_some());
    assert!(m.audited().contains(&("settings.alexa".to_string(), "consent given for the voice".to_string())));
    assert!(has_text(&h.record(), "Take my yes back") && has_text(&h.record(), "Yes, on"));
    key(&mut h, 'C');
    assert!(m.now().consent.is_none() && m.audited().contains(&("settings.alexa".to_string(), "consent taken back".to_string())));
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_switch_alexa() {
    let (m, mut h) = alexa(false);
    assert!(action_of(&h.record(), "Alexa on/off").is_none());
    key(&mut h, 'o');
    assert!(!m.now().enabled);
    assert_eq!(m.audited(), vec![("settings.denied".to_string(), "Alexa".to_string())]);
    m.refuse(Some("the consent file is read-only"));
    key(&mut h, 'C');
    press(&mut h, UiKey::Right);
    fill(&mut h, &[None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "read-only"));
}

// ---- rows and cards (owner request 2026-12-06): groups of rows with one control each, a card per speech engine, experimental pages labelled ---------------

#[test]
fn the_page_is_groups_of_rows_with_one_control_each_and_no_wall_of_twenty_buttons() {
    let (_m, mut h) = voice(true);
    let l = h.record();
    for g in ["Speech to text", "Dictation", "Reading aloud", "Reading engine and voice", "More voice pages"] {
        assert!(has_text(&l, g), "{g}");
    }
    // a switch is a switch (state in the control), a choice shows its value, a chevron opens a page or a form
    for sw in ["Send at once", "End after a pause", "Keep listening", "Correct my wording", "Read replies aloud", "Word timing from sound"] {
        assert!(l.ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, hh) if hh.name == sw && hh.role == iyakki_ui_sdk::canvas::Role::Switch)), "{sw}");
    }
    for old in ["Pause length: ", "Clear speech-to-text: "] {
        assert!(!names(&l).iter().any(|n| n.starts_with(old)), "{old}");
    }
}

#[test]
fn the_wake_phrase_and_gemini_voice_stay_labelled_experimental_and_off_by_default() {
    let (_m, mut h) = voice(true);
    let l = h.record();
    assert!(action_of(&l, "Wake phrase (experimental)").is_some() && action_of(&l, "Gemini voice (experimental)").is_some());
    assert!(has_text(&l, "Off by default. Experimental."));
}

#[test]
fn the_page_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(crate::voice::panel(Box::new(MemVoice::new(true))), size);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            iyakki_settings_panel::cardcheck::assert_laid_out(&l, size, "voice", 100);
        }
    }
}

#[test]
fn tab_and_f6_walk_the_buttons_in_the_order_they_are_drawn() {
    let order = iyakki_settings_panel::cardcheck::walk_order(crate::voice::panel(Box::new(MemVoice::new(true))));
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("Speech-to-text engine") < pos("Test the microphone") && pos("Test the microphone") < pos("Text-to-speech engine"), "{order:?}");
}

#[test]
fn the_three_assistant_pages_are_a_card_with_a_state_and_rows_for_the_settings_and_stay_experimental() {
    let (_m, mut h) = wake(true);
    let l = h.record();
    assert!(has_text(&l, "EXPERIMENTAL, opt-in and off by default") && action_of(&l, "Wake phrase on/off").is_some() && action_of(&l, "Wake sensitivity").is_some());
    let (_m, mut h) = gv(true);
    let l = h.record();
    assert!(has_text(&l, "EXPERIMENTAL: off by default") && action_of(&l, "Gemini voice assistant on/off").is_some() && action_of(&l, "Decrease Session length").is_some());
    let (_m, mut h) = alexa(true);
    assert!(action_of(&h.record(), "Consent card").is_some() && action_of(&h.record(), "Open Voice").is_some());
}

#[test]
fn the_assistant_pages_do_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    fn laid<P: iyakki_settings_panel::SettingsPanel>(make: &dyn Fn() -> P, what: &str) {
        for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
            for scale in [1.0f32, 3.0] {
                let mut h = host(make(), size);
                h.text_scale = scale;
                h.resize(size.0 as f32, size.1 as f32);
                iyakki_settings_panel::cardcheck::assert_laid_out(&h.record(), size, what, 100);
            }
        }
    }
    laid(&|| crate::voicewake::panel(Box::new(MemWake::new(true))), "wake");
    laid(&|| crate::geminivoice::panel(Box::new(MemGeminiVoice::new(true))), "geminivoice");
    laid(&|| crate::alexa::panel(Box::new(MemAlexa::new(true))), "alexa");
}

// KI-32200 (F-GEMVOICE-9990): the Start key row names the key in force and, on a Mac keyboard, why it is not Super+V.
#[test]
fn the_start_key_row_on_a_mac_keyboard_names_ctrl_alt_v_and_says_why_and_a_pc_keeps_super_v() {
    let (m, h) = gv(true);
    let mut h = h;
    assert!(has_text(&h.record(), "Super+V starts a session") && !has_text(&h.record(), "Command is Super"), "{:?}", h.record().texts());
    m.set_mac_keyboard(true);
    let l = h.record();
    assert!(has_text(&l, "Ctrl+Alt+V starts a session") && has_text(&l, "Command is Super") && has_text(&l, "paste"), "{:?}", l.texts());
    // a person who is not an administrator reads the same row
    let (m2, mut h2) = gv(false);
    m2.set_mac_keyboard(true);
    let l2 = h2.record();
    assert!(has_text(&l2, "Ctrl+Alt+V starts a session") && has_text(&l2, "Command is Super"), "{:?}", l2.texts());
}

#[test]
fn the_voice_settings_say_which_agent_the_microphone_uses_and_the_idle_timeout_cycles_with_one_confirmation_for_never() {
    let (m, mut h) = wake(true);
    let l = h.record();
    assert!(has_text(&l, "The microphone uses My IYAKKI (default) unless Gemini live voice is turned on in Settings -> Gemini voice and served"), "which agent");
    assert!(has_text(&l, "Stop listening after being idle for") && has_text(&l, "1 minute"), "the default is shown");
    assert_eq!(m.now().idle_s, 60);
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 300, "1 minute -> 5 minutes");
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 300, "never is not set before the confirmation");
    assert!(h.app.p.status().unwrap().1.contains("keeps the microphone open until you stop it"));
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 0, "the second press confirms");
    assert!(m.audited().contains(&("voice.assistant".to_string(), "idle-timeout 0 s".to_string())));
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 30, "then round to 30 seconds");
    key(&mut h, 'I');
    key(&mut h, 'I');
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 0, "confirmed once: never is reached again without asking");
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_change_the_idle_timeout() {
    let (m, mut h) = wake(false);
    key(&mut h, 'I');
    assert_eq!(m.now().idle_s, 60);
}

// ---- speech-to-text: detect a local server, pick a transcription model with the SDK model picker (lane sttpick, owner request 2026-12-17) ----

fn lemonade_found() -> SttFound {
    SttFound { name: "Lemonade".into(), base: "http://127.0.0.1:13305/api/v1".into(), models: vec!["Whisper-Tiny".into(), "Whisper-Base".into()] }
}

fn typed(h: &mut H<VoicePanel>, t: &str) {
    h.record();
    h.event(&iyakki_ui_sdk::event::UiEvent::Text(t.to_string()));
}

#[test]
fn a_detected_local_server_lists_its_transcription_models_in_the_sdk_model_picker_and_a_pick_fills_url_and_model() {
    let (m, mut h) = voice(true);
    m.set_detected(vec![lemonade_found()]);
    key(&mut h, 's');
    assert!(h.app.p.modals().is_model_pick(), "the picker of the SDK opens first");
    assert!(has_text(&h.record(), "Whisper-Tiny") && has_text(&h.record(), "Whisper-Base"), "{:?}", h.record().texts());
    typed(&mut h, "tiny");
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.modal_open() && !h.app.p.modals().is_model_pick(), "the form opens with the pick in it");
    let l = h.record();
    assert!(has_text(&l, "http://127.0.0.1:13305/api/v1/audio/transcriptions") && has_text(&l, "Whisper-Tiny"), "{:?}", l.texts());
    fill(&mut h, &[None, None, None, None, None]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.drafts(), vec![(true, 0, "http://127.0.0.1:13305/api/v1/audio/transcriptions".to_string(), "Whisper-Tiny".to_string())]);
    assert!(m.keys().is_empty(), "a local server needs no key and none was stored");
}

#[test]
fn other_in_the_picker_opens_the_free_text_form_with_nothing_prefilled() {
    let (m, mut h) = voice(true);
    m.set_detected(vec![lemonade_found()]);
    key(&mut h, 's');
    typed(&mut h, "other");
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.modal_open() && !h.app.p.modals().is_model_pick());
    fill(&mut h, &[None, None, None, None, None]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "Type the engine's address"), "an empty address is refused, not defaulted");
    assert!(m.drafts().is_empty());
}

#[test]
fn nothing_detected_says_so_honestly_and_prefills_no_address() {
    let (m, mut h) = voice(true);
    key(&mut h, 's');
    assert!(h.app.p.modal_open() && !h.app.p.modals().is_model_pick(), "no picker with nothing to pick");
    let said = h.app.p.status().unwrap();
    assert!(!said.0 && said.1.contains("No speech-to-text server answered on this computer") && said.1.contains("13305"), "{said:?}");
    assert!(!everything(&h.record()).contains("8080/v1/audio/transcriptions"), "no guessed address");
    fill(&mut h, &[None, None, None, None, None]);
    assert!(m.drafts().is_empty() && has_text(&h.record(), "Type the engine's address"));
}

#[test]
fn a_server_with_no_speech_model_is_named_and_the_look_never_blocks_the_page() {
    let (m, mut h) = voice(true);
    m.set_detected(vec![SttFound { name: "Ollama".into(), base: "http://127.0.0.1:11434/v1".into(), models: vec![] }]);
    m.hold_detect();
    key(&mut h, 's');
    assert!(!h.app.p.modal_open(), "still looking: no dialog yet and the page answers");
    assert!(has_text(&h.record(), "Looking for a speech-to-text server"), "{:?}", h.record().texts());
    beat(&mut h);
    assert!(!h.app.p.modal_open());
    m.release_detect();
    beat(&mut h);
    assert!(h.app.p.modal_open() && !h.app.p.modals().is_model_pick(), "a server without a speech model gives the form");
    assert!(h.app.p.status().unwrap().1.contains("Ollama") && h.app.p.status().unwrap().1.contains("no speech-to-text model"), "{:?}", h.app.p.status());
}

#[test]
fn the_local_command_type_still_works_without_any_detection_result_and_cancel_leaves_nothing() {
    let (m, mut h) = voice(true);
    m.set_detected(vec![lemonade_found()]);
    key(&mut h, 's');
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && m.drafts().is_empty(), "closing the picker changes nothing");
    tap(&mut h, "Pick a local speech model");
    assert!(h.app.p.modals().is_model_pick());
    press(&mut h, UiKey::Esc);
    let (m2, mut h2) = voice(true);
    key(&mut h2, 's');
    press(&mut h2, UiKey::Right);
    fill(&mut h2, &[None, Some("whisper-cli -m model.bin -f {wav}"), None, Some(""), Some("")]);
    assert_eq!(m2.now().stt, "local command");
    assert_eq!(m2.drafts()[0].1, 1);
}

#[test]
fn a_person_who_is_not_an_administrator_does_not_start_a_look() {
    let (m, mut h) = voice(false);
    assert!(action_of(&h.record(), "Pick a local speech model").is_none());
    key(&mut h, 's');
    assert!(m.detects() == 0 && !h.app.p.modal_open());
}

#[test]
fn the_chat_tool_reports_what_is_found_asks_nothing_and_changes_nothing() {
    use iyakki_settings_panel::SettingsPanel;
    let m = MemVoice::new(true);
    m.set_detected(vec![lemonade_found()]);
    let mut v = crate::voice::panel(Box::new(m.clone()));
    assert!(v.tool_specs().iter().any(|t| t.name == "voice_stt_detect" && !t.ask));
    let said = v.run_tool("voice_stt_detect", "{}").unwrap();
    assert!(said.contains("Lemonade") && said.contains("Whisper-Tiny") && said.contains("http://127.0.0.1:13305/api/v1/audio/transcriptions"), "{said}");
    let m2 = MemVoice::new(true);
    let mut v2 = crate::voice::panel(Box::new(m2.clone()));
    assert!(v2.run_tool("voice_stt_detect", "{}").unwrap().contains("No speech-to-text server answered"));
    assert!(m.audited().is_empty() && m.drafts().is_empty());
}
