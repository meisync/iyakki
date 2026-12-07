//! Settings area `cluster` on the UI SDK (lane S3 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages Clusters (the dev cluster page, `tab:devcluster`,
//! alias `clusters`) and Fleet (`tab:fleet`, aliases `pair` and `pairgroup`) as `SettingsPanel`s, each over its own port in [`ports`]. The crate touches no
//! machine: the real ports are the shell adapter's, [`ports::MemDevCluster`] and [`ports::MemFleet`] are the in-memory fakes the tests and the browser
//! preview use. The old threads and channels are the real ports' workers: a panel starts a job with a call and reads its answer on every heartbeat.
//!
//! The registry calls [`panels`] with no arguments (frozen in wave 0), so it still returns no panel: the old screen in `iyakki-apps` shows these two pages
//! until the host is given real ports. The shell adapter builds the panels with [`panels_with`].

use iyakki_settings_panel::SettingsPanel;

pub mod devcluster;
mod draw;
mod cards;
pub mod fleet;
pub mod registry;
pub mod platform;
mod kit;
pub mod ports;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "cluster";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Developer";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["devcluster", "fleet", "registry", "platform"];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[("devcluster", devcluster::KEYWORDS), ("fleet", fleet::KEYWORDS), ("registry", registry::KEYWORDS), ("platform", platform::KEYWORDS)];

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The panels of this area over the in-memory fakes (the browser preview and the tests), in the order of [`PAGES`].
pub fn preview_panels() -> Vec<Box<dyn SettingsPanel>> {
    let mut v = panels_with(Box::new(ports::MemDevCluster::new()), Box::new(ports::MemFleet::new()));
    v.push(Box::new(registry::RegistryPanel::new(Box::new(ports::MemRegistry::new()))));
    v.push(Box::new(platform::PlatformPanel::new(Box::new(ports::MemPlatform::new()))));
    v
}

/// The cluster registry page over this port (F-SDK-3701 first slice). the shell adapter (F-SDK-9200) now lists it after the others; `panels_with` itself stays without it so
/// the fakes of the tests keep their order.
pub fn registry_panel(port: Box<dyn ports::RegistryPort>) -> Box<dyn SettingsPanel> {
    Box::new(registry::RegistryPanel::new(port))
}

/// The Platform services page over this port (F-SDK-3701): the shell adapter lists it after the registry page, over the core's platform facet.
pub fn platform_panel(port: Box<dyn ports::PlatformPort>) -> Box<dyn SettingsPanel> {
    Box::new(platform::PlatformPanel::new(port))
}

/// The panels of this area over these ports (the shell adapter passes the real ones), in the order of [`PAGES`].
pub fn panels_with(devcluster: Box<dyn ports::DevClusterPort>, fleet: Box<dyn ports::FleetPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(devcluster::DevClusterPanel::new(devcluster)), Box::new(fleet::FleetPanel::new(fleet))]
}

#[cfg(test)]
mod devcluster_cards_tests;
#[cfg(test)]
mod devcluster_tests;
// F-SDK-2900: the dev cluster page's tools through `run_tool` (its own file so the page's tests stay as they were).
#[cfg(test)]
mod devcluster_tools_tests;
#[cfg(test)]
mod fleet_cards_tests;
#[cfg(test)]
mod fleet_tests;
#[cfg(test)]
mod walk_tests;
// F-SDK-2900: the fleet page's tools through `run_tool` (its own file, as the devcluster tools).
#[cfg(test)]
mod fleet_tools_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod platform_cards_tests;
#[cfg(test)]
mod platform_tests;
#[cfg(test)]
mod registry_cards_tests;
#[cfg(test)]
mod registry_tests;
#[cfg(test)]
mod tests;
