use super::*;
use iyakki_shared::story::Synth;

#[test]
fn the_unavailable_text_of_b7_is_the_shared_sentence() {
    assert_eq!(UNAVAILABLE_B7, "unavailable: this core does not serve this call");
}

#[test]
fn the_no_synth_voice_refuses_with_the_unavailable_text() {
    assert_eq!(NoSynth.synth("hello").err(), Some(UNAVAILABLE_B7.to_string()));
}

#[test]
fn a_core_without_speech_has_no_microphones_speaker_or_quick_engines() {
    let h = NoB7;
    assert!(h.system_recorders().is_none());
    assert!(h.system_players().is_none());
    assert!(h.quick_engines(&[], "/home/pat", &[]).is_empty());
}

#[test]
fn the_default_tts_status_is_no_engine_and_its_text_is_empty() {
    let h = NoB7;
    let v = VoiceSettings::default();
    let host = HostVoice::default();
    let s = h.tts_status(&v, true, "/home/pat", &host, None);
    assert!(matches!(s, TtsStatus::NoEngine));
    assert_eq!(h.tts_status_text(&s), "");
}

#[test]
fn the_default_model_host_calls_refuse_with_the_unavailable_text() {
    struct S;
    impl ServicesB7 for S {}
    assert_eq!(S.modelhost_remove("mac-x").err(), Some(UNAVAILABLE_B7.to_string()));
}

