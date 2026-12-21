//! The facets of the agent as remote objects over the core's UI socket (F-SPLIT-03, docs/development/UI-RPC-DESIGN.md).
//!
//! One call is one line of the contract transport: `rpc.call` with `{obj, iface, method, args}` (args are a JSON array in the order of the
//! parameters), answered with the JSON of the result. A method that returns a handle (`Arc<dyn Trait>`) is answered with a number, the
//! object id, and the UI holds a `Remote<Trait>` that calls on that id and sends `rpc.release` when it is dropped. Object 0 is a root:
//! the core registers one object per trait it serves ([`Host::with_root`]).
//!
//! The code in `gen_remote.rs` and `gen_serve.rs` is generated; this file is the part they share.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_core_api::contract::{CallContext, CallError, CallResult, ErrorCode};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::RpcServe;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

mod agent_api;
mod gen_remote;
mod handle;
mod gen_services;
mod unserved;
pub mod served;
mod served_hosts;
#[allow(non_snake_case)]
mod served_apps;
mod served_sound;
mod served_state;
mod served_compat;
mod served_devmode;
mod served_websessions;
mod served_clientmodes;
pub use served_clientmodes::{serve_client_modes, RemoteClientModes};
pub use served_websessions::{serve_web_sessions, RemoteWebSessions};
mod served_firewall;
mod served_shares;
mod served_player;
mod served_webengine;
mod served_extlogin;
mod served_calendar;
mod served_ntp;
// F-SDK-7494, KI-3922: the system update centre served to the UI program (remove: see the file header)
mod served_updatecentre;
// F-IDE-72: the feature ledger served to the Features screen (remove: see the file header)
mod served_featureledger;
// F-IDE-92, F-IDE-93: the work ledger served to the AI IDE (remove: see the file header)
mod served_work;
mod served_tasks_open;
// KI-8027: an agent run without tools started from the UI program (remove: see the file header)
mod served_extrun;
mod served_handsoff;
mod served_directlink;
mod served_browserheaders;
mod served_exec;
mod served_toolwraps;
mod served_quickinstall;
mod served_sharesrestore;
mod served_tzlookup;
mod served_radio;
mod served_browser_source;
mod served_web_graphics;
mod served_client_media;
pub use served_browser_source::{RefusingBrowserSource, RemoteBrowserSource};
pub use served_web_graphics::{RefusingWebGraphics, RemoteWebGraphics};
pub use served_client_media::{RefusingClientMedia, RemoteClientMedia};
mod served_hwfirmware;
mod served_buildvol;
mod served_gpupage;
mod served_soundprobe;
mod served_settings;
pub use served_hwfirmware::{RefusingHwFirmware, RemoteHwFirmware};
pub use served_buildvol::{RefusingBuildVolume, RemoteBuildVolume};
pub use served_gpupage::RemoteGpuPage;
pub use served_soundprobe::RemoteSoundProbe;
pub use served_settings::{RefusingSettings, RemoteSettings, INSTALL_ROW};
pub use served_extlogin::{RefusingExtLogin, RemoteExtLogin, MAX_LOGINS_PER_PERSON};
pub use served_calendar::{CoreCalendarStorage, RefusingCalendar, RemoteCalendar};
pub use served_ntp::{RefusingNtp, RemoteNtp};
pub use served_updatecentre::{RefusingUpdateCentre, RemoteUpdateCentre};
pub use served_featureledger::{RefusingFeatureLedger, RemoteFeatureLedger};
pub use served_work::{RefusingWork, RemoteWork};
pub use served_handsoff::{RefusingHandsOff, RemoteHandsOff};
pub use served_directlink::{RefusingDirectLink, RemoteDirectLink};
pub use served_browserheaders::{RefusingBrowserHeaders, RemoteBrowserHeaders};
pub use served_exec::{RefusingExec, RemoteExec};
// F-SDK-6201: the board runner (remove with served_runner.rs)
mod served_runner;
pub use served_runner::{RemoteBoardRunner, WirePlan, WireRun};
pub use served_toolwraps::{RefusingToolWraps, RemoteToolWraps};
pub mod served_context_intent;
pub use served_context_intent::{RefusingContextIntent, RemoteContextIntent};
pub mod served_host_engines;
pub use served_host_engines::{RefusingHostEngines, RemoteHostEngines};
pub mod served_cameras;
pub use served_cameras::{RefusingCameras, RemoteCameras};
pub mod served_proc_owner;
pub use served_proc_owner::{RefusingProcOwner, RemoteProcOwner};
pub mod served_dict_fix;
pub use served_dict_fix::{RefusingDictFix, RemoteDictFix};
pub mod served_cluster_registry;
pub use served_cluster_registry::{RefusingClusterRegistry, RemoteClusterRegistry};
pub mod served_helpers_b4;
pub mod served_helpers_b7;
pub mod served_audio;
pub use served_audio::{CoreRecorders, AudioEnv, AudioOf, Gate as AudioGate, RemotePlayback, RemoteRecording, RemoteStoryFacet, RemoteStoryReader, SvcEnv};
pub use served_helpers_b4::{RefusingHelpersB4, RemoteHelpersB4};
pub use served_helpers_b7::{RefusingHelpersB7, RemoteHelpersB7};
pub mod local_kube_feed;
pub use local_kube_feed::LocalKubeFeed;
pub mod served_helpers_b6;
pub use served_helpers_b6::{RefusingHelpersB6, RemoteHelpersB6};
pub mod served_av_build;
pub use served_av_build::{RefusingAvBuild, RemoteAvBuild};
pub mod served_ai_profile;
pub use served_ai_profile::{RefusingAiProfile, RemoteAiProfile};
pub mod served_scene;
pub use served_scene::{RefusingScene, RemoteScene};
pub mod served_avaddon;
pub use served_avaddon::{RefusingAvAddon, RemoteAvAddon};
pub mod served_keyboard_apple;
pub use served_keyboard_apple::{RefusingKeyboardApple, RemoteKeyboardApple};
pub mod served_profile_store;
pub use served_profile_store::{RefusingProfileStore, RemoteProfileStore};
pub mod served_profile_lock;
pub use served_profile_lock::{RefusingProfileLock, RemoteProfileLock};
pub mod served_power_read;
pub mod served_browser_card;
pub use served_browser_card::RemoteQuickCard;
pub mod served_checkup_read;
pub use served_checkup_read::{RefusingCheckupRead, RemoteCheckupRead};
pub use served_power_read::{RefusingPowerRead, RemotePowerRead};
pub mod served_ide_browser;
pub use served_ide_browser::RemoteIdeBrowser;
pub mod served_sharing;
pub use served_sharing::RemoteSharing;
pub mod served_lemonade_compute;
pub use served_lemonade_compute::{RefusingLemonadeCompute, RemoteLemonadeCompute};
pub mod served_workspace_locks;
pub use served_workspace_locks::{RefusingWorkspaceLocks, RemoteWorkspaceLocks};
pub use served_gitjobs::{placeholder_ctx, RefusingGitKit, RemoteCoreGit, RemoteGitBatch};
pub use served_webengine::{block_is_open, serve_core_webengine, web_block, BlockRef, FramePart, Polled, PolledFast, RemoteEngineView, RemoteWebEngine, SendReport, WebEngineOf, MAX_SESSIONS, MAX_SESSIONS_PER_PERSON};
pub use served_player::{serve_core_player, PlayerOf, RefusingPlayer, RemotePlayer};
pub use served_firewall::{serve_core_firewall, RemoteFirewall};
pub use served_shares::{serve_core_shares, RemoteShares, SharesCache, SharesOf};
mod served_devmode_api;
pub use served_devmode_api::{serve_devmode_api, RemoteDevModeApi};
mod served_resume;
mod served_ui;
mod served_ui_state;
mod served_ui_files;
mod served_ui_events;
mod served_ui_pq;
mod served_ui_host;
mod served_ui_session;
mod served_ui_socket;
mod served_ui_startup;
pub use served_ui::{UiFacets, QUIET as QUIET_FACETS, SERVED as SERVED_FACETS};
pub use served_ui_state::{remote_app_data, remote_desktop, remote_monitors, serve_core_app_data, serve_core_desktop, serve_core_monitors};
pub use served_ui_files::{remote_files_facet, remote_home_files, remote_host_files, remote_port_files, serve_core_files, serve_core_home_files, serve_core_host_files, serve_core_port_files};
pub use served_ui_host::{remote_braille, remote_cloud, remote_host_facts, serve_core_braille, serve_core_cloud, serve_core_host};
pub use served_ui_startup::{remote_startup, serve_core_startup, RemoteStartup};
pub use served_ui_socket::{remote_ui_socket, serve_core_ui_socket, RemoteUiSocket, SWITCH_REFUSED};
pub use served_ui_session::{remote_browser, remote_media, serve_core_browser, serve_core_media};
pub use served_ui_pq::{remote_pq_security, serve_core_pq_security, RemotePqSecurity};
pub use served_ui_events::{remote_open_address, serve_core_open_address, RemoteOpenAddress, remote_app_actions, remote_app_events, remote_app_tools, serve_core_app_actions, serve_core_app_events, serve_core_app_tools, RemoteAppTools};
pub use served_resume::{remote_session_resume, serve_core_session, RemoteSessionResume};
pub use served_compat::peers_missing_line;
pub use served_devmode::{remote_devmode, serve_devmode, RemoteDevMode};
#[allow(non_snake_case)]
mod served_jobs;
mod served_store;
mod served_tiles;
mod gen_flows_jobs;
mod served_flows;
mod served_policy;
mod served_ssh_host;
mod served_vpn_ssh;
mod served_wizard;
mod served_mine;
mod served_usage;
pub use served_mine::MineHook;
mod served_auth;
mod served_login;
mod served_press;
pub use served_login::{ResumeCheck, TicketClock, TICKET_TTL_MS};
/// The pause between two asks of a long call (product code; it sits above the test modules).
fn pause_between_polls() {
    std::thread::sleep(LONG_CALL_POLL);
}

