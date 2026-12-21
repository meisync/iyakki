//! The Gemini live voice assistant's pure parts: the settings and their limits, the shortcut and language checks, the daily
//! meter, the consent card, the reasons a session ends, the connection addresses and the messages it sends. No connection,
//! no file and no shared session state (the latency log and the open-microphone counter are global, so they are not used here).

use super::*;
use crate::gemini::Tier;

#[test]
fn voice_out_parses_both_names_in_any_case_and_refuses_others() {
    assert_eq!(VoiceOut::parse(" Local "), Some(VoiceOut::Local));
    assert_eq!(VoiceOut::parse("GEMINI"), Some(VoiceOut::Gemini));
    assert_eq!(VoiceOut::parse("other"), None);
    assert_eq!(VoiceOut::default(), VoiceOut::Local);
}

#[test]
fn voice_out_serialises_as_its_lowercase_name() {
    assert_eq!(serde_json::to_string(&VoiceOut::Gemini).unwrap(), "\"gemini\"");
    assert_eq!(serde_json::from_str::<VoiceOut>("\"local\"").unwrap(), VoiceOut::Local);
    assert!(VoiceOut::Gemini.label().contains("echo cancellation"));
    assert!(VoiceOut::Local.label().starts_with("local"));
}

#[test]
fn a_live_change_with_nothing_set_is_empty() {
    assert!(LiveChange::default().is_empty());
    assert!(!LiveChange { enabled: Some(false), ..Default::default() }.is_empty(), "an explicit false is still a change");
}

#[test]
fn the_default_live_settings_are_off_with_the_documented_limits() {
    let c = LiveCfg::default();
    assert!(!c.enabled && !c.wake_handoff);
    assert_eq!(c.key, "Super+V");
    assert_eq!(c.model, DEFAULT_MODEL);
    assert_eq!((c.max_session_secs, c.idle_secs, c.day_cap_secs, c.spoken_cap_chars), (600, 30, 1800, 600));
    assert_eq!(c.voice_out, VoiceOut::Local);
    assert_eq!((c.language.as_str(), c.used_secs, c.used_tokens), ("", 0, 0));
}

#[test]
fn live_settings_read_partial_json_and_keep_the_defaults_for_the_rest() {
    let c: LiveCfg = serde_json::from_str("{\"enabled\":true,\"idle_secs\":45}").unwrap();
    assert!(c.enabled);
    assert_eq!(c.idle_secs, 45);
    assert_eq!(c.key, DEFAULT_KEY, "a field missing from the file takes the default");
    assert_eq!(c.max_session_secs, 600, "a struct-level serde default takes the Default impl value, not zero");
}

#[test]
fn live_settings_round_trip_through_json() {
    let c = LiveCfg { enabled: true, language: "ta-IN".into(), used_tokens: 77, ..Default::default() };
    let back: LiveCfg = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(back, c);
}

#[test]
fn a_range_check_names_the_setting_and_its_bounds() {
    assert_eq!(in_range("idle_secs", 5, IDLE_RANGE), Ok(5));
    assert_eq!(in_range("idle_secs", 300, IDLE_RANGE), Ok(300));
    assert_eq!(in_range("idle_secs", 4, IDLE_RANGE), Err("`idle_secs` must be between 5 and 300".to_string()));
    assert!(in_range("max_session_secs", 901, MAX_SESSION_RANGE).is_err());
}

#[test]
fn a_shortcut_is_written_with_its_modifiers_in_the_given_order() {
    assert_eq!(valid_shortcut("super+v").unwrap(), "Super+V");
    assert_eq!(valid_shortcut("ctrl + alt + f5").unwrap(), "Ctrl+Alt+F5");
    assert_eq!(valid_shortcut("win+x").unwrap(), "Super+X");
    assert_eq!(valid_shortcut("Shift+1").unwrap(), "Shift+1");
    assert_eq!(valid_shortcut("Alt+F12").unwrap(), "Alt+F12");
}

#[test]
fn a_shortcut_with_bad_parts_is_refused() {
    assert!(valid_shortcut("V").is_err(), "a key needs at least one modifier");
    assert!(valid_shortcut("Super+").is_err(), "an empty part");
    assert_eq!(valid_shortcut("Super+Super+V").unwrap_err(), "Super is given twice");
    assert_eq!(valid_shortcut("Hyper+V").unwrap_err(), "`Hyper` is not Super, Ctrl, Alt or Shift");
    assert!(valid_shortcut("Super+Esc").is_err(), "Esc is the stop key");
    assert!(valid_shortcut("Super+F13").is_err(), "function keys stop at F12");
    assert!(valid_shortcut("Super+Ctrl").is_err(), "the last part must be a key");
    assert!(valid_shortcut("Super+Ctrl+Alt+Shift+V").is_err(), "at most four parts");
}

