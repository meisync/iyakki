//! The roots of the facets of the `Core` handle that SDK apps and some pages use (F-SDK-723, F-SPLIT-03, D-SPLIT-10-FACETS): one accessor of
//! `ServicesHandle` per facet hands out the served object, and [`UiFacets`] is what the UI program asks for at its start and gives its `Core` handle.
//!
//! Served: `ui_socket` (read only; the switch is refused in words, D-SPLIT-FACET-UISOCKET), `app_data`, `desktop`, `monitors`, `files`, `home_files`, `port_files`, `app_actions`, `app_events`, `app_tools`, `host`, `cloud`, `braille`, `media`, `browser`, `startup` (their own
//! files `served_ui_*.rs`), `audio_route_at` (the core's own route; the roots a page names are not read) and `terminal`
//! (`served_person`, `core_terminal`). [`QUIET`] names every other method of the `Core` trait and says why it stays the quiet default of the
//! program; `tests/served_facets.rs` holds a golden list so that a new method of `Core` is either served or named there.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::served::ServedParts;
use crate::{ser, Registry, RemoteServicesHandle, ServicesRoot};

/// The accessors of this module (the core's end; `served_person::serve_person` falls through to here).
pub(crate) fn serve_ui_roots(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    let core = || ServedParts::need(&root.parts.core, "core handle");
    let audit = || root.audit.clone();
    Some(match method {
        "core_app_data" => core().and_then(|c| ser(&reg.add(crate::served_ui_state::serve_core_app_data(c, audit())))),
        "core_desktop" => core().and_then(|c| ser(&reg.add(crate::served_ui_state::serve_core_desktop(c, audit())))),
        "core_monitors" => core().and_then(|c| ser(&reg.add(crate::served_ui_state::serve_core_monitors(c, audit())))),
        "core_files" => core().and_then(|c| ser(&reg.add(crate::served_ui_files::serve_core_files(c, audit())))),
        "core_home_files" => core().and_then(|c| ser(&reg.add(crate::served_ui_files::serve_core_home_files(c)))),
        "core_port_files" => core().and_then(|c| ser(&reg.add(crate::served_ui_files::serve_core_port_files(c, audit())))),
        "core_host_files" => core().and_then(|c| ser(&reg.add(crate::served_ui_files::serve_core_host_files(c, audit())))),
        "core_pq_security" => core().and_then(|c| ser(&reg.add(crate::served_ui_pq::serve_core_pq_security(c)))),
        "core_open_address" => core().and_then(|c| ser(&reg.add(crate::served_ui_events::serve_core_open_address(c)))),
        "core_app_actions" => core().and_then(|c| ser(&reg.add(crate::served_ui_events::serve_core_app_actions(c, audit())))),
        "core_host" => core().and_then(|c| ser(&reg.add(crate::served_ui_host::serve_core_host(c, audit())))),
        "core_cloud" => core().and_then(|c| ser(&reg.add(crate::served_ui_host::serve_core_cloud(c)))),
        "core_braille" => core().and_then(|c| ser(&reg.add(crate::served_ui_host::serve_core_braille(c, audit())))),
        "core_media" => core().and_then(|c| ser(&reg.add(crate::served_ui_session::serve_core_media(c, audit())))),
        "core_browser" => core().and_then(|c| ser(&reg.add(crate::served_ui_session::serve_core_browser(c, audit())))),
        "core_ui_socket" => core().and_then(|c| ser(&reg.add(crate::served_ui_socket::serve_core_ui_socket(c, audit())))),
        "core_startup" => core().and_then(|c| ser(&reg.add(crate::served_ui_startup::serve_core_startup(c)))),
        "core_app_tools" => core().and_then(|c| ser(&reg.add(crate::served_ui_events::serve_core_app_tools(c, audit())))),
        "core_app_events" => core().and_then(|c| ser(&reg.add(crate::served_ui_events::serve_core_app_events(c, audit())))),
        _ => return None,
    })
}

pub use iyakki_ui_client::socketcore::UiFacets;

impl RemoteServicesHandle {
    fn root_id(&self, method: &str) -> Option<u64> {
        self.rpc().call::<u64>("ServicesHandle", 0, method, json!([])).ok()
    }

