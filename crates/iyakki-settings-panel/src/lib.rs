//! The Settings panel contract (wave 0 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, section 2.2). Each Settings page becomes a small
//! isolated panel in an area crate (`iyakki-app-settings-<area>`); the host (`iyakki-app-settings`) lists them, searches them, shows the chosen
//! one and answers deep links. A panel owns its state, takes everything from its own port, and names no other panel: to send the person to
//! another page it returns an [`Open`] request (`tab:<id>`) to the host.
//!
//! The trait is frozen after wave 0 (a change is a request to the merge owner). Nothing here reads the machine.

use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;

/// The app id the shell, the dock and the policy know the Settings host by (`iyakki_shared::sdkapps::IDS`).
pub const HOST_ID: &str = "settings";
/// The app the deep-link request goes to.
pub const REQUEST_APP: &str = "settings";

/// Who sees a panel: what the old screen built its `tabs` list from (policy and cloud mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    /// Only an administrator sees the page.
    pub admin_only: bool,
    /// Hidden when the machine runs as a cloud tenant (hardware pages).
    pub hidden_in_cloud: bool,
}

impl Gate {
    /// Everyone sees it, in the cloud too.
    pub const EVERYONE: Gate = Gate { admin_only: false, hidden_in_cloud: false };
    /// Only an administrator.
    pub const ADMIN: Gate = Gate { admin_only: true, hidden_in_cloud: false };
    /// A hardware page: everyone, but not in cloud mode.
    pub const HARDWARE: Gate = Gate { admin_only: false, hidden_in_cloud: true };

    /// Whether a person with this role, on a machine in this mode, sees the page.
    pub fn allows(&self, is_admin: bool, cloud_mode: bool) -> bool {
        (is_admin || !self.admin_only) && !(cloud_mode && self.hidden_in_cloud)
    }
}

/// A request a panel (or another app) sends to the host: show one page, or hand one item to the panel that owns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// `tab:<id>`: show the page with this id or alias.
    Tab(String),
    /// `<action>` or `<action>:<rest>` that is not a page name (`git:add`, `matrix:add`, `voice`, `modelhost:<x>`, `platform:<x>`, `share:<x>`):
    /// goes to the panel that lists the item in [`SettingsPanel::deep_links`].
    Item(String),
    /// Another app, not a page: the shell is asked to open the app `.0` with the item `.1` (DISKS from Storage, DOCTOR from the Overview). The
    /// host forwards it as it is and keeps the page on show.
    App(String, String),
}

impl Open {
    /// Read the text of an `open_item` call: `tab:<id>` is a page, anything else (not empty) is an item for a panel.
    pub fn parse(item: &str) -> Option<Open> {
        let item = item.trim();
        if item.is_empty() {
            return None;
        }
        match item.strip_prefix("tab:") {
            Some(id) if !id.trim().is_empty() => Some(Open::Tab(id.trim().to_string())),
            Some(_) => None,
            None => Some(Open::Item(item.to_string())),
        }
    }

    /// The request the shell carries: the app and the item text (the same pair `UiApp::take_request` returns).
    pub fn request(&self) -> (String, String) {
        let item = match self {
            Open::Tab(id) => format!("tab:{id}"),
            Open::Item(i) => i.clone(),
            Open::App(app, item) => return (app.clone(), item.clone()),
        };
        (REQUEST_APP.to_string(), item)
    }
}

/// One Settings page as a unit of the UI SDK.
pub trait SettingsPanel {
    /// The stable id of the page: also its deep-link name (`tab:<id>`).
    fn id(&self) -> &'static str;
    /// Other names a deep link may use (`events` for `appevents`).
    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }
    /// The heading of the page.
    fn title(&self) -> String;
    /// The area crate the panel lives in (`network`, `sound-keys`, ...), the same text as that crate's `AREA`.
    fn area(&self) -> &'static str;
    /// The heading of the left list the page sits under (one of the eight of the old screen).
    fn group(&self) -> &'static str;
    /// The words the search finds the page by (besides its title and area).
    fn keywords(&self) -> &'static str;
    /// Who sees the page.
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    /// The name of the one small port trait the panel takes everything from (for the reports and the registry test).
    fn port(&self) -> &'static str;
    /// A line the Overview shows for this page, or `None`. Read from the port, never from another panel's state.
    fn summary(&self) -> Option<String> {
        None
    }
    /// Items beyond the page name that this panel answers (`git:add`).
    fn deep_links(&self) -> &'static [&'static str] {
        &[]
    }
    /// A deep link arrived for this panel (an item of [`SettingsPanel::deep_links`]).
    fn open_item(&mut self, _item: &str) {}
    /// The panel wants the host to show another page (or hand an item to another panel): taken once after an event.
    fn take_open(&mut self) -> Option<Open> {
        None
    }
    /// Its chat tools: a read tool, and a change tool that asks (they keep the names they have today).
    fn tool_specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }
    /// Run one of the tools listed by [`SettingsPanel::tool_specs`] (F-SDK-2900). The Settings host collects the tools of the page on show into its own
    /// list and sends a call here (`tool` is the panel's own name, `args_json` the arguments as JSON text); the answer is a sentence. A panel keeps the
    /// rights, the approvals' words and the audit lines of its keys. The default has no tool: a panel that declares none needs no change.
    /// To remove: delete this method, the host's forward and the panels' arms; the core's own `settings_*` tools do not depend on it.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        Err(format!("this page has no tool {tool}"))
    }
    /// Whether this panel answers its [`SettingsPanel::tool_specs`] through [`SettingsPanel::run_tool`] (F-SDK-2900). The host offers the tools of the page
    /// on show only when this is true, so the assistant is never offered a tool that always refuses; a panel turns it on when its `run_tool` is written.
    /// Until the last panel has it, the core's own `settings_*` tools stay the way to reach the others. To remove: delete this method with `run_tool`.
    fn runs_tools(&self) -> bool {
        false
    }
    /// An event for the panel (a key, a tap). `Back` leaves the page (the host shows the list).
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow;
    /// Draw the whole panel into the canvas (the host gives it the page area).
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx);
}

pub mod cardcheck;
pub mod cards;
pub mod rows;
pub mod pick;
pub mod scrollcheck;
pub mod status;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod status_tests;

#[cfg(test)]
mod release_tests;