thread_local! {
    static BACKGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This thread is a worker, not the thread that draws (owner 2026-12-20: every call of a worker held the program's one connection for as long as
/// the core took, so the draw thread's own calls waited behind a store refresh, a kubectl or a test run). From now on EVERY call of this thread to
/// the core is started as a job of the core and asked for with short polls, like the calls that wait for a model (`long_call`): the connection is
/// free between the polls, whatever the call is. The workers of `iyakki_ui_sdk::jobs` are marked by the program at start; a thread of an app's own
/// may mark itself. It costs a second round trip for each call, so the thread that draws is never marked.
pub fn mark_background_thread() {
    BACKGROUND.with(|b| b.set(true));
}

/// Whether [`mark_background_thread`] was called on this thread.
pub fn on_background_thread() -> bool {
    BACKGROUND.with(|b| b.get())
}

/// The pause before poll `n` (0 is the first) of a worker thread's call: most calls are answered in a millisecond, so the first asks come soon
/// (1, 2, 4, 8, 16 ms) and then at the long call's pace.
fn background_poll_pause(n: u32) -> std::time::Duration {
    std::time::Duration::from_millis(1u64 << n.min(5)).min(LONG_CALL_POLL)
}

/// The pause of a worker thread before ask `n` for its started call (product code; it sits above the test modules).
fn pause_before_poll(n: u32) {
    std::thread::sleep(background_poll_pause(n));
}

#[cfg(test)]
mod served_auth_audit;
pub use served_tiles::{RemoteTileRt, RemoteWasmTile};
pub use served_state::{remote_dev_state, serve_dev_state, RemoteDevState, BEAT, PUBLISH};
pub use served_sound::{remote_core_sound, serve_core_sound, RemoteCoreSound};
mod served_person;
mod served_git;
mod served_githost;
mod served_gitjobs;
mod gen_unserved;
pub use agent_api::RemoteAgentApi;
pub use handle::{CoreEnv, RemoteServicesHandle, ServicesRoot};
pub use served_hosts::serve_uploads;
pub use served_apps::{remote_chat_backend, remote_frame_source, serve_frame_source, FramePath, RemoteFrameSource, remote_host, remote_picture_backend, remote_vision_backend, serve_chat_backend, serve_host, serve_picture_backend, serve_vision_backend, RemoteChatBackend, RemoteHost, RemotePictureBackend, RemoteVisionBackend};
pub use served::{remote_files, SecretStoreOf, Served, ServedParts};
pub use served_person::{remote_core_terminal, remote_terminal, serve_core_terminal, serve_terminal, RemoteCodeVault, RemoteCoreTerminal, HIDDEN};
mod gen_serve;
pub use gen_remote::*;
pub use gen_serve::Obj;

/// The most objects one connection may hold at the same time (a UI that leaks handles is told so, not served until memory is gone).
pub const MAX_OBJECTS: usize = 4096;

/// What a remote call answers when the core cannot (the connection is gone, the call is not served): every return type has one. A result
/// is `Err(why)`, an option `None`, a list empty, a number 0, a flag false; nothing panics, so a lost core never takes the UI down.
pub trait Lost {
    fn lost(why: &str) -> Self;
}

/// An error type a [`Lost`] result can carry.
pub trait LostErr {
    fn lost(why: &str) -> Self;
}

/// A lost call that asked where a chain breaks: the end of the numbers, so no entry is believed intact.
impl LostErr for usize {
    fn lost(_: &str) -> Self {
        usize::MAX
    }
}

impl LostErr for String {
    fn lost(why: &str) -> Self {
        why.to_string()
    }
}

impl LostErr for iyakki_memx::kb::KbError {
    fn lost(why: &str) -> Self {
        iyakki_memx::kb::KbError::Storage(why.to_string())
    }
}

/// An account call that was lost: a storage error naming why, so no screen believes it signed anybody in or changed an account.
impl LostErr for iyakki_accounts::AccountError {
    fn lost(why: &str) -> Self {
        iyakki_accounts::AccountError::Storage(why.to_string())
    }
}

impl LostErr for iyakki_shared::settings::SettingsError {
    fn lost(why: &str) -> Self {
        iyakki_shared::settings::SettingsError::Storage(why.to_string())
    }
}

/// Settings of a lost call: the defaults, read-only with the reason, so no screen believes it changed them.
impl Lost for iyakki_agent_api::SettingsSnap {
    fn lost(why: &str) -> Self {
        iyakki_agent_api::SettingsSnap { generation: 0, settings: Default::default(), read_only: Some(why.to_string()) }
    }
}

impl<T, E: LostErr> Lost for Result<T, E> {
    fn lost(why: &str) -> Self {
        Err(E::lost(why))
    }
}

macro_rules! lost_default {
    ($($t:ty),* $(,)?) => { $(impl Lost for $t { fn lost(_: &str) -> Self { Default::default() } })* };
}
lost_default!((), bool, u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, isize, f32, f64, String, std::path::PathBuf, serde_json::Value);
include!("lost_default.rs");
include!("lost_manual.rs");


// the domain types a lost call has to answer with: the quiet value of each
/// A usage series of a lost call: nothing used.
/// A lost prompt line was not run: said in words, never as a result.
impl Lost for iyakki_shared::kubeprompt::KubePromptStep {
    fn lost(why: &str) -> Self {
        iyakki_shared::kubeprompt::KubePromptStep::Refused(format!("the core could not be asked: {why}"))
    }
}

impl Lost for iyakki_shared::usagelog::Series {
    fn lost(_: &str) -> Self {
        iyakki_shared::usagelog::Series { models: Vec::new(), buckets: Vec::new(), totals: Vec::new(), input: 0, output: 0, calls: 0 }
    }
}
impl Lost for iyakki_shared::media::QueueState {
    fn lost(_: &str) -> Self {
        Default::default()
    }
}
impl Lost for iyakki_shared::media::Check {
    fn lost(_: &str) -> Self {
        iyakki_shared::media::Check::Idle
    }
}

lost_default!(
    std::time::Duration,
    iyakki_shared::inbox::Counts,
    iyakki_shared::devtools::Summary,
    iyakki_shared::devtools::Snapshot,
    iyakki_shared::usagelog::Totals,
    iyakki_shared::browserconsent::ControlView,
    iyakki_shared::extagent::AgentsCfg,
    iyakki_shared::context::ContextInfo,
    iyakki_shared::audioout::SoundSettings,
    iyakki_shared::syssounds::SystemSounds,
    iyakki_shared::voice::VoiceSettings,
    iyakki_shared::providers::ImageTrace,
    iyakki_shared::k3sdev::Health,
    iyakki_shared::wsexec::Out,
    iyakki_core_api::FileRoots
);
impl Lost for iyakki_shared::cloudmode::Setting {
    fn lost(_: &str) -> Self {
        Default::default()
    }
}
/// A sign-in the core did not answer: both vaults stay locked and say why (a failed call never opens anything).
impl Lost for iyakki_shared::services::LoginReport {
    fn lost(why: &str) -> Self {
        iyakki_shared::services::LoginReport { user_vault: iyakki_shared::services::VaultState::Locked(why.to_string()), system_vault: iyakki_shared::services::VaultState::Locked(why.to_string()), browser_data: iyakki_shared::profilestore::SignIn::Off }
    }
}
impl Lost for iyakki_shared::inbox::Level {
    fn lost(_: &str) -> Self {
        iyakki_shared::inbox::Level::Show
    }
}
impl<K, V> Lost for std::collections::BTreeMap<K, V> {
    fn lost(_: &str) -> Self {
        Self::new()
    }
}
impl LostErr for iyakki_shared::visionmodel::VisionError {
    fn lost(why: &str) -> Self {
        iyakki_shared::visionmodel::VisionError::NoneFound(why.to_string())
    }
}
impl LostErr for iyakki_shared::vault::SecretError {
    fn lost(why: &str) -> Self {
        iyakki_shared::vault::SecretError::Backend(why.to_string())
    }
}

impl<T> Lost for Option<T> {
    fn lost(_: &str) -> Self {
        None
    }
}
impl LostErr for iyakki_shared::skills::SkillError {
    fn lost(why: &str) -> Self {
        iyakki_shared::skills::SkillError::Storage(why.to_string())
    }
}
impl LostErr for iyakki_shared::vault::VaultError {
    fn lost(why: &str) -> Self {
        iyakki_shared::vault::VaultError::Storage(why.to_string())
    }
}
impl LostErr for iyakki_shared::pkg::PkgError {
    fn lost(why: &str) -> Self {
        iyakki_shared::pkg::PkgError::Storage(why.to_string())
    }
}
impl<T> Lost for Vec<T> {
    fn lost(_: &str) -> Self {
        Vec::new()
    }
}
impl<K, V, S: Default> Lost for HashMap<K, V, S> {
    fn lost(_: &str) -> Self {
        HashMap::default()
    }
}
impl<A: Lost, B: Lost> Lost for (A, B) {
    fn lost(w: &str) -> Self {
        (A::lost(w), B::lost(w))
    }
}
impl<A: Lost, B: Lost, C: Lost> Lost for (A, B, C) {
    fn lost(w: &str) -> Self {
        (A::lost(w), B::lost(w), C::lost(w))
    }
}
impl<T: Lost> Lost for Arc<T> {
    fn lost(w: &str) -> Self {
        Arc::new(T::lost(w))
    }
}

fn why(e: &CallError) -> String {
    e.message.clone()
}

/// The UI's end: one connection shared by every remote object of the program (a call is one request and one answer, one at a time).
#[derive(Clone)]
pub struct Rpc {
    conn: Arc<Mutex<Connection>>,
}

impl Rpc {
    pub fn new(conn: Connection) -> Rpc {
        Rpc { conn: Arc::new(Mutex::new(conn)) }
    }

    /// End the connection (every clone of this handle shares it): the core sees the socket close, later calls fail. For the handles a browser tab keeps
    /// for the rest of the program (F-SDK-1443).
    pub fn close(&self) {
        self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner).close();
    }

    /// One call on object `obj` of the trait `iface`. A value bigger than a line goes by the `Upload` and `Download` objects without the caller
    /// noticing (D-SPLIT-03-STORE: the store's catalogs are bigger than a line): arguments over [`INLINE_MAX`] are uploaded and named in the call
    /// (`{"$up": id}`), an answer over it is a download the UI reads (`{"$big": id}`).
    pub fn call<T: DeserializeOwned>(&self, iface: &str, obj: u64, method: &str, args: Value) -> Result<T, String> {
        // KI-45901: the whole call, with the wait for the shared connection, is named in a stall line of the draw loop
        let _mark = iyakki_shared::stallmark::rpc_scope(iface, method);
        let args = served_press::attach(iface, method, self.with_ticket(iface, method, args)?);
        let spooled = !spool_free(iface, method);
        let (args, _guard) = if spooled { self.spool_args(args)? } else { (args, None) };
        let body = json!({"obj": obj, "iface": iface, "method": method, "args": args});
        let v = if long_call(iface, method) {
            self.call_long(body, false)?
        } else if waiting_poll(iface, method) {
            self.call_long(body, true)?
        } else if on_background_thread() && !spool_free(iface, method) {
            self.call_long(body, true)?
        } else { self.conn.lock().unwrap_or_else(PoisonError::into_inner).call("rpc.call", body).map_err(|e| why(&e))? };
        let v = match v.as_object().filter(|o| o.len() == 1).and_then(|o| o.get(BIG)).and_then(Value::as_u64) {
            Some(id) if spooled => serde_json::from_slice(&served_hosts::read_all(self, id)?).map_err(|e| format!("the big answer to {iface}::{method} has the wrong shape: {e}"))?,
            _ => v,
        };
        serde_json::from_value(v).map_err(|e| format!("the answer to {iface}::{method} has the wrong shape: {e}"))
    }

    /// A call that waits for a model: started as a job and asked for with short polls, the connection locked only for each one.
    fn call_long(&self, body: Value, quick_first: bool) -> Result<Value, String> {
        let started = self.conn.lock().unwrap_or_else(PoisonError::into_inner).call("rpc.start", body.clone());
        let job = match started {
            Ok(v) => v.get("job").and_then(Value::as_u64).ok_or("the core's answer to a started call has no job number")?,
            // a core from before the jobs: the call is made as it always was
            Err(e) if e.message_key.as_str() == "transport.unknown_call" => return self.conn.lock().unwrap_or_else(PoisonError::into_inner).call("rpc.call", body).map_err(|e| why(&e)),
            Err(e) => return Err(why(&e)),
        };
        let until = std::time::Instant::now() + LONG_CALL_LIMIT;
        let mut asked = 0u32;
        loop {
            if quick_first {
                pause_before_poll(asked);
                asked += 1;
            }
            let r = self.conn.lock().unwrap_or_else(PoisonError::into_inner).call("rpc.poll", json!({ "job": job })).map_err(|e| why(&e))?;
            if let Some(v) = r.get("done") {
                return Ok(v.clone());
            }
            if std::time::Instant::now() > until {
                return Err("the core did not answer in time".into());
            }
            if !quick_first {
                pause_between_polls();
            }
        }
    }

    /// A call that carries an approval the person gave on the card asks the core for the ticket first and sends it as one more argument
    /// (served_login.rs). A call that is not approved, or takes no approval, is sent as it is.
    fn with_ticket(&self, iface: &str, method: &str, mut args: Value) -> Result<Value, String> {
        if let Some(tk) = served_login::ticketed(iface, method) {
            if args.get(tk.approved).and_then(Value::as_bool) == Some(true) && args.as_array().map(Vec::len) == Some(tk.wire_args) {
                let tok: String = self.call("Approval", 0, "issue", json!([iface, method, args.clone()]))?;
                if let Some(a) = args.as_array_mut() {
                    a.push(Value::String(tok));
                }
            }
        }
        Ok(args)
    }

    fn spool_args(&self, args: Value) -> Result<(Value, Option<served_hosts::Sent>), String> {
        let text = args.to_string();
        if text.len() <= INLINE_MAX {
            return Ok((args, None));
        }
        let sent = served_hosts::send(self, text.as_bytes())?;
        Ok((json!({ UP: sent.id }), Some(sent)))
    }

    /// A block the core hands over as a sealed memory file beside its answer (`bulk.get`, the unix socket only). Err says why not, in words.
    pub fn bulk_get(&self, name: &str) -> Result<Vec<u8>, String> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner).bulk_get(name).map_err(|e| why(&e))
    }

    /// Tell the core the UI dropped its end of `obj` (best effort: a lost connection frees everything anyway).
    pub fn release(&self, obj: u64) {
        if obj != 0 {
            let _ = self.conn.lock().unwrap_or_else(PoisonError::into_inner).call("rpc.release", json!({"obj": obj}));
        }
    }

    /// The root object of the trait `iface`, or `None` when this build does not know the trait.
    pub fn root(&self, iface: &str) -> Option<RemoteAny> {
        remote_any(iface, self, 0)
    }
}

