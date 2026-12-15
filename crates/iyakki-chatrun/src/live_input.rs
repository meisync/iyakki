//! The live input layer of a program that draws the screen (key repeat, touchpad, pointer speed, scrolling, the input profile), reached from the
//! assistant's keyboard and pointer tools. The run engine lives below the apps and cannot name the input layer; a program that has one (the shell
//! as a thread, a dev build) installs it once ([`install`]). The core without the shell has none: a change by chat is then written to the kernel
//! and the settings, and the program that owns the screen applies it from there.

use std::sync::OnceLock;

use iyakki_shared::keyboard::KeyboardSettings;

/// What a program with an input layer gives the engine.
pub struct LiveInput {
    /// Put the saved keyboard choices to work in this program's input state (repeat, tap, scrolling, profile, pointer speed).
    pub keyboard: fn(&KeyboardSettings),
    /// The pointer speeds in percent for a mouse and a touchpad.
    pub pointer_speed: fn(u32, u32),
}

static LIVE: OnceLock<LiveInput> = OnceLock::new();

/// Install the input layer of this program. Only the first call takes effect; returns whether it did.
pub fn install(l: LiveInput) -> bool {
    LIVE.set(l).is_ok()
}

/// Whether this program has an input layer installed (a status for the doctor and the tests).
pub fn installed() -> bool {
    LIVE.get().is_some()
}

/// The pointer speeds, when this program has an input layer.
pub fn request_pointer_speed(mouse_pct: u32, pad_pct: u32) {
    if let Some(l) = LIVE.get() {
        (l.pointer_speed)(mouse_pct, pad_pct);
    }
}

/// Put the saved keyboard choices to work: this program's input layer when there is one, then the kernel (the Apple keyboard driver). The Keyboard
/// page and the assistant's keyboard tools both end here, so a change made by chat is applied exactly as one made on the page.
pub fn apply_keyboard(host: &dyn iyakki_core_api::HostFacts, k: &KeyboardSettings) -> Result<(), String> {
    if let Some(l) = LIVE.get() {
        (l.keyboard)(k);
    }
    // the Apple drivers are written by the core itself, for an administrator, with an audit line (F-SDK-1820): the saved choices go as data, never a path
    let saved = serde_json::to_string(k).map_err(|e| e.to_string())?;
    host.apple_keyboard_apply(&saved).map(|_| ())
}
