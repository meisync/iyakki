//! The part of `settings_apps_port.rs` that belongs to the `voice` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

service_ops! {
    /// What the Voice pages ask of the services: the voice settings as they are now, the speech engines' work, and the wake phrase.
    VoiceOps, RealVoiceOps {
        fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings;
        fn transcribe_samples(&self, pcm: &[i16]) -> Result<String, String>;
        fn synthesize_with_opts(&self, text: &str, opts: &iyakki_shared::voice::SpeakOpts) -> Result<Vec<u8>, String>;
        fn speech_aligner(&self) -> Option<iyakki_shared::voice::SpeechEngine>;
        fn wake_set_sensitivity(&self, sens: u8) -> Result<(), String>;
        fn wake_set_opt_in(&self, on: bool) -> Result<bool, String>;
        fn wake_no_model_text(&self) -> Option<String>;
        fn wake_stats_line(&self) -> String;
    }
}

/// Settings -> Voice and the wake phrase: the services behind them, the microphone and speaker permission, the wording fixer.
pub(crate) trait VoicePort: AgentPort + SecretsPort {
    /// The voice services (a page clones the handle into a worker when a call is slow).
    fn voice_ops(&self) -> std::sync::Arc<dyn VoiceOps>;
    /// The account may use the microphone and the speaker (set per person under Users).
    fn may_use_voice(&self) -> bool;
    /// The core, for the test sounds: the UI program has no speaker, the core's mixer plays them.
    fn core_arc(&self) -> std::sync::Arc<dyn iyakki_core_api::Core>;
    /// Switch the "correct my wording" step on or off (the dictation fixer of the agent).
    fn dict_fix_set(&self, on: bool) -> Result<(), String>;
}

impl VoicePort for AppCx {
    fn voice_ops(&self) -> std::sync::Arc<dyn VoiceOps> {
        std::sync::Arc::new(RealVoiceOps(self.services.clone()))
    }
    fn may_use_voice(&self) -> bool {
        self.session.policy.voice
    }
    fn core_arc(&self) -> std::sync::Arc<dyn iyakki_core_api::Core> {
        self.core.clone()
    }
    fn dict_fix_set(&self, on: bool) -> Result<(), String> {
        self.agent.dict_fix().set_enabled(&self.services, on)
    }
}
