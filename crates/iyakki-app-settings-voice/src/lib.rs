//! Settings area `voice` on the UI SDK (lane S8 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): four panels, each a `SettingsPanel` over its own port in
//! [`ports`]: Voice ([`voice::VoicePanel`], `tab:voice`, item `voice`), Wake phrase ([`voicewake::WakePanel`], `tab:voicewake`), Gemini voice
//! ([`geminivoice::GeminiVoicePanel`], `tab:geminivoice`) and Alexa ([`alexa::AlexaPanel`], `tab:alexa`). The crate touches no machine: the real ports are the
//! shell adapter's, [`ports::MemVoice`] and its siblings are the in-memory fakes the tests and the browser preview use.
//!
//! The wake phrase, the Gemini live voice and Alexa are EXPERIMENTAL or optional, off by default and labelled so everywhere. Sending sound to Google or Amazon
//! needs the person's own yes on a consent card: no call of a port gives it for them, and the assistant can never give it. An API key is typed only in the SDK's
//! masked form field and travels only as a [`ports::Secret`] (stars in `Debug`, overwritten when dropped). The microphone and the speaker are touched only by a
//! test the person starts, a job the port runs and the page reads on every beat. The SDK has no select widget: a choice among many is a list in a chooser
//! ([`page::Modals::pick`]).
//!
//! [`panels`] returns the four panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod alexa;
mod draw;
pub mod geminivoice;
pub mod page;
pub mod ports;
pub mod voice;
pub mod voicewake;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "voice";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Apps & AI";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["voice", "voicewake", "geminivoice", "alexa"];
/// The title of each page, `(page, title)`: what the host's list shows (KI-1055). The host reads this next to [`PAGES`].
pub const TITLES: &[(&str, &str)] = &[("voice", "Voice"), ("voicewake", "Wake phrase (experimental)"), ("geminivoice", "Gemini voice (experimental)"), ("alexa", "Alexa (Amazon)")];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[("voice", voice::KEYWORDS), ("voicewake", voicewake::KEYWORDS), ("geminivoice", geminivoice::KEYWORDS), ("alexa", alexa::KEYWORDS)];

/// The ports of the four pages (the shell adapter fills them with the real ones).
pub struct Ports {
    pub voice: Box<dyn ports::VoicePort>,
    pub wake: Box<dyn ports::WakePort>,
    pub geminivoice: Box<dyn ports::GeminiVoicePort>,
    pub alexa: Box<dyn ports::AlexaPort>,
}

impl Ports {
    /// The in-memory fakes, for an administrator or not.
    pub fn fakes(admin: bool) -> Ports {
        Ports { voice: Box::new(ports::MemVoice::new(admin)), wake: Box::new(ports::MemWake::new(admin)), geminivoice: Box::new(ports::MemGeminiVoice::new(admin)), alexa: Box::new(ports::MemAlexa::new(admin)) }
    }
}

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Ports::fakes(true))
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
pub fn panels_with(p: Ports) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(voice::panel(p.voice)), Box::new(voicewake::panel(p.wake)), Box::new(geminivoice::panel(p.geminivoice)), Box::new(alexa::panel(p.alexa))]
}

#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod voice_tests;
