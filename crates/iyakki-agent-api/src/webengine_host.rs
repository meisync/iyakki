//! The full web engine as the core owns it (KI-1095, `docs/development/WEB-ENGINE-SERVED-PLAN.md`): the data calls the Browser tile asks before it
//! shows a page (is an engine offered, may this account open this address, which sites start in it) and the start of one engine session. The
//! core's implementation is `iyakki_agent::webengine_host::RealWebEngine`; the UI program has it over the socket (`iyakki_ui_rpc::served_webengine`).
//! A session is an [`iyakki_webview::View`]: the same surface the tile always drew from, whether this process or the core runs the helper.

use iyakki_sec::policy::Policy;
use iyakki_webview::View;

/// What a tab says when it opens an engine session: only what the tab knows. It carries no path, no program, no environment and no person: the
/// core picks the helper, the profile folder, the environment, the user-agent suffix and the account's hosts itself, and the person is the
/// one signed in on the connection.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EngineSpec {
    /// The page area in pixels.
    pub size: (u32, u32),
    /// The UI scale of the tile (1.0 normal).
    pub scale: f32,
    /// The zoom of this site (1.0 normal).
    pub zoom: f32,
    /// The host the tab opens (the per-site graphics switch is read for it).
    pub host: String,
    /// The id of the site app when the tab is a site app (its own profile folder).
    pub site: Option<String>,
    /// `IYAKKI_WEBVIEW_*` values of the person's Speed and memory choice; the core keeps only the names it knows.
    pub tuning: Vec<(String, String)>,
    /// BCP 47 language tag, empty for the engine's default.
    pub locale: String,
    /// The content filter's environment of a tab that runs the engine itself (the old, non-split path: the tab wrote the filter file into the
    /// profile folder). The core never takes it from a program: a served session drops it (row F-SDK-1410).
    #[serde(default)]
    pub filter_env: Vec<(String, String)>,
    /// The content filter (ad blocking) rule list as data, in the engine's rule format (a JSON array): the core writes it into the person's own profile
    /// folder and sets the helper's filter variables itself (F-SDK-1410). `None` means no filter is wanted. The core refuses a list over
    /// [`MAX_FILTER_JSON`] bytes or one that is not a JSON array, in words.
    #[serde(default)]
    pub filter_json: Option<String>,
    /// What the page is for. The core decides the hosts the page may reach from this and from the account (F-SDK-1413).
    #[serde(default)]
    pub purpose: Purpose,
}

/// What a served engine page is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Purpose {
    /// A page the person opened in the Browser tile: the hosts of the account.
    #[default]
    Browser,
    /// The video page of the MEDIA tile: this machine only (the loopback address the tile serves the file on).
    Media,
    /// The chat assistant's own browser: the hosts of the account, never shown beside the person's tabs.
    Agent,
}

impl Purpose {
    pub fn word(self) -> &'static str {
        match self {
            Purpose::Browser => "browser",
            Purpose::Media => "media",
            Purpose::Agent => "agent",
        }
    }
}

/// The largest rule list a spec may hand over.
pub const MAX_FILTER_JSON: usize = 16 * 1024 * 1024;

/// What the safe graphics fall back did, in words: the status line, the toast and the audit line (any of them may be absent).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicsFallback {
    pub status: Option<String>,
    pub toast: Option<String>,
    pub audit: Option<String>,
}

/// What the read-only chat tool `web_engine_status` says: never a page, an address or a script.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EngineStatus {
    pub offered: bool,
    /// Why no engine is offered (the platform sentence), when it is not.
    pub why_not: Option<String>,
    /// Pages the asking person has open in the full engine now.
    pub pages: usize,
    /// The engine's name and version as the helper said them at its last start (None until a page was opened since this core started).
    pub engine: Option<(String, String)>,
}

impl EngineSpec {
    pub fn new(size: (u32, u32), host: &str) -> EngineSpec {
        EngineSpec { size, scale: 1.0, zoom: 1.0, host: host.into(), site: None, tuning: Vec::new(), locale: String::new(), filter_env: Vec::new(), filter_json: None, purpose: Purpose::Browser }
    }
}

/// The most tuning values a spec may carry and the longest one.
pub const MAX_TUNING: usize = 8;
pub const MAX_TUNING_VALUE: usize = 64;

/// The names of the values a tab may tune (`IYAKKI_WEBVIEW_MEM_MB`, `IYAKKI_WEBVIEW_CACHE_MODEL`): only these reach the helper's environment.
pub const TUNING_NAMES: &[&str] = &["IYAKKI_WEBVIEW_MEM_MB", "IYAKKI_WEBVIEW_CACHE_MODEL"];

/// The core's web engine: what the tile asks and the start of a session. Every default answers in words that this core has none.
pub trait WebEngineHost: Send + Sync {
    /// Is a full engine offered on this system (installed, usable)?
    fn offered(&self) -> bool {
        false
    }
    /// Why the engine is not offered here (None: nothing to say).
    fn platform_note(&self) -> Option<String> {
        None
    }
    /// May this account open this address in the engine? The normalised address, or the sentence why not.
    fn allowed(&self, _policy: &Policy, _url: &str) -> Result<String, String> {
        Err(crate::UNAVAILABLE_S6B.into())
    }
    /// Does this site start in the engine without trying the reader first?
    fn full_by_default(&self, _host: &str) -> bool {
        false
    }
    /// What the tile says above a page the reader cannot run when no engine is offered.
    fn missing_engine_banner(&self, _host: &str, _reader_gave_up: bool, _offered: bool) -> Option<(String, String)> {
        None
    }
    /// Start one engine session for `user` (the account signed in), with `allow_hosts` of that account, in the folders of `data`. The helper is the core's to choose and run.
    fn start(&self, _data: &std::path::Path, _user: &str, _spec: &EngineSpec, _allow_hosts: Vec<String>) -> Result<Box<dyn View>, String> {
        Err(crate::UNAVAILABLE_S6B.into())
    }
    /// The helper died at its start on the graphics card: remember the card for software drawing and say so in words (F-SDK-1412). Err says why
    /// nothing was changed (the person chose Hardware, the card is already remembered, no card is known).
    fn fall_back_to_software(&self, _data: &std::path::Path, _user: &str, _reason: &str) -> Result<Vec<GraphicsFallback>, String> {
        Err(crate::UNAVAILABLE_S6B.into())
    }
    /// Did the helper die at its start on the graphics card? (`log` is what it said, `why` how it ended, `ready` whether it had drawn.)
    fn died_at_start(&self, _log: &[String], _why: &str, _ready: bool) -> bool {
        false
    }
    /// What the chat tool `web_engine_status` says for `user` (F-SDK-1414).
    fn status(&self, _user: &str) -> EngineStatus {
        EngineStatus { offered: self.offered(), why_not: self.platform_note(), pages: 0, engine: None }
    }
}

/// A core with no web engine: the trait's own answers.
pub struct NoWebEngine;
impl WebEngineHost for NoWebEngine {}
