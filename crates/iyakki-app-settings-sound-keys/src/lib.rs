//! Settings area `sound-keys` on the UI SDK (lane S10 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages Sound, System sounds and
//! Keyboard, each a [`SettingsPanel`] over its own small port ([`ports`]). The panels are built from the page kit ([`kit`]) and the SDK's form and
//! dialog widgets, and draw only with the theme and the tokens. The Display and Sound halves of the old `settings_hw.rs` read the shared `DevicesPane`
//! (not movable yet); what Sound needs from it is [`ports::SoundPort::info`] and what is not moved is listed at the top of [`ports`].
//!
//! [`panels`] gives the panels over the in-memory fakes (what the frozen registry and a browser preview use); [`panels_with`] takes the shell's real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod kit;
pub mod keyboard;
pub mod ports;
pub mod sound;
pub mod sounds;

pub use keyboard::KeyboardPanel;
pub use sound::SoundPanel;
pub use sounds::SystemSoundsPanel;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "sound-keys";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Display & sound";
/// The heading the Keyboard page sits under: the old screen lists it with Bluetooth under Devices.
pub const KEYBOARD_GROUP: &str = "Devices";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["sound", "systemsounds", "keyboard"];
/// The words each page is found by in the search: `(page, words)`, the old `Tab::keywords`.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("sound", "audio volume speaker mute loud quiet card output hdmi displayport usb headphones test sound"),
    ("systemsounds", "system sounds chime login logout sign out notification alert job done sound effects cue beep volume quiet preview"),
    ("keyboard", "keyboard fn function keys media keys volume brightness backlight apple macbook touch bar f1 f12 repeat rate delay layout iso option command swap key codes pointer mouse cursor sensitivity trackpad touchpad scroll scrolling wheel speed faster slower fast slow smooth momentum natural direction"),
];

/// The ports of the three pages, as the shell hands them over.
pub struct Ports {
    pub sound: Box<dyn ports::SoundPort>,
    pub system_sounds: Box<dyn ports::SystemSoundsPort>,
    pub keyboard: Box<dyn ports::KeyboardPort>,
}

impl Ports {
    /// In-memory ports (tests, the browser preview, the frozen registry).
    pub fn memory() -> Ports {
        Ports { sound: Box::new(ports::MemSound::new()), system_sounds: Box::new(ports::MemSystemSounds::new()), keyboard: Box::new(ports::MemKeyboard::new()) }
    }
}

/// The three panels over these ports, in the order of [`PAGES`].
pub fn panels_with(p: Ports) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(SoundPanel::new(p.sound)), Box::new(SystemSoundsPanel::new(p.system_sounds)), Box::new(KeyboardPanel::new(p.keyboard))]
}

/// The panels of this area over in-memory ports.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Ports::memory())
}

#[cfg(test)]
mod tests;