/// The most a call or an answer carries inline: the size of one chunk of an upload (a line is at most 64 KiB).
pub(crate) const INLINE_MAX: usize = served_hosts::CHUNK;
const UP: &str = "$up";
const BIG: &str = "$big";

/// The calls that wait for a model or another slow thing (KI-41800): a request to the model server, a stream's head or its next bytes, a spoken
/// text, a drawn picture. They are started as jobs of the core and asked for by short polls, so the one connection of the program is free between
/// the polls: the media card of each frame and the core watch (every 2 s, five misses end the program) are never queued behind a model.
fn long_call(iface: &str, method: &str) -> bool {
    matches!(
        (iface, method),
        ("Upstream", "request" | "request_full") | ("Streamer", "open" | "post" | "open_tls") | ("Download", "read") | ("Synth", "synth" | "synth_timed" | "align") | ("LessonHost", "generate_image")
            // owner 2026-12-20 (KI-50304): a kubectl run and a workspace test or build run take as long as the program they start
            | ("DashHost", "kubectl" | "kubectl_big") | ("DevCluster", "kubectl") | ("CoreRunner", "run")
    )
}

/// The polls that wait in the core for news of a job (a model turn's text, a picture, a camera frame, a command's lines, a sound cue), a quarter
/// of a second at most each (owner 2026-12-20, KI-50305): the thread that drives the job asks one after the other, so with a plain call the one
/// connection of the program was held nearly all the time a model wrote, and every call of the draw thread queued behind it (the pointer stood
/// still in every app). Started as a job like a long call, the connection is locked only for each short ask.
fn waiting_poll(iface: &str, method: &str) -> bool {
    method == "poll" && matches!(iface, "ChatBackend" | "PictureBackend" | "VisionBackend" | "FrameSource" | "HostApi" | "Job" | "CoreSound" | "TerminalCall" | "ExtRun")
}

