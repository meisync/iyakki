//! VOICE in the shell: the older VOICE tile (crate `iyakki-tile-voice`) is deleted (F-SDK-7703); the VOICE app is the SDK one (`voice_sdk.rs` and the
//! adapters beside it). What is left here is the rig of a person's session (which microphone and which sound output the adapters use) and the
//! names the adapters share (`voice_types.rs`).

use std::sync::Arc;

pub use super::voice_types::*;

/// The rig of this person's session: the microphone is the browser's in a browser session, the machine's otherwise
/// (`iyakki_shared::browsersource::recorders_for`, the one place that decides).
pub fn rig_for_user(core: Arc<dyn iyakki_core_api::Core>, user: &str) -> Rig {
    Rig {
        recorders: if user.is_empty() {
            crate::recorders()
        } else {
            match iyakki_shared::browsersource::browser_session(user) {
                Some(m) => Arc::new(iyakki_shared::browsersource::BrowserRecorders { media: m }) as Arc<dyn iyakki_shared::voicedesk::Recorders>,
                None => crate::recorders(),
            }
        },
        sink: None,
        // the same check the cues make: is there an output to play on (the core's own output chain)
        output: Arc::new(move || core.cues().out().ready()),
    }
}

/// The rig of the system itself (no person: the machine's microphone).
pub fn rig_system(core: Arc<dyn iyakki_core_api::Core>) -> Rig {
    rig_for_user(core, "")
}

#[cfg(test)]
#[path = "voice_rig_tests.rs"]
mod tests;