#[test]
fn a_language_code_is_matched_in_any_case_and_empty_means_automatic() {
    assert_eq!(valid_language("").unwrap(), "");
    assert_eq!(valid_language("AUTO").unwrap(), "");
    assert_eq!(valid_language("ta-in").unwrap(), "ta-IN");
    let err = valid_language("xx-YY").unwrap_err();
    assert!(err.starts_with("the language must be one of: auto, en-US, en-GB, en-IN"), "{err}");
}

#[test]
fn the_offered_languages_start_with_english_and_each_has_a_name() {
    assert_eq!(LANGUAGES.len(), 12);
    assert_eq!(LANGUAGES[0], ("en-US", "English (US)"));
    assert_eq!(language_name("hi-IN"), "Hindi");
    assert_eq!(language_name("zz"), "automatic");
    assert_eq!(language_name(""), "automatic");
}

#[test]
fn usage_tokens_reads_the_total_count_and_drops_implausible_ones() {
    let msg = serde_json::json!({"usageMetadata": {"totalTokenCount": 1234}});
    assert_eq!(usage_tokens(&msg), Some(1234));
    assert_eq!(usage_tokens(&serde_json::json!({"usageMetadata": {"totalTokenCount": 10_000_000}})), None);
    assert_eq!(usage_tokens(&serde_json::json!({"usageMetadata": {"totalTokenCount": "5"}})), None);
    assert_eq!(usage_tokens(&serde_json::json!({})), None);
}

#[test]
fn today_counts_only_what_was_counted_on_today() {
    let c = LiveCfg { used_date: "2026-11-25".into(), used_secs: 90, used_tokens: 500, ..Default::default() };
    assert_eq!((c.used_today("2026-11-25"), c.tokens_today("2026-11-25")), (90, 500));
    assert_eq!((c.used_today("2026-11-26"), c.tokens_today("2026-11-26")), (0, 0), "a new day starts from zero");
}

#[test]
fn the_meter_text_shows_time_against_the_cap_and_the_language() {
    let c = LiveCfg { used_date: "2026-11-25".into(), used_secs: 75, language: "ta-IN".into(), ..Default::default() };
    let t = meter_text(&c, "2026-11-25");
    assert!(t.starts_with("Microphone time sent today: 1:15 of 30:00 "), "{t}");
    assert!(t.ends_with(" Language: Tamil."), "{t}");
    assert!(!t.contains("Tokens Google"), "no token line when none was counted");
    let with_tokens = LiveCfg { used_tokens: 42, used_date: "2026-11-25".into(), ..Default::default() };
    assert!(meter_text(&with_tokens, "2026-11-25").contains("Tokens Google reported today: 42"));
}

#[test]
fn the_consent_card_names_the_tier_and_the_experiment() {
    let free = consent_card_live(Tier::Free);
    assert!(free.starts_with("EXPERIMENTAL. Send your microphone to Google"));
    assert!(free.contains("FREE tier") && free.contains("may use what you send"));
    assert!(free.contains(gemini::HOST));
    let paid = consent_card_live(Tier::Paid);
    assert!(paid.contains("PAID key") && paid.contains("not used to train"));
    assert!(!paid.contains("FREE tier"));
}

#[test]
fn a_quota_message_from_google_ends_the_session_as_a_limit() {
    let e = explain_close(None, "RESOURCE_EXHAUSTED: quota", Tier::Free);
    assert_eq!(e.reason, EndReason::Limit);
    assert_eq!(e.line, gemini::limit_advice(Tier::Free));
}

#[test]
fn a_refused_key_or_missing_model_ends_the_session_as_failed() {
    let key = explain_close(None, "API key not valid", Tier::Paid);
    assert_eq!(key.reason, EndReason::Failed);
    assert!(key.line.starts_with("Google refused the key."), "{}", key.line);
    let model = explain_close(None, "model not found for this key", Tier::Paid);
    assert_eq!(model.reason, EndReason::Failed);
    assert!(model.line.contains("does not offer that model"));
}

#[test]
fn a_close_without_words_or_with_control_characters_is_a_plain_drop() {
    let empty = explain_close(Some(1000), "", Tier::Free);
    assert_eq!((empty.reason, empty.line.as_str()), (EndReason::Dropped, "The connection to Google was closed."));
    let odd = explain_close(None, "boom\u{1}", Tier::Free);
    assert_eq!(odd.reason, EndReason::Dropped);
    assert_eq!(odd.line, "The connection to Google was closed (Google said: boom).");
}