/// The longest one started call is waited for (the model server's own limit is shorter; this only ends a call whose answer will never come).
const LONG_CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(20 * 60);
/// The pause between two asks for a started call's answer: the connection is free for the others meanwhile.
const LONG_CALL_POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// The calls that carry the bytes of the others never spool themselves.
fn spool_free(iface: &str, method: &str) -> bool {
    matches!(iface, "Upload" | "Download") || (iface == "ServicesHandle" && method == "upload_new")
}

pub(crate) fn de<T: DeserializeOwned>(a: Value) -> Result<T, String> {
    serde_json::from_value(a).map_err(|e| format!("the arguments are wrong: {e}"))
}

pub(crate) fn ser<T: Serialize + ?Sized>(v: &T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| format!("the answer cannot be encoded: {e}"))
}

/// The objects of one connection: what a call may hand out ([`Registry::add`]).
pub struct Registry<'a> {
    host: &'a Host,
    conn: u64,
}

impl Registry<'_> {
    /// True when this call came over the machine's own UI socket (the screen at the machine), read from the core's transport.
    pub(crate) fn on_screen(&self) -> bool {
        self.host.screens.lock().unwrap_or_else(PoisonError::into_inner).contains(&self.conn)
    }

    /// The core's own services, when the host was given them ([`Host::with_services`]).
    pub(crate) fn services(&self) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        self.host.side.lock().unwrap_or_else(PoisonError::into_inner).services.clone()
    }

    pub(crate) fn side(&self) -> CoreSide {
        self.host.side.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// An object this connection holds, by id and trait (for a call that names an upload it made before).
    pub(crate) fn find(&self, id: u64, iface: &str) -> Option<Obj> {
        self.host.find(self.conn, id, iface)
    }

    /// Keep a handle for the UI and return its id (0 when the connection holds too many; the UI's call then fails as a lost object).
    pub(crate) fn add(&self, o: Obj) -> u64 {
        let mut all = self.host.conns.lock().unwrap_or_else(PoisonError::into_inner);
        let mine = all.entry(self.conn).or_default();
        if mine.len() >= MAX_OBJECTS {
            return 0;
        }
        let id = self.host.next.fetch_add(1, Ordering::Relaxed);
        mine.insert(id, o);
        id
    }
}

