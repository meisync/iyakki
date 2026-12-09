//! Settings area `system` on the UI SDK (lane S7 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): eleven panels (the Host name page, [`hostname::HostNamePanel`], `tab:hostname`, administrators, renames the computer behind a card in words; the Check-ups page, [`checkups::CheckupsPanel`], `tab:checkups`, lists the last DOCTOR run of each computer and the widget evidence run), each a `SettingsPanel` over its own port in
//! [`ports`]: Time ([`time::TimePanel`], `tab:time`), Battery ([`battery::BatteryPanel`], `tab:battery`), Power ([`power::PowerPanel`], `tab:power`), This computer
//! ([`computer::ComputerPanel`], `tab:computer`, aliases `thiscomputer`, `computers`), Startup ([`startup::StartupPanel`], `tab:startup`, administrators), Last
//! session log ([`crashlog::CrashPanel`], `tab:sessionlog`, alias `crashlog`, administrators), Memory ([`memory::MemoryPanel`], `tab:memory`, administrators) and
//! Radio ([`radio::RadioPanel`], `tab:radio`, the station choices), and the Overview first. The crate touches no machine: the real ports are the shell adapter's, the `Mem*` types of
//! [`ports`] are the in-memory fakes the tests and the browser preview use. Work that takes time (asking a time server, applying the memory setup) is started with
//! one port call and read with a polled call on the heartbeat: no thread, no sleep.
//!
//! The Overview ([`overview::OverviewPanel`], `tab:overview`) is the ninth panel: what needs attention (firewall, models, clock, Bluetooth firmware, updates,
//! storage) is the answer of its [`ports::OverviewPort`], which the shell adapter builds from the other pages' own machine state, so the panel holds no other
//! page's state and the frozen panel contract needs no new method. A line's Fix it button hands the host an `Open::Tab`, the support bundle an `Open::App`. The
//! deep link `aihw` named in wave 0 is not a page of the old screen (the AI hardware lines are part of the Models and Cloud mode pages), so it is not
//! declared here.
//!
//! [`panels`] returns the panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod battery;
pub mod checkups;
pub mod computer;
pub mod crashlog;
mod draw;
pub mod hostname;
mod hostport;
mod secport;
pub mod security;
pub mod memory;
pub mod overview;
mod page;
pub mod ports;
// the conformance contract of one port: run against its in-memory fake here and the real port in iyakki-apps (owner plan "test to beta", lever 2)
#[cfg(any(test, feature = "conformance"))]
pub mod conformance;
pub mod power;
pub mod radio;
pub mod startup;
pub mod time;

use ports::{BatteryPort, CheckupsPort, ComputerPort, CrashPort, HostNamePort, MemoryPort, OverviewPort, PowerPort, RadioPort, StartupPort, TimePort};

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "system";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "System";
/// The pages of this area, by their deep-link name (`tab:<name>`). `overview` is the start page.
pub const PAGES: &[&str] = &["overview", "time", "battery", "power", "computer", "startup", "sessionlog", "memory", "radio", "checkups", "hostname", "security"];
/// The title of each page as the old screen named it (the host's list shows it for a page without a panel too).
pub const TITLES: &[(&str, &str)] = &[("overview", "Overview"), ("time", "Time"), ("battery", "Battery"), ("power", "Power"), ("computer", "This computer"), ("startup", "Startup"), ("sessionlog", "Last session log"), ("memory", "Memory"), ("radio", "Radio"), ("checkups", "Check-ups"), ("hostname", "Host name"), ("security", "Security")];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[
    ("overview", overview::KEYWORDS),
    ("time", time::KEYWORDS),
    ("battery", battery::KEYWORDS),
    ("power", power::KEYWORDS),
    ("computer", computer::KEYWORDS),
    ("startup", startup::KEYWORDS),
    ("sessionlog", crashlog::KEYWORDS),
    ("memory", memory::KEYWORDS),
    ("radio", radio::KEYWORDS),
    ("checkups", checkups::KEYWORDS),
    ("hostname", hostname::KEYWORDS),
    ("security", security::KEYWORDS),
];

/// The Security page (F-PQ-03) over a port: the shell adapter adds it after [`panels_with`]; [`panels`] has it over the fake.
pub fn security_panel(port: Box<dyn ports::SecurityPort>) -> Box<dyn SettingsPanel> {
    Box::new(security::SecurityPanel::new(port))
}

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    let mut v = panels_with(Box::new(ports::MemTime::new(true)), Box::new(ports::MemBattery::new(true)), Box::new(ports::MemPower::new(true)), Box::new(ports::MemComputer::new(true)), Box::new(ports::MemStartup::new(true)), Box::new(ports::MemCrash::new(true)), Box::new(ports::MemMemory::new(true)), Box::new(ports::MemRadio::new(true)), Box::new(ports::MemOverview::new(true)), Box::new(ports::MemCheckups::new()), Box::new(ports::MemHostName::new(true)));
    v.push(security_panel(Box::new(ports::MemSecurity::new(true))));
    v
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
#[allow(clippy::too_many_arguments)]
pub fn panels_with(time: Box<dyn TimePort>, battery: Box<dyn BatteryPort>, power: Box<dyn PowerPort>, computer: Box<dyn ComputerPort>, startup: Box<dyn StartupPort>, crash: Box<dyn CrashPort>, memory: Box<dyn MemoryPort>, radio: Box<dyn RadioPort>, overview: Box<dyn OverviewPort>, checkups: Box<dyn CheckupsPort>, hostname: Box<dyn HostNamePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![
        Box::new(overview::OverviewPanel::new(overview)),
        Box::new(time::TimePanel::new(time)),
        Box::new(battery::BatteryPanel::new(battery)),
        Box::new(power::PowerPanel::new(power)),
        Box::new(computer::ComputerPanel::new(computer)),
        Box::new(startup::StartupPanel::new(startup)),
        Box::new(crashlog::CrashPanel::new(crash)),
        Box::new(memory::MemoryPanel::new(memory)),
        Box::new(radio::RadioPanel::new(radio)),
        Box::new(checkups::CheckupsPanel::new(checkups)),
        Box::new(hostname::HostNamePanel::new(hostname)),
    ]
}

#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod power_rows_tests;
#[cfg(test)]
mod battery_rows_tests;
#[cfg(test)]
mod memory_rows_tests;
#[cfg(test)]
mod overview_cards_tests;
#[cfg(test)]
mod computer_rows_tests;
#[cfg(test)]
mod hostname_crash_rows_tests;
#[cfg(test)]
mod radio_rows_tests;
#[cfg(test)]
mod startup_cards_tests;
#[cfg(test)]
mod time_rows_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
#[cfg(test)]
mod hostname_tests;
#[cfg(test)]
mod security_tests;
