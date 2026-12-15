//! Settings area `browser` on the UI SDK (lane S9 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the Browser page (`tab:browser`) as one
//! `SettingsPanel` ([`browser::BrowserPanel`]) over one port ([`ports::BrowserPort`]). The old screen's sixteen sub-pages share one structure (a title, switches,
//! choices, lists and buttons that open a form or ask first), so one generic panel draws them from the table in [`desc`]; the custom header rules are a second view of the
//! same panel. The crate touches no machine: the real port is the shell adapter's, [`ports::MemBrowser`] is the in-memory fake the tests and the browser preview
//! use. The registry calls [`panels`] with no arguments (frozen in wave 0), so it returns no panel: the shell adapter builds the panel with [`panels_with`].

use iyakki_settings_panel::SettingsPanel;

pub mod browser;
pub mod desc;
mod draw;
mod kit;
pub mod ports;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "browser";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Apps & AI";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["browser"];
/// The title of every page, `(page, title)`: what the host's list shows for a page that has no panel yet (KI-1055).
pub const TITLES: &[(&str, &str)] = &[("browser", "Browser")];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[("browser", browser::KEYWORDS)];

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The panels of this area over the in-memory fake (the browser preview and the tests).
pub fn preview_panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemBrowser::new(true)))
}

/// The panels of this area over this port (the shell adapter passes the real one), in the order of [`PAGES`].
pub fn panels_with(browser: Box<dyn ports::BrowserPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(browser::BrowserPanel::new(browser))]
}

#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod tests;