/// The core's end: the root objects it serves and, per connection, the handles it handed out. Implements the transport's `RpcServe`.
#[derive(Default)]
pub struct Host {
    roots: Mutex<HashMap<&'static str, Obj>>,
    conns: Mutex<HashMap<u64, HashMap<u64, Obj>>>,
    next: AtomicU64,
    /// What the core supplies in place of what the UI used to pass (D-SPLIT-03-APPS2, D-SPLIT-03-STORE).
    side: Mutex<CoreSide>,
    /// Who signed in on each connection and the approval tickets (served_login.rs).
    login: Mutex<served_login::Login>,
    /// The connections that came over the machine's own UI socket (the program of the screen at the machine), as the core's transport reads it: never
    /// the program's claim (D-DEVICEKEYS-01).
    screens: Mutex<std::collections::HashSet<u64>>,
    /// The core's card for the calls that are the work of a press at the screen (served_press.rs, KI-5958).
    press_card: Mutex<Option<Arc<iyakki_core_api::guarded::GestureCard>>>,
}

/// The core's own objects that stand in for the services, the web fetch, the audit callback and the person's account a UI would have passed. A
/// call that needs one the host was not given refuses by name.
#[derive(Clone, Default)]
pub struct CoreSide {
    /// The core's own services, type-erased (`PlatformApi::private_*`).
    pub services: Option<Arc<dyn std::any::Any + Send + Sync>>,
    /// The core's own way to fetch an address (the store's catalogs and checks).
    pub fetch: Option<Arc<dyn iyakki_shared::store_catalog::Fetch>>,
    /// The audit line of the core (the UI never writes the audit log through a callback of its own).
    pub audit: Option<iyakki_shared::gitkeys::AuditFn>,
    /// The machine's accounts: who is asking and what the policy of that account allows is read here, never taken from the UI.
    pub accounts: Option<Arc<dyn iyakki_agent_api::AccountsApi>>,
    /// The machine's file rules and data folder: a folder the UI names is judged by them before the core opens it.
    pub file_scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    pub data_dir: Option<std::path::PathBuf>,
    /// The core's own way to fetch for a running tile app's page (D-SPLIT-03-TILES): the web object of the UI is never used.
    pub web: Option<Arc<dyn iyakki_web::Fetch>>,
    /// What the core does for a person once `ServicesHandle::on_login` or `on_resume` has run for them over a connection (their vault is open then),
    /// for the things the in-process shell did at sign-in that belong to the core (F-SDK-2310: recordings and motion watches start again).
    pub after_sign_in: Option<SignInHook>,
    /// What the core does when a person is BOUND to a connection by any route (a password sign-in or a resume): it learns who the screen program
    /// acts as, so what the core runs for the person (the agents' sign-in check, their home folder) never looks in the wrong home.
    pub on_bound: Option<SignInHook>,
    /// The program the core runs for the installer jobs (F-SDK-7400). Set by the composition root only (a test gives a fake installer); `None` is this
    /// core's own program (`iyakki`, `std::env::current_exe()` of the core). Never taken from a call.
    pub quick_program: Option<std::path::PathBuf>,
    /// What the core knows about a person's radio (KI-1100): the player command of their voice settings and their saved stations (with the certificates
    /// they approved). Set by the composition root; never taken from a call.
    pub radio_person: Option<RadioPersonHook>,
    /// The core's own reader of its recent audit lines (lane CA2, 2026-12-02): the Doctor's slow reads look for an unexpected exposure in them. Set by
    /// the composition root; never taken from a call. Without it the slow reads see no audit lines (no exposure is reported).
    pub audit_recent: Option<AuditRecentHook>,
    /// My IYAKKI of a person, built from the core's own state (KI-24700, served_mine.rs). Set by the composition root; never taken from a call.
    pub mine: Option<MineHook>,
}

