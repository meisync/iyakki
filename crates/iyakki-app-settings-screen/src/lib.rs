//! Settings area `screen` on the UI SDK (lane S10 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages Display, Displays, Screen saver
//! and Accessibility, each a [`SettingsPanel`] over its own small port ([`ports`]). The panels are built from the page kit ([`kit`]: sections of rows,
//! buttons, lines and a status line in one scroll area) and draw only with the theme and the tokens.
//!
//! [`panels`] gives the panels over the in-memory fakes (what the frozen registry and a browser preview use); [`panels_with`] takes the shell's real
//! ports. The old screen in `iyakki-apps` keeps showing these pages until the host is switched on.

use iyakki_settings_panel::SettingsPanel;

pub mod access;
pub mod display;
pub mod displays;
pub mod kit;
pub mod ports;
pub mod screensaver;

pub use access::AccessPanel;
pub use display::DisplayPanel;
pub use displays::DisplaysPanel;
pub use screensaver::ScreensaverPanel;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "screen";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Display & sound";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["display", "displays", "screensaver", "accessibility"];
/// The words each page is found by in the search: `(page, words)`, the old `Tab::keywords`.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("display", "screen monitor brightness resolution backlight output hdmi text size font bigger smaller larger readable"),
    ("displays", "displays monitors external second screen extend mirror arrangement resolution primary main identify layout panes memory screen features hdmi displayport edp"),
    ("screensaver", "screen saver screensaver screen off blank sleep idle timeout dim backlight logo animation oled burn-in lock power saving battery wake black display turn off monitor"),
    ("accessibility", "accessibility screen reader speak voice blind low vision high contrast text size bigger large pointer cursor focus ring motion animation sticky keys slow keys tremor mouse keyboard only"),
];

/// The ports of the four pages, as the shell hands them over.
pub struct Ports {
    pub display: Box<dyn ports::DisplayPort>,
    pub displays: Box<dyn ports::DisplaysPort>,
    pub screensaver: Box<dyn ports::ScreensaverPort>,
    pub access: Box<dyn ports::AccessPort>,
}

impl Ports {
    /// In-memory ports (tests, the browser preview, the frozen registry).
    pub fn memory() -> Ports {
        Ports { display: Box::new(ports::MemDisplay::new()), displays: Box::new(ports::MemDisplays::new()), screensaver: Box::new(ports::MemScreensaver::new()), access: Box::new(ports::MemAccess::new()) }
    }
}

/// The four panels over these ports, in the order of [`PAGES`].
pub fn panels_with(p: Ports) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(DisplayPanel::new(p.display)), Box::new(DisplaysPanel::new(p.displays)), Box::new(ScreensaverPanel::new(p.screensaver)), Box::new(AccessPanel::new(p.access))]
}

/// The panels of this area over in-memory ports.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Ports::memory())
}

#[cfg(test)]
mod tests;
