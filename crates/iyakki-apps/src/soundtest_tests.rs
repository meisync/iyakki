use super::*;
use iyakki_core_api::MixerStats;
use iyakki_core_fake::FakeCore;

/// A mixer with no output behind it (the split image's old answer, and a machine with no card).
struct Deaf(&'static str);
impl Mixer for Deaf {
    fn stats(&self) -> Option<MixerStats> {
        None
    }
    fn active_sources(&self) -> Vec<(String, u32)> {
        Vec::new()
    }
    fn play_wav(&self, _: SoundKind, _: &str, _: &[u8]) -> Result<Box<dyn Any + Send>, String> {
        Err(self.0.into())
    }
}

#[test]
fn a_tone_is_never_longer_than_one_second() {
    let wav = tone(440.0, 30.0);
    assert!(wav.len() <= 44 + 22_050 * 2, "{} bytes", wav.len());
    assert!(tone(440.0, 0.0).len() > 44, "never empty");
}

#[test]
fn a_press_plays_on_the_core_mixer_and_a_second_press_stops_it() {
    let core = FakeCore::new();
    let slot = TestSlot::new();
    let wav = tone(440.0, 0.6);
    assert_eq!(press_in(&slot, core.mixer_fake(), "Test tone", &wav, Duration::from_secs(5)).unwrap(), Pressed::Started);
    assert_eq!(core.mixer_fake().played(), vec![(SoundKind::Notification, "Test tone".to_string(), wav.len())]);
    assert_eq!(press_in(&slot, core.mixer_fake(), "Test tone", &wav, Duration::from_secs(5)).unwrap(), Pressed::Stopped);
    assert_eq!(core.mixer_fake().played().len(), 1, "stopping plays nothing");
    // once it has ended, the next press plays again
    let slot = TestSlot::new();
    press_in(&slot, core.mixer_fake(), "Test tone", &wav, Duration::ZERO).unwrap();
    assert_eq!(press_in(&slot, core.mixer_fake(), "Test tone", &wav, Duration::ZERO).unwrap(), Pressed::Started);
    assert_eq!(core.mixer_fake().played().len(), 3);
}

#[test]
fn a_core_with_no_output_says_so_plainly() {
    for said in ["this core cannot play sound", "sound is not served over the UI socket yet", "the sound mixer is off (Settings -> Sound)"] {
        let e = press_in(&TestSlot::new(), &Deaf(said), "x", &[0; 4], Duration::from_secs(1)).unwrap_err();
        assert_eq!(e, NO_OUTPUT, "{said}");
    }
    assert_eq!(plain_error("the card is busy"), "the card is busy", "other reasons stay as they are");
}

#[test]
fn no_screen_path_asks_the_ui_programs_own_players() {
    // the UI program has no speaker (NoPlayers): the test buttons must go through the core's mixer
    for (name, src) in [
        ("devpop.rs", include_str!("devpop.rs")),
        ("settings_voice.rs", include_str!("apps/settings_voice.rs")),
        ("settings_adapters/voice.rs", include_str!("apps/settings_adapters/voice.rs")),
    ] {
        assert!(!src.contains("players()"), "{name} still plays through the UI program's own players");
    }
}