/// The core's recent audit lines, newest last: how many to read.
pub type AuditRecentHook = Arc<dyn Fn(usize) -> Vec<String> + Send + Sync>;

/// The account's name to (player command, saved stations).
pub type RadioPersonHook = Arc<dyn Fn(&str) -> (String, Vec<iyakki_tile_api::radio::Station>) + Send + Sync>;

/// The core's own step after a person signed in over a connection: the account's name.
pub type SignInHook = Arc<dyn Fn(&str) + Send + Sync>;

impl Host {
    pub fn new() -> Host {
        Host { next: AtomicU64::new(1), ..Default::default() }
    }

    /// The card the core answers with when a call is the work of a press at the screen (served_press.rs). Without one such a call is refused as before.
    pub fn with_press_card(self, card: Arc<iyakki_core_api::guarded::GestureCard>) -> Host {
        *self.press_card.lock().unwrap_or_else(PoisonError::into_inner) = Some(card);
        self
    }

    /// Serve `o` as the root object of its trait (object 0 of `iface`).
    pub fn with_root(self, o: Obj) -> Host {
        self.roots.lock().unwrap_or_else(PoisonError::into_inner).insert(o.iface(), o);
        self
    }

    /// See [`CoreSide::radio_person`].
    pub fn with_radio_person(self, f: RadioPersonHook) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).radio_person = Some(f);
        self
    }

    /// See [`CoreSide::mine`].
    pub fn with_mine(self, hook: MineHook) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).mine = Some(hook);
        self
    }

    /// See [`CoreSide::audit_recent`].
    pub fn with_audit_recent(self, f: AuditRecentHook) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).audit_recent = Some(f);
        self
    }

    /// The core's own services for the calls that need them as an `Arc<dyn Any>` (`PlatformApi::private_store_state`, `private_finish_local`,
    /// `private_start_job`). The UI never names them.
    pub fn with_services(self, any: Arc<dyn std::any::Any + Send + Sync>) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).services = Some(any);
        self
    }

    /// The program the installer jobs run (F-SDK-7400): the composition root's choice; a test gives its fake installer. Never set by a call.
    pub fn with_quick_program(self, program: std::path::PathBuf) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).quick_program = Some(program);
        self
    }

    /// The core's own fetch, audit and accounts for the store calls (D-SPLIT-03-STORE).
    pub fn with_store_side(self, fetch: Arc<dyn iyakki_shared::store_catalog::Fetch>, audit: iyakki_shared::gitkeys::AuditFn, accounts: Arc<dyn iyakki_agent_api::AccountsApi>, file_scope: Option<Arc<dyn iyakki_core_api::FileScope>>, data_dir: std::path::PathBuf) -> Host {
        {
            let mut g = self.side.lock().unwrap_or_else(PoisonError::into_inner);
            g.fetch = Some(fetch);
            g.audit = Some(audit);
            g.accounts = Some(accounts);
            g.file_scope = file_scope;
            g.data_dir = Some(data_dir);
        }
        self
    }

    /// The core's own step after a person signed in over a connection (`on_login`, `on_resume`: the vault is open then). It runs in the call that served
    /// the sign-in, so a hook that waits starts its own thread.
    pub fn with_bound_hook(self, hook: SignInHook) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).on_bound = Some(hook);
        self
    }

    /// The core's own step after a person signed in over a connection (see `after_sign_in`).
    pub fn with_sign_in_hook(self, hook: SignInHook) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).after_sign_in = Some(hook);
        self
    }

    /// The core's own web fetch for the pages of the tile apps it runs for the UI (D-SPLIT-03-TILES). Without it a tile app of the core opens with no network.
    pub fn with_web_fetch(self, web: Arc<dyn iyakki_web::Fetch>) -> Host {
        self.side.lock().unwrap_or_else(PoisonError::into_inner).web = Some(web);
        self
    }

    /// The number of handles `conn` holds (for tests and the audit line).
    pub fn held(&self, conn: u64) -> usize {
        self.conns.lock().unwrap_or_else(PoisonError::into_inner).get(&conn).map_or(0, HashMap::len)
    }

    /// The number of handles held for all connections together.
    pub fn held_total(&self) -> usize {
        self.conns.lock().unwrap_or_else(PoisonError::into_inner).values().map(HashMap::len).sum()
    }

    fn find(&self, conn: u64, obj: u64, iface: &str) -> Option<Obj> {
        if obj == 0 {
            return self.roots.lock().unwrap_or_else(PoisonError::into_inner).get(iface).cloned();
        }
        self.conns.lock().unwrap_or_else(PoisonError::into_inner).get(&conn).and_then(|m| m.get(&obj)).filter(|o| o.iface() == iface).cloned()
    }
}

