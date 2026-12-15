//! Settings area `look` on the UI SDK (lane S10 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages Appearance, Home layout and Desktop
//! views, each a [`SettingsPanel`] over its own small port ([`ports`]). The panels are built from the page kit ([`kit`]) and the SDK's list, form and
//! dialog widgets, and draw only with the theme and the tokens. The theme and text-size cards of the old `settings_cards.rs` are the first rows of the
//! Display page in the `screen` area; the wheel, drag and key scrolling of the old `settings_pagescroll.rs` is the SDK's `ScrollArea` under every page.
//!
//! [`panels`] gives the panels over the in-memory fakes (what the frozen registry and a browser preview use); [`panels_with`] takes the shell's real ports.

use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::desktop::DeskError;

mod cards;
mod draw;
mod listcards;
pub mod appearance;
pub mod homelayout;
pub mod kit;
pub mod ports;
// the conformance contract of the Desktop widgets port: run against MemWidgets here and the real port in iyakki-apps (owner plan "test to beta", lever 2)
#[cfg(any(test, feature = "conformance"))]
pub mod conformance;
pub mod views;
pub mod widgets;

pub use appearance::AppearancePanel;
pub use homelayout::HomeLayoutPanel;
pub use views::ViewsPanel;
pub use widgets::WidgetsPanel;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "look";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Display & sound";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["appearance", "homelayout", "views", "widgets"];
/// The words each page is found by in the search: `(page, words)`, the old `Tab::keywords`.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("appearance", "appearance look looks theme wallpaper background icons icon style shape size glass 3d flat outline launcher layout grid list columns dock pinned apps favourites top bar clock battery network volume menu personalise customise customize experimental sdk version edit cli calendar radio runs runlog chat settings widgets doctor cameras linuxwin board remote scan devtools checkup system learn voice disks pdf mesh rag inbox tales k8s lab store flows git dash"),
    ("homelayout", "home screen layout tiles groups move group rename delete reset launcher chips web media work system custom app"),
    ("widgets", "desktop widgets widget board clock calendar today stock bar stocks quotes finnhub watch list key consent yes home screen optional off by default"),
    ("views", "desktop views virtual desktops workspaces switch jump previous next hot keys template work media monitoring lock password pin rename delete order browser style mac style control command page up down"),
];

/// What the SDK's desk port said, in words.
pub(crate) fn desk_text(e: DeskError) -> String {
    match e {
        DeskError::NotAllowed => "This account may not change that.".into(),
        DeskError::UnknownApp => "That app is not known.".into(),
        DeskError::Refused(s) => s,
        DeskError::Unavailable => "This screen cannot do that here.".into(),
    }
}

/// The ports of the three pages, as the shell hands them over.
pub struct Ports {
    pub appearance: Box<dyn ports::AppearancePort>,
    pub homelayout: Box<dyn ports::HomeLayoutPort>,
    pub views: Box<dyn ports::ViewsPort>,
    pub widgets: Box<dyn ports::WidgetsPort>,
}

impl Ports {
    /// In-memory ports (tests, the browser preview, the frozen registry).
    pub fn memory() -> Ports {
        Ports { appearance: Box::new(ports::MemAppearance::new()), homelayout: Box::new(ports::MemHomeLayout::new()), views: Box::new(ports::MemViews::new()), widgets: Box::new(ports::MemWidgets::new()) }
    }
}

/// The three panels over these ports, in the order of [`PAGES`].
pub fn panels_with(p: Ports) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(AppearancePanel::new(p.appearance)), Box::new(HomeLayoutPanel::new(p.homelayout)), Box::new(ViewsPanel::new(p.views)), Box::new(WidgetsPanel::new(p.widgets))]
}

/// The panels of this area over in-memory ports.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Ports::memory())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod material_tests;