#[test]
fn a_connect_error_maps_to_limit_failed_or_dropped() {
    assert_eq!(explain_connect(&ConnectErr::Http(429, String::new()), Tier::Free, "k").reason, EndReason::Limit);
    let missing = explain_connect(&ConnectErr::Http(404, String::new()), Tier::Free, "k");
    assert_eq!(missing.reason, EndReason::Failed);
    assert_eq!(missing.line, "Google does not know the live API path or that model. Check the model name.");
    let net = explain_connect(&ConnectErr::Other("dns failed for SECRET-KEY-123".into()), Tier::Paid, "SECRET-KEY-123");
    assert_eq!(net.reason, EndReason::Dropped);
    assert!(net.line.starts_with("Google could not be reached ("));
    assert!(!net.line.contains("SECRET-KEY-123"), "the key never reaches a message");
}

#[test]
fn the_fallback_line_says_the_local_voice_answers() {
    assert_eq!(fallback_line("no key."), "Gemini voice assistant (EXPERIMENTAL): no key. The local voice answers instead.");
}

#[test]
fn the_setup_message_names_the_model_audio_reply_and_optional_language() {
    let m = setup_message("gemini-x");
    assert_eq!(m["setup"]["model"], "models/gemini-x");
    assert_eq!(m["setup"]["generationConfig"]["responseModalities"][0], "AUDIO");
    assert_eq!(m["setup"]["realtimeInputConfig"]["activityHandling"], "START_OF_ACTIVITY_INTERRUPTS");
    assert!(m["setup"]["generationConfig"].get("speechConfig").is_none(), "no language set, no speech config");
    assert_eq!(setup_message("models/gemini-x")["setup"]["model"], "models/gemini-x", "the prefix is not doubled");

    let ta = setup_message_lang("gemini-x", &[], "ta-IN");
    assert_eq!(ta["setup"]["generationConfig"]["speechConfig"]["languageCode"], "ta-IN");
    assert!(ta["setup"]["systemInstruction"]["parts"][0]["text"].as_str().unwrap().ends_with("Speak and answer in Tamil (ta-IN)."));
    let bad = setup_message_lang("gemini-x", &[], "xx");
    assert!(bad["setup"]["generationConfig"].get("speechConfig").is_none(), "an unknown code is left out");
}

#[test]
fn the_realtime_messages_carry_audio_text_and_the_end_of_audio() {
    let a = audio_message(&[1, 2, 3]);
    assert_eq!(a["realtimeInput"]["audio"]["data"], "AQID");
    assert_eq!(a["realtimeInput"]["audio"]["mimeType"], "audio/pcm;rate=16000");
    assert_eq!(audio_end_message()["realtimeInput"]["audioStreamEnd"], true);
    assert_eq!(text_message("hi")["realtimeInput"]["text"], "hi");
}

#[test]
fn a_refused_tool_call_gets_a_fixed_error_for_each_call() {
    let m = tool_refusal_message(&[("c1".into(), "get_time".into())]);
    let r = &m["toolResponse"]["functionResponses"][0];
    assert_eq!((r["id"].as_str(), r["name"].as_str()), (Some("c1"), Some("get_time")));
    assert_eq!(r["response"]["error"], "tools are not available in this session");
}

#[test]
fn the_gate_and_connection_addresses_are_built_from_the_host_and_path() {
    assert_eq!(gate_url(), "https://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent");
    assert_eq!(connect_url("K1"), "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key=K1");
}

#[test]
fn a_shortened_speech_keeps_the_whole_reply_trimmed() {
    let s = shorten_for_speech("  Hello there.  ", 600);
    assert_eq!(s.full, "Hello there.");
}

#[test]
fn the_shared_constants_have_the_values_the_protocol_needs() {
    assert_eq!(IN_RATE, 16_000);
    assert_eq!(BYTES_PER_SEC, 32_000);
    assert_eq!(MAX_CHUNK, 32_000);
    assert_eq!(DEFAULT_MODEL, "gemini-3.8-live");
    assert!(LIVE_PATH.ends_with("BidiGenerateContent"));
}

#[test]
fn the_default_start_key_depends_on_the_keyboard_and_a_picked_key_always_wins() {
    assert_eq!(effective_key("Super+V", false), "Super+V", "a PC keyboard keeps the default");
    assert_eq!(effective_key("Super+V", true), "Ctrl+Alt+V", "on a Mac keyboard Command is Super and Command+V is paste");
    assert_eq!(effective_key(MAC_DEFAULT_KEY, true), "Ctrl+Alt+V");
    for k in ["Super+G", "Ctrl+Alt+G", "Ctrl+Shift+Space", "Super+Shift+V"] {
        assert_eq!(effective_key(k, true), k, "a picked key is kept on a Mac keyboard");
        assert_eq!(effective_key(k, false), k);
    }
    assert!(!MAC_DEFAULT_KEY.contains("Super"));
}

#[test]
fn a_space_chord_without_super_is_a_valid_start_key() {
    assert_eq!(valid_shortcut("ctrl+shift+space").unwrap(), "Ctrl+Shift+Space");
    assert!(valid_shortcut("Ctrl+Spacebar").is_err());
}