/// `{"Err": "text"}` (a `Result` that failed, as serde writes it) with the text in plain words when it is the raw error of a lost disk.
fn reword_wire_error(v: Value) -> Value {
    match v {
        Value::Object(mut o) if o.len() == 1 => {
            if let Some(Value::String(t)) = o.get("Err") {
                let w = iyakki_shared::voicedesk::reword_storage_error(t);
                o.insert("Err".into(), Value::String(w));
            }
            Value::Object(o)
        }
        other => other,
    }
}

impl RpcServe for Host {
    fn acting(&self, conn: u64) -> Option<String> {
        self.person_for_facets(conn)
    }
    fn call(&self, ctx: &CallContext, conn: u64, obj: u64, iface: &str, method: &str, args: Value) -> CallResult<Value> {
        {
            let mut screens = self.screens.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(ctx.transport, iyakki_core_api::contract::Transport::LocalSocket | iyakki_core_api::contract::Transport::InProcess) {
                screens.insert(conn);
            } else {
                screens.remove(&conn);
            }
        }
        if iface == "Approval" && method == "issue" {
            let reg = Registry { host: self, conn };
            return served_login::issue(&reg, args).map_err(|m| CallError::new(ErrorCode::InvalidInput, "rpc.call_failed", &m));
        }
        let o = self.find(conn, obj, iface).ok_or_else(|| CallError::new(ErrorCode::NotFound, "rpc.no_object", &format!("There is no {iface} object {obj} on this connection.")))?;
        let reg = Registry { host: self, conn };
        // the FLOWS calls name the scope they need (D-S5-02); a socket without it is refused before anything is asked of the core
        if let Some(scope) = served_flows::flows_scope(iface, method) {
            if !ctx.allows(scope) {
                return Err(CallError::new(ErrorCode::Denied, "rpc.no_scope", &served_flows::refused(iface, method, scope)));
            }
        }
        // every failure text that leaves the core for a page passes here, so a pulled disk is said once, in plain words (owner bug 37)
        let failed = |m: String| CallError::new(ErrorCode::InvalidInput, "rpc.call_failed", &iyakki_shared::voicedesk::reword_storage_error(&m));
        let spooled = !spool_free(iface, method);
        let args = match args.as_object().filter(|o| o.len() == 1).and_then(|o| o.get(UP)).and_then(Value::as_u64) {
            Some(id) if spooled => serde_json::from_slice(&served_hosts::bytes_in(&reg, "", id).map_err(failed)?).map_err(|e| failed(format!("the uploaded arguments are wrong: {e}")))?,
            _ => args,
        };
        // every claim of a right in the arguments is replaced by the core's own reading, or the call is refused (served_auth.rs)
        let mut args = args;
        let press = served_press::take(iface, method, &mut args);
        served_login::gate(&reg, iface, method, &mut args).map_err(failed)?;
        served_auth::vouch(&reg, iface, method, &mut args).map_err(failed)?;
        let sent = args.clone();
        // a press at the machine's own screen answers the core's card for the call it started (served_press.rs); read from the transport, not the program
        let believed = if reg.on_screen() { press } else { None };
        let card = self.press_card.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let v = served_press::run(card, believed, || o.serve(&reg, method, args)).map_err(failed)?;
        served_login::settle(&reg, iface, method, &sent, &v);
        // a method that answers `Result<_, String>` carries its error inside the value: the same words there
        let v = reword_wire_error(v);
        // an answer bigger than a line is a download the UI reads
        if spooled {
            let text = v.to_string();
            if text.len() > INLINE_MAX {
                return Ok(json!({ BIG: served_hosts::down_bytes(&reg, text.into_bytes()) }));
            }
        }
        Ok(v)
    }

    fn release(&self, conn: u64, obj: Option<u64>) {
        // owner 2026-12-20: what is released is dropped AFTER the registry of all connections is unlocked (an object may take long to end: a
        // page's engine, a stream, a helper program; every call that names an object waited for it)
        let mut all = self.conns.lock().unwrap_or_else(PoisonError::into_inner);
        match obj {
            None => {
                let gone = all.remove(&conn);
                drop(all);
                drop(gone);
                self.screens.lock().unwrap_or_else(PoisonError::into_inner).remove(&conn);
                self.forget_login(conn);
            }
            Some(id) => {
                let gone = all.get_mut(&conn).and_then(|m| m.remove(&id));
                drop(all);
                drop(gone);
            }
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "long_calls_tests.rs"]
mod long_calls_tests;