    /// Ask the core for every facet it serves (a core that serves one not at all leaves it `None`).
    pub fn ui_facets(&self) -> UiFacets {
        let rpc = self.rpc().clone();
        UiFacets {
            app_data: self.root_id("core_app_data").map(|o| crate::served_ui_state::remote_app_data(&rpc, o) as Arc<dyn iyakki_core_api::AppData>),
            desktop: self.root_id("core_desktop").map(|o| crate::served_ui_state::remote_desktop(&rpc, o) as Arc<dyn iyakki_core_api::Desktop>),
            monitors: self.root_id("core_monitors").map(|o| crate::served_ui_state::remote_monitors(&rpc, o) as Arc<dyn iyakki_core_api::Monitors>),
            files: self.root_id("core_files").map(|o| crate::served_ui_files::remote_files_facet(&rpc, o) as Arc<dyn iyakki_core_api::Files>),
            home_files: self.root_id("core_home_files").map(|o| crate::served_ui_files::remote_home_files(&rpc, o) as Arc<dyn iyakki_core_api::HomeFiles>),
            port_files: self.root_id("core_port_files").map(|o| crate::served_ui_files::remote_port_files(&rpc, o) as Arc<dyn iyakki_core_api::PortFiles>),
            host_files: self.root_id("core_host_files").map(|o| crate::served_ui_files::remote_host_files(&rpc, o) as Arc<dyn iyakki_core_api::HostFilesCore>),
            pq_security: self.root_id("core_pq_security").map(|o| crate::served_ui_pq::remote_pq_security(&rpc, o) as Arc<dyn iyakki_core_api::pqsec::PqSecurity>),
            open_address: self.root_id("core_open_address").map(|o| crate::served_ui_events::remote_open_address(&rpc, o) as Arc<dyn iyakki_core_api::openaddr::OpenAddress>),
            app_actions: self.root_id("core_app_actions").map(|o| crate::served_ui_events::remote_app_actions(&rpc, o) as Arc<dyn iyakki_core_api::appactions::AppActions>),
            app_events: self.root_id("core_app_events").map(|o| crate::served_ui_events::remote_app_events(&rpc, o) as Arc<dyn iyakki_core_api::appevents::AppEvents>),
            app_tools: self.root_id("core_app_tools").map(|o| crate::served_ui_events::remote_app_tools(&rpc, o) as Arc<dyn iyakki_core_api::apptools::AppTools>),
            host: self.root_id("core_host").map(|o| crate::served_ui_host::remote_host_facts(&rpc, o) as Arc<dyn iyakki_core_api::HostFacts>),
            cloud: self.root_id("core_cloud").map(|o| crate::served_ui_host::remote_cloud(&rpc, o) as Arc<dyn iyakki_core_api::CloudModes>),
            braille: self.root_id("core_braille").map(|o| crate::served_ui_host::remote_braille(&rpc, o) as Arc<dyn iyakki_core_api::BrailleLink>),
            media: self.root_id("core_media").map(|o| crate::served_ui_session::remote_media(&rpc, o) as Arc<dyn iyakki_core_api::Media>),
            browser: self.root_id("core_browser").map(|o| crate::served_ui_session::remote_browser(&rpc, o) as Arc<dyn iyakki_core_api::BrowserSessions>),
            ui_socket: self.root_id("core_ui_socket").map(|o| crate::served_ui_socket::remote_ui_socket(&rpc, o) as Arc<dyn iyakki_core_api::UiSocket>),
            startup: Some(crate::served_ui_startup::LazyStartup::new(&rpc) as Arc<dyn iyakki_core_api::StartupFacts>),
            terminal: self.root_id("core_terminal").map(|o| self_terminal(&rpc, o)),
        }
    }
}

fn self_terminal(rpc: &crate::Rpc, obj: u64) -> Arc<dyn iyakki_core_api::Terminal> {
    crate::remote_core_terminal(rpc, obj)
}

/// Every method of the `Core` trait that the program's handle (`SocketCore`) answers from the core over the socket.
pub const SERVED: &[&str] = &[
    "app_actions", "app_data", "app_events", "app_status", "app_tools", "assistant", "audio_route",
    "open_address", "pq_security", "audio_route_at", "braille", "browser", "cameras", "cloud", "cues", "desktop", "file_scope", "files", "flows_view", "home_files", "host", "host_files", "media", "mixer", "monitors", "port_files", "session_resume", "settings_view", "sound", "startup", "stereo", "terminal", "ui_socket", "vault_view",
];

/// Every other method of the `Core` trait: it stays the quiet default of the program, with the reason. (`tests/served_facets.rs` compares both
/// lists with the trait's own method list and with the methods `SocketCore` overrides, so a new method is either served or named here.)
pub const QUIET: &[(&str, &str)] = &[
    ("phone", "the phone facet (messages and calls over a paired phone, F-NET-40) is answered by the core's own chat tools and flows only; a wire door for a program's Phone pane is the next step (lane phoneui), until then the program's handle keeps the quiet default that says the phone is not available"),
    ("workspaces", "the background workspaces (F-IDE-162) are reached through the core's chat tools (workspace_list, workspace_pause, workspace_stop); a wire door for the AI IDE's workspace list is the UI slice that comes after the core part, until then the program's handle keeps the quiet default that says there are no background workspaces"),
];

#[cfg(test)]
#[path = "served_ui_tests.rs"]
mod tests;
