//! Settings area `agents` on the UI SDK (lane S9 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): five pages, each a `SettingsPanel` over its own port in
//! [`ports`]: Agents ([`agents::AgentsPanel`], `tab:agents`, administrators), Assistant ([`assistant::AssistantPanel`], `tab:assistant`, aliases `history`,
//! `forget`, `stall`), Host access ([`hostaccess::HostAccessPanel`], `tab:hostaccess`), Apps access ([`appaccess::AppAccessPanel`], `tab:appaccess`, alias
//! `permissions`, administrators) and App events ([`appevents::AppEventsPanel`], `tab:appevents`, alias `events`). The crate touches no machine: the real ports
//! are the shell adapter's, [`ports::MemAgents`] and the other `Mem*` types are the in-memory fakes the tests and the browser preview use. The slow test of an
//! agent is started with one port call and read with a polled call on every heartbeat.
//!
//! The registry calls [`panels`] with no arguments (frozen in wave 0), so it returns no panel: the shell adapter builds the panels with [`panels_with`] over the
//! real ports, so a page never shows the fake data.

use iyakki_settings_panel::SettingsPanel;

pub mod agents;
pub mod appaccess;
pub mod appevents;
pub mod camprivacy;
pub mod camwebrtc;
mod detail;
mod draw;
pub mod tiles;
pub mod assistant;
pub mod hostaccess;
mod kit;
pub mod ports;
pub mod managedialog;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "agents";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Apps & AI";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["agents", "assistant", "hostaccess", "appaccess", "appevents", "cameraprivacy", "cameras"];
/// The title of every page, `(page, title)`: what the host's list shows for a page that has no panel yet (KI-1055).
pub const TITLES: &[(&str, &str)] = &[("agents", "Agents"), ("assistant", "Assistant"), ("hostaccess", "Host access"), ("appaccess", "Apps access"), ("appevents", "App events"), ("cameraprivacy", "Camera privacy"), ("cameras", "Cameras")];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[("agents", agents::KEYWORDS), ("assistant", assistant::KEYWORDS), ("hostaccess", hostaccess::KEYWORDS), ("appaccess", appaccess::KEYWORDS), ("appevents", appevents::KEYWORDS), ("cameraprivacy", camprivacy::KEYWORDS), ("cameras", camwebrtc::KEYWORDS)];

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The panels of this area over the in-memory fakes (the browser preview and the tests), in the order of [`PAGES`].
pub fn preview_panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemAgents::new(true)), Box::new(ports::MemAssistant::new(true)), Box::new(ports::MemHost::new(true)), Box::new(ports::MemAppAccess::new(true)), Box::new(ports::MemAppEvents::new())).into_iter().chain([camera_privacy_panel(Box::new(ports::MemCamPrivacy::new())), camera_webrtc_panel(Box::new(ports::MemCamWebrtc::new()))]).collect()
}

/// The Camera privacy page over this port (D-CAM-CONSENT-ALL-1212), listed after the five pages of [`panels_with`] (the shell adapter passes the real port).
/// D-CAM-WEBRTC-1216: the Cameras page (the camera for the Browser's calls, the share-as-live-stream switch per camera).
pub fn camera_webrtc_panel(port: Box<dyn ports::CamWebrtcPort>) -> Box<dyn SettingsPanel> {
    Box::new(camwebrtc::CamWebrtcPanel::new(port))
}

pub fn camera_privacy_panel(port: Box<dyn ports::CamPrivacyPort>) -> Box<dyn SettingsPanel> {
    Box::new(camprivacy::CamPrivacyPanel::new(port))
}

/// The panels of this area over these ports (the shell adapter passes the real ones), in the order of [`PAGES`].
pub fn panels_with(agents: Box<dyn ports::AgentsPort>, assistant: Box<dyn ports::AssistantPort>, host: Box<dyn ports::HostAccessPort>, appaccess: Box<dyn ports::AppAccessPort>, appevents: Box<dyn ports::AppEventsPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(agents::AgentsPanel::new(agents)), Box::new(assistant::AssistantPanel::new(assistant)), Box::new(hostaccess::HostAccessPanel::new(host)), Box::new(appaccess::AppAccessPanel::new(appaccess)), Box::new(appevents::AppEventsPanel::new(appevents))]
}

#[cfg(test)]
mod camprivacy_tests;
#[cfg(test)]
mod camwebrtc_tests;
#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod tiles_tests;
#[cfg(test)]
mod managedialog_tests;
#[cfg(test)]
mod tilemodel_tests;
#[cfg(test)]
mod hostcopy_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod other_tests;
// F-SDK-2900: the read tools of this area run in their panels
#[cfg(test)]
mod run_tool_tests;
#[cfg(test)]
mod tests;
