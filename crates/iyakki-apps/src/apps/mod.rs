//! The apps behind the launcher tiles. Each app gets the signed-in user's [`Session`] (and so
//! their policy) through [`AppCx`]; none of them can reach beyond what that policy allows.

use std::sync::{Arc, Mutex};
#[cfg(any(test, feature = "testing"))]
use iyakki_shared::chat::ChatBackend;
#[cfg(any(test, feature = "testing"))]
use iyakki_shared::aiconfig::AiConfig;
#[cfg(any(test, feature = "testing"))]
use iyakki_core_api::HostApi;
#[cfg(any(test, feature = "testing"))]
use crate::accounts::Session;


#[cfg(any(test, feature = "testing"))]
use crate::accounts::UserStore;
use crate::gfx::{Gfx, Icon};
use crate::ui::{Event, R};

/// The tiles on the home grid, as (layout key, label, the group the tile is in when left alone), for Settings -> Home layout. The tile
/// table belongs to the shell; it registers this function once at start (an app never depends on the shell).
pub type LayoutTilesFn = fn(bool, &iyakki_cloudmode::CloudMode) -> Vec<(String, &'static str, &'static str)>;
static LAYOUT_TILES: std::sync::OnceLock<LayoutTilesFn> = std::sync::OnceLock::new();

/// The apps a person may pin to the dock, as (app id, tile label), in tile order: the shell's tile table filtered by the person's role.
pub type PinnableFn = fn(&iyakki_sec::policy::Policy) -> Vec<(&'static str, &'static str)>;
static PINNABLE: std::sync::OnceLock<PinnableFn> = std::sync::OnceLock::new();

pub fn set_pinnable(f: PinnableFn) {
    let _ = PINNABLE.set(f);
}

pub fn pinnable(policy: &iyakki_sec::policy::Policy) -> Vec<(&'static str, &'static str)> {
    if let Some(f) = PINNABLE.get() {
        return f(policy);
    }
    // this crate's own tests have no shell: a small made-up table
    vec![("chat", "CHAT"), ("browser", "BROWSER"), ("ide", "AI IDE"), ("edit", "EDIT"), ("cli", "CLI"), ("system", "SYSTEM"), ("radio", "RADIO"), ("calendar", "CALENDAR")]
        .into_iter()
        .filter(|(id, _)| iyakki_sec::policy::App::ALL.iter().any(|a| a.id() == *id && policy.allows_app(*a)))
        .collect()
}

pub fn set_layout_tiles(f: LayoutTilesFn) {
    let _ = LAYOUT_TILES.set(f);
}

pub fn layout_tiles(admin: bool, cloud: &iyakki_cloudmode::CloudMode) -> Vec<(String, &'static str, &'static str)> {
    if let Some(f) = LAYOUT_TILES.get() {
        return f(admin, cloud);
    }
    // this crate's own tests have no shell: a small made-up table in the shape the shell's tile table gives (CHAT, and USERS for administrators)
    #[cfg(test)]
    {
        let mut v = vec![(iyakki_shared::layout::sys_key("CHAT"), "CHAT", "home")];
        if admin {
            v.push((iyakki_shared::layout::sys_key("USERS"), "USERS", "system"));
        }
        let _ = cloud;
        return v;
    }
    #[cfg(not(test))]
    {
        let _ = (admin, cloud);
        Vec::new()
    }
}

pub mod chat;
pub mod chat_view;
pub(crate) mod chat_strategy;
pub mod events_port;
/// The SDK Features port over the core's feature ledger (F-IDE-87).
pub mod features_port;
pub mod work_port;
pub mod chat_run_report;
pub mod chat_run_ledger;
pub mod handsoff_port;
pub mod phone_port;
pub mod workspaces_port;
pub mod machines_port;
pub mod ide_features_app;

pub use iyakki_chatrun::apps::StorePolicies;
pub mod ide_port;
pub mod ide_port_more;
pub mod firewall_sdk;
pub mod client_home;
pub mod mobile_view;
pub mod markdown;
pub mod download_open;
pub mod gemvoice;
pub(crate) mod model_picker;
pub(crate) mod agent_choices;
pub mod chatpic;
pub mod browser;
pub mod browser_assist;
pub mod browser_av;
pub mod browser_certview;
pub mod browser_passkeys;
pub mod browser_push;
pub mod shared_app;
pub mod browser_live;
pub mod browser_chrome;
pub mod browser_groups;
pub mod browser_headers;
pub mod browser_dark;
pub mod browser_stream;
pub mod browser_upload;
pub mod browser_full;
pub mod browser_media;
pub mod web_agent;
pub mod browser_consent;
pub mod browser_devpanel;
pub mod browser_inspect;
pub mod browser_devtools;
pub mod browser_images;
pub mod browser_sound;
pub mod soundask;
pub mod browser_speed;
pub mod browser_typo;
pub mod browser_logins;
pub mod browser_persist;
pub mod pdfview;
pub mod browser_layout;
pub mod cli;
pub mod cli_port;
pub use iyakki_uikit::controls;
pub mod dash;
pub use iyakki_tile_dash::charts as dash_charts;
pub use iyakki_tile_dash::query as dash_query;
pub use iyakki_tile_dash::repair as dash_repair;
pub mod flows;
mod flows_port;
pub mod data;
pub mod data_port;
pub mod dropattach;
pub mod pastepic;
pub mod hostfiles;
pub mod hostfiles_sdk;
pub mod remotefiles_sdk;
pub mod scan_sdk;
pub mod disks_sdk;
pub mod pdf_sdk;
pub mod mcp;
pub mod mcp_port;
pub mod media;
pub mod media_port;
pub mod mediaplay;
pub use iyakki_uikit::multiline;
pub use iyakki_uikit::neon;
pub mod mesh;
pub mod mesh_port;
#[cfg(test)]
mod mesh_tests;
#[cfg(test)]
pub(crate) mod radio_testkit_tests;
pub mod sample;
pub mod sdk_apps;
/// F-SDK-7412: the SDK modules the shell uses for the background apps, reached through this crate (the shell names no SDK crate of its own).
pub use iyakki_ui_sdk::background as sdk_background;
pub use iyakki_ui_sdk::apptree as sdk_apptree;
pub use iyakki_ui_sdk::apppreview as sdk_apppreview;
pub use iyakki_ui_sdk::toolargs as sdk_toolargs;
pub(crate) mod settings_adapters;
pub mod calendar_sdk;
// the conformance harness run against the real ports (storage, inbox tasks, calendar): the same contract bodies the SDK runs against its fakes
#[cfg(test)]
mod conformance_real;
#[cfg(test)]
mod conformance_real_more_tests;
#[cfg(test)]
mod chat_appevents_real_tests;
#[cfg(test)]
mod real_apps_b_tests;
#[cfg(test)]
mod real_batch3_tests;
#[cfg(test)]
mod real_r6_tests;
#[cfg(test)]
mod real_t70_lane0_tests;
#[cfg(test)]
mod real_t70_s2_tests;
#[cfg(test)]
mod real_s70_0_tests;
#[cfg(test)]
mod real_w21_tests;
#[cfg(test)]
mod real_w2_0_tests;
#[cfg(test)]
mod real_t70_tests;
#[cfg(test)]
mod real_sdk70z_tests;
pub mod radio_sdk;
pub mod runs_sdk;
pub mod flows_sdk;
pub mod runlog_sdk;
pub mod git_sdk;
pub mod board_host;
pub mod board_sdk;
pub mod widgets_sdk;
pub mod chat_sdk;
pub mod chat_dictation;
pub mod edit_request;
pub mod sdk_browser;
pub mod sdk_media;
pub mod assistant_port;
pub mod cameras_port;
pub mod cameras_admin_port;
pub mod radio_port;
pub mod rag;
pub mod rag_port;
pub mod scan;
pub mod scan_models;
pub mod scan_port;
#[cfg(test)]
mod scan_tests;
pub mod skills;
pub mod skills_port;
pub mod stereo_port;
pub mod store;
pub mod unserved;
pub mod usage;
pub mod voice;
mod voice_port;
pub mod voice_types;
pub(crate) mod store_port;
pub mod lab;
pub mod lab_port;
pub mod story;
pub mod story_port;
pub mod system;
pub mod system_port;
pub mod calendar;
pub mod camera;
pub mod camera_port;
pub use iyakki_uikit::card;
pub mod tile;
pub mod tile_embed;
pub mod tile_embed_page;
pub mod tile_remote;
pub mod tile_wasm;
pub mod inbox;
pub mod inbox_port;
pub mod jobs_strip;
#[cfg(test)]
mod jobs_strip_tests;
pub mod jobs_ui;
pub mod edit;
pub mod edit_port;
pub mod edit_preview;
/// The feature board lives in the crate `iyakki-tile-board` (alpha.7 S2); the old path stays.
pub use iyakki_tile_board as board;
pub mod component;
pub mod ide;
pub mod ide_browser;
pub mod ide_bottom;
pub use iyakki_ide_model::router as ide_router;
pub use iyakki_uikit::ide_chrome;
pub mod ide_deploy;
pub mod ide_gitview;
pub mod ide_k8s;
pub mod k8s_tile;
pub mod git_tile;
pub mod devtools;
pub mod auth;
pub mod remotefiles;
pub mod cameras;
pub mod learn_port;
mod git_port;
pub use iyakki_tile_git::{git_tile_repo, git_tile_repo_ui, git_tile_ui};
pub mod disks_tile;
pub mod checkup;
pub mod checkup_port;
pub mod doctor;
pub(crate) mod doctor_facts;
mod doctor_manual;
mod doctor_manual_ui;
pub mod doctor_port;
pub mod doctor_sdk;
pub mod devtools_sdk;
pub mod checkup_sdk;
pub mod system_sdk;
pub mod mesh_sdk;
pub mod rag_sdk;
pub mod inbox_sdk;
pub mod k8s_sdk;
pub mod dash_sdk;
pub mod learn_sdk;
pub mod learn_lesson_sdk;
pub mod voice_dictate_sdk;
pub mod voice_assist_sdk;
pub mod voice_rec_sdk;
pub mod voice_mine_sdk;
pub mod lab_sdk;
pub mod voice_sdk;
pub mod store_sdk;
mod settings_railpref;
mod store_sdk_roots;
pub(crate) mod app_files_port;
/// F-SDK-9965: the shell side of the picked-file door (`CorePicker`): an SDK app that needs one file gets it only through the chooser.
pub(crate) mod pick_port;
pub(crate) mod files_drives_port;
/// F-SDK-9966: the Share switch of the Files app over the core (`CoreShareServer`).
pub(crate) mod files_share_port;
/// F-SDK-9910: Google Drive as a place of the Files app over the core (`CoreGoogleDrive`).
pub(crate) mod files_gdrive_port;
pub(crate) mod files_object_port;
pub(crate) mod files_hostdoor_port;
pub(crate) mod files_remoteplace_port;
pub(crate) mod files_hostplace_port;
pub(crate) mod files_appdata_port;
pub mod setup_sdk;
pub mod tales_sdk;
pub mod cluster_host;
pub use iyakki_tile_k8s::cluster_switch;
pub mod clusters_panel;
pub mod linuxwin;
pub mod linuxwin_port;
pub mod linuxwin_sdk;
mod k8s_port;
pub mod platform_services;
pub mod ide_git;
pub mod ide_git_ui;
pub mod git_wizard;
pub mod ide_git_connect;
pub mod ide_notes;
pub mod ide_tasks;
pub mod embed;
pub mod ide_preview;
pub mod ide_tile;
pub mod ide_tasks_run;
pub use iyakki_ide_model::layout as ide_layout;
pub mod ide_tree;
pub mod ide_ui;
pub mod bluetooth_page;
pub mod devices;
pub mod settings;
#[path = "settings_modes.rs"]
pub(crate) mod settings_modes;
pub(crate) mod settings_port;
pub(crate) mod settings_device_port;
pub mod settings_nav;
pub mod users;
pub mod users_port;
pub use iyakki_uikit::widgets;

/// What an app asks the shell to do with files dropped on the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropAction {
    /// Offer to import them into the Uploads folder (the default).
    Uploads,
    /// Offer to import them into this folder (named by `label` in the dialog); the app is told what arrived.
    Into { dest: std::path::PathBuf, label: String },
    /// The app handled them itself.
    Taken,
    /// Nothing sensible to do here: say so.
    Ignore(String),
}

pub enum Flow {
    Stay,
    Back,
}

pub mod runs_port;
pub use iyakki_chatrun::apps::{RunCx, browser_data, browser_forms, browser_downloads, chat_port, chat_browser_data, chat_camvision, chat_embedbrowser, chat_appevents, chat_embedcameras, chat_embedmedia, chat_hostname, chat_themes, chat_monitor, chat_devicetest, chat_resume, chat_runs, chat_widgets, chat_settings, chat_settings_assistant, core_run, tool_chain, browser_config, browser_tuning, browser_thumbs, browser_report, site_apps, browser_plugins, browser_badsites, browser_block, chat_soundvoice, chat_open_site};
#[cfg(test)]
mod moved_tests;

/// Everything an app may use. Cloning is cheap (shared handles). The context itself ([`RunCx`]) lives below the apps, in `iyakki-chatrun`, so the core
/// builds the assistant's runs without linking the apps (F-SDK-1483); this is the apps' own type around it, which reads like it (`cx.session`, `cx.b4()`)
/// and into which the apps' ports are implemented (the orphan rule keeps those impls on a type of this crate).
#[derive(Clone)]
pub struct AppCx(pub RunCx);

impl std::ops::Deref for AppCx {
    type Target = RunCx;
    fn deref(&self) -> &RunCx {
        &self.0
    }
}

impl std::ops::DerefMut for AppCx {
    fn deref_mut(&mut self) -> &mut RunCx {
        &mut self.0
    }
}

/// Every method of [`RunCx`], forwarded: an inherent method of `AppCx` wins over a trait method of the same name that an app port implements for it (a trait
/// method found on `AppCx` itself beats what `Deref` finds), so `cx.data_dir()` and `cx.tasks_facet()` keep meaning the context's own wherever a port trait is in
/// scope. Without these a port that forwards to the context by name would call itself. (Generated from the signatures of `RunCx`; a test keeps the two lists equal.)
impl AppCx {
    pub fn data_dir(&self) -> &std::path::Path {
        self.0.data_dir()
    }
    pub fn b0(&self) -> Arc<dyn iyakki_agent_api::B0Services> {
        self.0.b0()
    }
    pub fn b3(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB3> {
        self.0.b3()
    }
    pub fn b4(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB4> {
        self.0.b4()
    }
    pub fn b5(&self) -> Arc<dyn iyakki_agent_api::ServicesFacetB5> {
        self.0.b5()
    }
    pub fn voicedesk_facet(&self) -> Arc<dyn iyakki_agent_api::VoiceDeskFacet> {
        self.0.voicedesk_facet()
    }
    pub fn extagent_facet(&self) -> Arc<dyn iyakki_agent_api::ExtAgentFacet> {
        self.0.extagent_facet()
    }
    pub fn tasks_facet(&self) -> Arc<dyn iyakki_agent_api::TasksFacet> {
        self.0.tasks_facet()
    }
    pub fn flows_facet(&self) -> Arc<dyn iyakki_agent_api::FlowsFacet> {
        self.0.flows_facet()
    }
    pub fn devwatch(&self) -> Arc<dyn iyakki_agent_api::DevWatchApi> {
        self.0.devwatch()
    }
    pub fn browser(&self) -> Arc<dyn iyakki_agent_api::BrowserStateApi> {
        self.0.browser()
    }
    pub fn browser_consent(&self) -> Arc<dyn iyakki_agent_api::ConsentApi> {
        self.0.browser_consent()
    }
    pub fn browser_jobs(&self) -> Arc<dyn iyakki_agent_api::BrowserJobsApi> {
        self.0.browser_jobs()
    }
    pub fn screen(&self) -> Arc<dyn iyakki_agent_api::ScreenCaptureApi> {
        self.0.screen()
    }
    pub fn camera(&self) -> Arc<dyn iyakki_agent_api::CameraHubApi> {
        self.0.camera()
    }
    pub fn sessions(&self) -> Arc<dyn iyakki_agent_api::SessionApi> {
        self.0.sessions()
    }
    pub fn skills(&self) -> Arc<dyn iyakki_agent_api::SkillApi> {
        self.0.skills()
    }
    pub fn runs(&self) -> Arc<dyn iyakki_agent_api::RunApi> {
        self.0.runs()
    }
    pub fn mcp(&self) -> &dyn iyakki_agent_api::McpApi {
        self.0.mcp()
    }
    pub fn packages(&self) -> Arc<dyn iyakki_agent_api::PackageApi> {
        self.0.packages()
    }
    pub fn jobs(&self) -> Arc<dyn iyakki_agent_api::JobApi> {
        self.0.jobs()
    }
    pub fn radio(&self) -> Arc<dyn iyakki_agent_api::RadioApi> {
        self.0.radio()
    }
    pub fn devtools(&self) -> Arc<dyn iyakki_agent_api::DevToolsApi> {
        self.0.devtools()
    }
    pub fn quick_upstream(&self) -> Arc<dyn iyakki_proxy::Upstream> {
        self.0.quick_upstream()
    }
    pub fn page_snapshot_of(&self, user: &str) -> Option<iyakki_shared::webtools::PageSnapshot> {
        self.0.page_snapshot_of(user)
    }
    pub fn set_page_snapshot(&self, user: &str, snap: Option<iyakki_shared::webtools::PageSnapshot>) {
        self.0.set_page_snapshot(user, snap)
    }
    pub fn set_streamer(&self, s: Arc<dyn iyakki_proxy::Streamer>) {
        self.0.set_streamer(s)
    }
    pub fn streamer(&self) -> Option<Arc<dyn iyakki_proxy::Streamer>> {
        self.0.streamer()
    }
    pub fn session_workdir(&self, user: &str, session_id: &str) -> Result<std::path::PathBuf, String> {
        self.0.session_workdir(user, session_id)
    }
    pub fn session_files(&self, user: &str, id: &str) -> usize {
        self.0.session_files(user, id)
    }
    pub fn set_voice_mic(&self, id: &str) -> Result<(), String> {
        self.0.set_voice_mic(id)
    }
    pub fn chat_backend_for(&self, choice: iyakki_shared::settings::ModelChoice) -> Arc<dyn iyakki_shared::chat::ChatBackend> {
        self.0.chat_backend_for(choice)
    }
    pub fn platform_handles(&self) -> iyakki_agent_api::PlatformHandles {
        self.0.platform_handles()
    }
    pub fn clis(&self) -> Arc<dyn iyakki_agent_api::CliApi> {
        self.0.clis()
    }
    pub fn ollama(&self) -> Arc<dyn iyakki_agent_api::OllamaApi> {
        self.0.ollama()
    }
    pub fn sandbox_cluster(&self) -> Arc<dyn iyakki_agent_api::SandboxCluster> {
        self.0.sandbox_cluster()
    }
    pub fn fleet(&self) -> Arc<dyn iyakki_agent_api::FleetApi> {
        self.0.fleet()
    }
    pub fn k3sdev(&self) -> Arc<dyn iyakki_agent_api::DevCluster> {
        self.0.k3sdev()
    }
    pub fn git_kit(&self) -> Arc<dyn iyakki_agent_api::GitKit> {
        self.0.git_kit()
    }
    pub fn chat_backend(&self) -> Arc<dyn iyakki_shared::chat::ChatBackend> {
        self.0.chat_backend()
    }
    pub fn task_tools_maker(&self) -> Arc<dyn Fn(iyakki_sec::policy::Policy, Option<String>, Option<std::path::PathBuf>) -> Arc<dyn iyakki_shared::agent::Tools> + Send + Sync> {
        self.0.task_tools_maker()
    }
    pub fn fleet_attach(&self, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, mgr: Arc<dyn iyakki_agent_api::TaskMgr>, root: &std::path::Path, test: &str) {
        self.0.fleet_attach(audit, mgr, root, test)
    }
    pub fn fleet_members_src(&self) -> Arc<dyn Fn() -> Vec<(String, bool)> + Send + Sync> {
        self.0.fleet_members_src()
    }
    pub fn fleet_conflicts_src(&self) -> Arc<dyn Fn() -> Vec<String> + Send + Sync> {
        self.0.fleet_conflicts_src()
    }
    pub fn fleet_settle_src(&self) -> Arc<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync> {
        self.0.fleet_settle_src()
    }
    pub fn dev_deploy(&self) -> Arc<dyn iyakki_agent_api::DevDeployFacet> {
        self.0.dev_deploy()
    }
    pub fn router_plan_rows(&self, user: &str) -> Vec<(String, String, Vec<String>, &'static str, Option<String>)> {
        self.0.router_plan_rows(user)
    }
    pub fn git_keys_for(&self, user: &str, audit: iyakki_shared::gitkeys::AuditFn, session: Arc<iyakki_shared::gitkeys::Session>) -> iyakki_shared::gitkeys::GitKeys {
        self.0.git_keys_for(user, audit, session)
    }
    pub fn platform_for(&self, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn iyakki_agent_api::PlatformApi> {
        self.0.platform_for(user, audit)
    }
    pub fn settings(&self) -> iyakki_agent_api::SettingsRef {
        self.0.settings()
    }
    pub fn inbox(&self) -> Arc<dyn iyakki_agent_api::InboxApi> {
        self.0.inbox()
    }
    pub fn calendar(&self) -> Arc<dyn iyakki_agent_api::CalendarApi> {
        self.0.calendar()
    }
    pub fn study(&self) -> Arc<dyn iyakki_agent_api::StudyApi> {
        self.0.study()
    }
    pub fn study_calendar(&self) -> Arc<dyn iyakki_agent_api::StudyCalendarApi> {
        self.0.study_calendar()
    }
    pub fn secrets(&self) -> &iyakki_shared::vault::Secrets {
        self.0.secrets()
    }
    pub fn secrets_api(&self) -> Arc<dyn iyakki_agent_api::member_stores::SecretsApi> {
        self.0.secrets_api()
    }
    pub fn kb(&self) -> Arc<dyn iyakki_agent_api::KnowledgeBaseApi> {
        self.0.kb()
    }
    pub fn kb_source(&self) -> Arc<dyn iyakki_memx::kb::KbSource> {
        self.0.kb_source()
    }
    pub fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings {
        self.0.voice_settings()
    }
    pub fn sound_settings(&self) -> iyakki_core_api::soundtypes::SoundSettings {
        self.0.sound_settings()
    }
    pub fn agents_cfg(&self) -> iyakki_shared::extagentcfg::AgentsCfg {
        self.0.agents_cfg()
    }
    pub fn ext_status(&self) -> Arc<dyn iyakki_agent_api::ExtStatusApi> {
        self.0.ext_status()
    }
    pub fn host_tts(&self) -> Arc<dyn iyakki_agent_api::HostTtsApi> {
        self.0.host_tts()
    }
    pub fn ai(&self) -> Arc<dyn iyakki_agent_api::AiRead> {
        self.0.ai()
    }
    pub fn vault(&self) -> Arc<dyn iyakki_agent_api::VaultRead> {
        self.0.vault()
    }
    pub fn notify(&self, user: &str, kind: iyakki_shared::inbox::Kind, title: &str, body: &str, link: Option<iyakki_shared::inbox::Link>) -> Result<(), String> {
        self.0.notify(user, kind, title, body, link)
    }
    pub fn secret_requests(&self) -> Arc<dyn iyakki_agent_api::SecretRequestsApi> {
        self.0.secret_requests()
    }
    pub fn usage(&self) -> Arc<dyn iyakki_agent_api::UsageLogApi> {
        self.0.usage()
    }
    pub fn pendingapi(&self) -> Arc<dyn iyakki_agent_api::pending::AgentPending> {
        self.0.pendingapi()
    }
    pub fn storeapi(&self) -> Arc<dyn iyakki_agent_api::StoreFacets> {
        self.0.storeapi()
    }
}

impl From<RunCx> for AppCx {
    fn from(c: RunCx) -> AppCx {
        AppCx(c)
    }
}

impl iyakki_chatrun::apps::chat_port::AgentHelpers for AppCx {
    fn agent(&self) -> Arc<dyn iyakki_agent_api::AgentApi> {
        self.0.agent.clone()
    }
}

impl iyakki_chatrun::apps::chat_port::UserData for AppCx {
    fn acting_user(&self) -> &str {
        self.0.acting_user()
    }
    fn data_root(&self) -> &std::path::Path {
        self.0.data_root()
    }
    fn acting_policy(&self) -> &iyakki_sec::policy::Policy {
        self.0.acting_policy()
    }
    fn record_audit(&self, action: &str, subject: &str) {
        self.0.record_audit(action, subject)
    }
    fn core_handle(&self) -> Arc<dyn iyakki_core_api::Core> {
        self.0.core_handle()
    }
    fn vault_handle(&self) -> Arc<dyn iyakki_agent_api::VaultRead> {
        self.0.vault_handle()
    }
    fn web_for_user(&self) -> Arc<dyn iyakki_web::Fetch> {
        self.0.web_for_user()
    }
}

/// F-SHELL-68: what leaving a tile would lose, as `App::unsaved_work` answers it; the shell's Close card says `what` and offers Save only when
/// `can_save`. `what` starts with a capital and names the thing ("The note you are writing"); the card adds "is not saved yet.".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub what: String,
    pub can_save: bool,
}

pub trait App {
    fn title(&self) -> &'static str;
    /// The page or tab that is showing, when the app has them (developer mode's `iyakki dev state` tells it).
    fn page(&self) -> String {
        String::new()
    }
    /// The title of a dialog or question drawn over this tile right now (a file picker, a form, a confirmation), or `None`. The screen
    /// reader says it once when it opens (F-A11Y-02).
    fn dialog_title(&self) -> Option<String> {
        None
    }
    fn icon(&self) -> Icon;
    fn accent(&self) -> [u8; 4];
    /// True for the screen that stands in for an app whose core object this program is not given (`unserved::UnservedApp`).
    fn is_unserved(&self) -> bool {
        false
    }
    /// One-line key help shown in the header.
    fn hint(&self) -> String;
    /// Every key and click this screen understands, one per line, for the F1 help popup. By default the header
    /// hint split into its parts.
    fn help(&self) -> Vec<String> {
        self.hint().split(" · ").map(str::to_string).collect()
    }
    fn handle(&mut self, ev: &Event, cx: &AppCx) -> Flow;
    /// The screen is about to lock and the person's protected browser data is sealed with it: an app that holds a web engine on that data
    /// lets it go first (F-VAULT-08, KI-742). The default does nothing.
    fn on_lock(&mut self, _cx: &AppCx) {}
    /// The chat tools this open app offers to the person's assistant, with the app's id (an SDK app that writes `tool_specs`; F-SDK-2480). The shell tells the
    /// core, which lists them with the id in front of each name. The default offers none.
    fn app_tools(&self) -> Vec<(&'static str, iyakki_ui_sdk::assistant::ToolSpec)> {
        Vec::new()
    }
    /// Run one of the tools of [`App::app_tools`] by the app's own name; the answer is a sentence.
    fn run_app_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        Err(format!("this app has no tool {tool}"))
    }
    /// Display-list mode (F-SDK-29): the app written against the UI SDK as the first frame of a pane `w` by `h` logical units, as display list
    /// text, for a client that draws it itself. `None` (the default) for every app that is not an SDK app.
    fn list_frame(&mut self, _w: f32, _h: f32, _cx: &AppCx) -> Option<String> {
        None
    }
    /// Display-list mode: apply a batch of the SDK's input lines and answer the next frame and whether the person left the app (`Back`). `None`
    /// (the default) for an app that is not an SDK app; `Some(Err(why))` for a bad batch (nothing applied).
    fn list_apply(&mut self, _batch: &str, _cx: &AppCx) -> Option<Result<(String, bool), String>> {
        None
    }
    /// Asked when the person clicks Back: false keeps the app open (it may be asking something first, and then returns
    /// `Flow::Back` itself when the answer is yes).
    fn leave_guard(&mut self, _cx: &AppCx) -> bool {
        true
    }
    /// F-SHELL-68: what the person would lose by leaving this tile now (a form with typed text, a running job), or `None` when nothing. The
    /// shell then opens ONE Close card (Save when `can_save`, Discard, Keep working) for the header's Back, Home and the tile's own Esc,
    /// so the tile writes no question of its own. A tile that already asks through `leave_guard` keeps `None` here (nobody is asked twice).
    /// To remove: delete this method, `save_work`, `Unsaved` and the shell's `shell_closecard.rs`.
    fn unsaved_work(&self) -> Option<Unsaved> {
        None
    }
    /// F-SHELL-APPTREE: the open instances of this app for the Shift+Super switcher (the tabs of the Browser, the files of the Editor, the sessions of the
    /// Terminal, the conversations of Chat): id, title and whether closing it would lose work. The default lists none, which makes the app ONE row of the tree,
    /// so every app works as it is. An app with one instance or none is a single row; with several it is a parent.
    fn instances(&self) -> Vec<iyakki_ui_sdk::apptree::InstanceInfo> {
        Vec::new()
    }
    /// F-SHELL-APPTREE: bring the instance `id` of [`App::instances`] to the front inside this app. False (the default): the app has no such instance.
    fn focus_instance(&mut self, _id: &str, _cx: &AppCx) -> bool {
        false
    }
    /// F-SHELL-APPTREE: close the instance `id` of [`App::instances`] (the switcher has asked about unsaved work already). False (the default): not closed.
    fn close_instance(&mut self, _id: &str, _cx: &AppCx) -> bool {
        false
    }
    /// F-SHELL-APPTREE: this screen shows secrets right now (a password or key field, a vault, a private window): the switcher draws a lock instead of its
    /// picture and no picture is kept. The built-in tiles answer false while nothing secret is on them; an app that is not one of the built-in tiles is private to the
    /// switcher whatever it answers (`iyakki_ui_sdk::apppreview::PreviewPolicy`).
    fn preview_private(&self) -> bool {
        false
    }
    /// F-SHELL-69: the tile has sub-pages and its own Esc goes up one level inside it and leaves only from the top. True makes the header's Back (and
    /// a pane's Back) deliver that Esc first, so Back means "up one level" everywhere and leaves the tile from the top level only. The default
    /// (false) leaves at once. To remove: delete this method and `back_steps_up_first` in `shell_volbar.rs`.
    fn back_steps_up(&self) -> bool {
        false
    }
    /// F-SHELL-68: save what `unsaved_work` named (the card's Save). An error keeps the tile open and is said to the person; the default
    /// cannot save, which a tile also says by `can_save: false`.
    fn save_work(&mut self, _cx: &AppCx) -> Result<(), String> {
        Err("This screen cannot save for you.".into())
    }
    /// A smooth scroll step of `px` pixels of a nominal screen (positive = up; [`crate::scrolleng::NOTCH_PX`] is one wheel click) while
    /// nothing is drawn over this app. True when something under the pointer scrolled by it; false (the default) makes the shell send
    /// whole [`Event::Scroll`] notches instead, which every app understands.
    fn scroll_px(&mut self, _px: i32, _cx: &AppCx) -> bool {
        false
    }
    /// The app wants F12 for itself (the browser's Developer tools) instead of the shell's screenshot key. The shell checks this
    /// before it starts a screenshot; Print Screen still takes one. The default says no.
    fn claims_f12(&self) -> bool {
        false
    }
    /// The app shows another computer's program and wants Alt+key as a key of its own (`Key::Alt`), not as the plain letter. Default: no.
    fn wants_alt(&self) -> bool {
        false
    }
    /// F-SDK-9947: the app takes Ctrl+Tab as its second keyboard-walk key (an SDK app that opted in): the key reader then makes `Key::CtrlTab` for it. Default: no.
    fn wants_walk(&self) -> bool {
        false
    }
    /// The app draws its own smooth pictures and wants the wheel's raw clicks: the shell's wheel steps are not eased for it. No tile does
    /// now (the browser's engine takes the shell's eased steps as precise deltas, so it feels like the other tiles).
    fn scroll_raw(&self) -> bool {
        false
    }
    /// A media key (play/pause, next, previous, stop) pressed while this app is open: true when the app took it. The shell does
    /// the rest (the radio keeps playing in the background, so it answers the keys when no app does).
    fn media_key(&mut self, _k: crate::fnkeys::FnKey, _cx: &AppCx) -> bool {
        false
    }
    /// An app the shell should open next (the INBOX opens the app a notification points to): its id and the item in it.
    fn take_request(&mut self) -> Option<(String, String)> {
        None
    }
    /// Something the person is watching or listening to goes on in this app (a story being read aloud): the screen stays on
    /// (`shell_saver.rs`). The default says no.
    fn keeps_screen_on(&self) -> bool {
        false
    }
    /// What this app says about itself while it is open (F-LAUNCH-09): the chip and badge on its icon, the line under its name and, when a
    /// person is needed, a row on the machine page. The core says the same for an app that is not open (`iyakki_core_api::AppStatuses`);
    /// when both exist the open app's own word wins. The default says nothing: the icon then shows the app's static line.
    fn status(&self, _cx: &AppCx) -> Option<iyakki_core_api::AppStatus> {
        None
    }
    /// For the Touch Bar's AI strip: (an agent run is going, a tool call waits for a decision). Only the chat knows.
    fn touchbar_state(&self) -> (bool, bool) {
        (false, false)
    }
    /// This app wants another app opened on one thing (`settings`, `tab:models`): taken by the shell once.
    fn take_jump(&mut self) -> Option<(String, String)> {
        None
    }
    /// The shell's pane manager says where the app is drawn (the pane and the desktop view it is in), asked before every `render`. An SDK app
    /// hands it to its host; every other app ignores it. The default does nothing.
    fn place(&mut self, _w: f32, _h: f32, _view: &str, _index: usize, _count: usize) {}
    /// The app handles the finger's own gestures (drag, swipe, long press; `UiApp::wants_touch` of an SDK app): the shell then gives it
    /// [`Event::Touch`] for the finger of a touch screen, beside the mouse events the finger makes. The default says no.
    fn wants_touch(&self) -> bool {
        false
    }
    /// KI-41400: the app takes a drag of the mouse's primary button as the drag of a finger (`UiApp::wants_mouse_drag`): the shell then tells it
    /// [`Event::Touch`] down where the button went down, moves, and up where it was let go, once the pointer has travelled a few pixels; a press
    /// and release without travel stays the click. The default says no.
    fn wants_mouse_drag(&self) -> bool {
        false
    }
    /// KI-35600: the app wants the right button at this place of the screen for itself (the picture of a remote program: `UiApp::wants_pointer` over its
    /// `Image` region): the shell then gives it [`Event::MouseRight`] and opens none of its own menu. The default says no.
    fn owns_right_click(&self, _x: i32, _y: i32) -> bool {
        false
    }
    /// Move the app's own clock on by `ms` without waiting (tests: a long press needs half a second of the app's clock). The default does nothing.
    fn advance_clock(&mut self, _ms: u64) {}
    /// A long press was made by a finger in this app since the last call (and forget it): the shell then does not open its own long-press
    /// menu or click for that touch, so the app's menu is not covered by a second one. The default says no.
    fn take_long_press(&mut self) -> bool {
        false
    }
    /// A text field of this app has the focus and wants typing now (an SDK app's `UiApp::wants_keyboard`): the shell then offers its
    /// on-screen keyboard like it does for its own text fields. The default says no.
    fn wants_keyboard(&self) -> bool {
        false
    }
    /// The shell opened this app because another one asked for a particular thing in it (`platform:private-store` in Settings).
    fn open_item(&mut self, _item: &str, _cx: &AppCx) {}
    /// What this app holds that a restart of the shell can put back through [`App::open_item`] (the path of the file an editor has open):
    /// plain text, never a secret or typed text. Kept in the resume ticket of a developer machine (F-SHELL-65). The default holds nothing.
    fn resume_item(&self) -> Option<String> {
        None
    }
    /// Something changed on screen without a key or click (a frame arrived from an embedded engine): the shell draws again.
    /// Asked after every heartbeat; true once per change.
    fn wants_redraw(&mut self) -> bool {
        false
    }
    /// Like [`App::wants_redraw`], but says how much: an app whose live picture is a rectangle of the screen (the browser's full
    /// engine) answers `Live` when only that picture changed, so the shell can paint just it ([`App::live_draw`]) instead of the
    /// whole scene. The default is `Full` whenever `wants_redraw` says so.
    fn redraw_kind(&mut self) -> browser_full::Redraw {
        if self.wants_redraw() {
            browser_full::Redraw::Full
        } else {
            browser_full::Redraw::None
        }
    }
    /// Paint only the changed live picture over the scene drawn last (after `redraw_kind` said `Live`, and only when the shell
    /// knows nothing else on screen changed or overlaps it). Returns the screen rectangle `(x, y, w, h)` written; `None` makes
    /// the shell draw the whole scene instead.
    fn live_draw(&mut self, _g: &mut Gfx) -> Option<(i32, i32, i32, i32)> {
        None
    }
    /// The rectangles `(x, y, w, h)` the last [`App::live_draw`] painted, when it painted several small ones (the screen write
    /// then copies only these, not whole rows). Empty: just the one rectangle `live_draw` returned.
    fn live_rects(&self) -> Vec<(i32, i32, i32, i32)> {
        Vec::new()
    }
    /// How rarely (ms) the shell has to draw the whole scene while this app paints live; the shell draws it at least every 100 ms
    /// otherwise. An app that checks itself what else changed on screen may ask for longer.
    fn live_full_every_ms(&self) -> u64 {
        100
    }
    /// How often (ms) the shell has to draw the whole scene while nothing in this app moves (no overlay is open, the pointer is
    /// below the header). The default is the shell's 100 ms safety net; an app whose screen only changes on events may ask for more.
    fn idle_redraw_ms(&self) -> u64 {
        100
    }
    /// True while the app wants to be asked between the 33 ms heartbeats whether something changed (the word being read aloud):
    /// the backend then wakes every few ms and calls [`App::poll_redraw_due`], so a change is on screen within a few ms.
    fn wants_fast_poll(&self) -> bool {
        false
    }
    /// Asked between heartbeats while [`App::wants_fast_poll`]: true once when something changed that needs a frame now.
    fn poll_redraw_due(&mut self) -> bool {
        false
    }
    /// The pointer shape the app wants at (x, y) when the shell's own hit regions have no opinion (an embedded engine
    /// draws its own page and knows what is under the pointer).
    fn pointer_hint(&self, _x: i32, _y: i32) -> Option<crate::ui::Pointer> {
        None
    }
    /// Files are being dragged over the window or left it (window mode): true when the app draws its own overlay naming where a drop goes (the
    /// shell then draws none). The default draws nothing and answers false.
    fn drag_hover(&mut self, _on: bool) -> bool {
        false
    }
    /// Files or folders dropped on the window (window mode only): what this app wants done with them.
    fn on_drop(&mut self, _paths: &[std::path::PathBuf], _cx: &AppCx) -> DropAction {
        DropAction::Uploads
    }
    /// A file the app wants saved on the host computer (window mode): its suggested name and bytes. The shell shows the save
    /// dialog (rooted at the host home or a writable shared folder; nothing is replaced silently).
    fn take_host_save(&mut self) -> Option<(String, Vec<u8>)> {
        None
    }
    /// The app asks for the options of one shared host folder (convert to a copy, stop sharing, ...): its name.
    fn take_host_mount_menu(&mut self) -> Option<String> {
        None
    }
    /// The files a drop brought in (copied into the destination the app asked for), or empty after a folder was shared.
    fn dropped_done(&mut self, _files: &[std::path::PathBuf], _cx: &AppCx) {}
    /// Entries the app adds to the right-click menu at (x, y) (the shell adds Cut / Copy / Paste / Select all over a text
    /// field and always ends with "Clipboard history…"). Entries with the ids `copy`, `cut`, `paste` and `selall` are
    /// carried out by the shell as Ctrl+C / X / V / A sent to the app; any other id comes back through [`App::context_pick`].
    fn context_items(&mut self, _x: i32, _y: i32) -> Vec<crate::ctxmenu::Item> {
        Vec::new()
    }
    /// An entry the app added to the context menu was chosen.
    fn context_pick(&mut self, _id: &str, _cx: &AppCx) -> Flow {
        Flow::Stay
    }
    /// What the tile holds after being handed an item by another tile: EDIT the open files, MEDIA the queue and its place, DATA the
    /// table path (tests of the hand-over at shell level; every other app: nothing).
    #[cfg(any(test, feature = "testing"))]
    fn probe(&self) -> String {
        String::new()
    }
    /// The address of the list link that has the keyboard focus (browser tests).
    #[cfg(any(test, feature = "testing"))]
    fn probe_link(&self) -> Option<String> {
        None
    }
    /// A custom app answers with itself so the shell's tests can look inside (every other app: nothing).
    #[cfg(any(test, feature = "testing"))]
    fn as_any_tile(&mut self) -> Option<&mut tile::TileApp> {
        None
    }
    /// A `wasm` tile answers with the words it drew, or why it does not run (every other app: nothing).
    #[cfg(any(test, feature = "testing"))]
    fn wasm_tile_text(&mut self) -> String {
        String::new()
    }
    /// One more handle to the same instance when this app is shared between desktop views (F-VIEW-02, [`shared_app::SharedApp`]); `None` for
    /// an app that is not shared (the default).
    fn share_handle(&self) -> Option<Box<dyn App>> {
        None
    }
    /// Draw into `area` (below the header). `tick` advances ~30 times a second.
    fn render(&mut self, g: &mut Gfx, area: R, s: f32, cx: &AppCx, tick: u64);
}

pub use iyakki_uikit::scrolllog::{ScrollLog, LOG_AREA};

pub use iyakki_uikit::blink::{blink, caret_allowed, with_caret};

#[cfg(test)]
mod browser_compat_probe;
#[cfg(test)]
mod disks_tile_tests;
#[cfg(test)]
mod disks_sdk_tests;
#[cfg(test)]
mod pdf_sdk_tests;
#[cfg(test)]
mod checkup_tests;
#[cfg(test)]
mod doctor_tests;
#[cfg(test)]
mod idle_net_tests;
#[cfg(test)]
mod doctor_manual_tests;
#[cfg(test)]
mod linuxwin_tests;
#[cfg(test)]
mod ide_tests;
#[cfg(test)]
mod ide_more_fake_tests;
#[cfg(any(test, feature = "testing"))]
pub(crate) mod ide_fakeprobe_tests;
#[cfg(test)]
mod jobs_screens_tests;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod jobs_real_tests;
#[cfg(test)]
mod dash_tests;
#[cfg(test)]
mod flows_tests;
#[cfg(test)]
mod flows_jobs_tests;
#[cfg(test)]
pub(crate) mod lemonade_fake;
// pdf_live_check.rs is the helper of story_live_tests.rs; neither file is compiled since the split (iyakki-agent is no longer a dependency of this crate), so the module is not declared
#[cfg(test)]
pub(crate) mod tile_harness;

#[cfg(any(test, feature = "testing"))]
pub mod tests {
    #[cfg(test)]
    use crate::agent_handles_b2::real::RealServices as _;
    use super::*;
    use crate::accounts::AuditLog;
    use iyakki_sec::policy::{Policy, Role};

    #[derive(Default)]
    pub struct MockHost {
        pub powered_off: Mutex<Option<String>>,
        /// Whether the host says it can sleep (tests set it) and how many times `sleep` was called.
        pub sleepable: Mutex<bool>,
        pub slept: Mutex<u32>,
    }
    impl HostApi for MockHost {
        fn detect_env(&self) -> String {
            "baremetal".into()
        }
        fn net_status(&self) -> String {
            "eth0 Ethernet".into()
        }
        fn run_wasm(&self, _u: &str, _p: &Policy, _w: &[u8], _e: &str) -> Result<String, String> {
            Ok("ok".into())
        }
        fn power_off(&self) {
            *self.powered_off.lock().unwrap() = Some("off".into());
        }
        fn reboot(&self) {
            *self.powered_off.lock().unwrap() = Some("reboot".into());
        }
        fn can_sleep(&self) -> bool {
            *self.sleepable.lock().unwrap()
        }
        fn sleep(&self) {
            *self.slept.lock().unwrap() += 1;
        }
    }

    pub fn temp_dir(tag: &str) -> std::path::PathBuf {
        crate::testmem::start();
        // one folder per call (parallel tests ask for the same tags) and a short path (sockets live below it)
        (crate::testkit::kit().expect("install a test kit (iyakki_apps::testkit::install) before the first test helper").short_dir)("iyakki-shell", tag)
    }

    /// The pure-Rust fake helper of `iyakki-webview` (`iyakki-fake-webview`), built on demand: `cargo test` does not build the programs
    /// of other crates. It does not matter how the test program was started (by cargo, or run directly from its path by a flake hunt
    /// or a debugger): the profile folder is found from the program's own place (`<target>/<profile>/deps/<program>`), the build is
    /// told that target folder and profile explicitly, runs in the crate's folder with the cargo that built the tests, and says why
    /// it failed.
    pub fn fake_webview_binary() -> std::path::PathBuf {
        static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one_at_a_time = BUILD.lock().unwrap_or_else(|e| e.into_inner());
        let exe = std::env::current_exe().unwrap();
        let profile_dir = match exe.parent() {
            Some(d) if d.file_name().is_some_and(|n| n == "deps") => d.parent().unwrap().to_path_buf(),
            _ => exe.ancestors().skip(1).find(|d| d.file_name().is_some_and(|n| n == "debug" || n == "release")).expect("the profile folder (target/debug) above the test program").to_path_buf(),
        };
        let bin = profile_dir.join("iyakki-fake-webview");
        if bin.is_file() {
            return bin;
        }
        let target_dir = profile_dir.parent().expect("the target folder above the profile folder");
        let profile = profile_dir.file_name().and_then(|n| n.to_str()).unwrap_or("debug");
        let cargo = option_env!("CARGO").map(String::from).or_else(|| std::env::var("CARGO").ok()).unwrap_or_else(|| "cargo".into());
        let mut cmd = std::process::Command::new(&cargo);
        // cargo finds its compiler next to itself: the folder of the cargo that built the tests goes first on the path, so a program
        // started from a bare environment (no rustup shims on its path) still builds
        if let Some(dir) = std::path::Path::new(&cargo).parent().filter(|d| !d.as_os_str().is_empty()) {
            let mut paths = vec![dir.to_path_buf()];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            cmd.env("PATH", std::env::join_paths(paths).expect("a path"));
        }
        cmd.current_dir(env!("CARGO_MANIFEST_DIR")).args(["build", "-q", "--locked", "-p", "iyakki-webview", "--bin", "iyakki-fake-webview", "--profile", if profile == "debug" { "dev" } else { profile }]);
        cmd.arg("--target-dir").arg(target_dir);
        let out = cmd.output().expect("could not start cargo to build the fake helper");
        assert!(out.status.success() && bin.is_file(), "could not build the fake helper in {}: {}", target_dir.display(), String::from_utf8_lossy(&out.stderr));
        bin
    }

    /// An admin session (user "tester") with a store containing only that admin.
    /// Upstream that always fails: tests that need network behaviour install their own.
    pub struct Offline;
    impl iyakki_proxy::Upstream for Offline {
        fn request(&self, _m: &str, _u: &str, _h: &[(String, String)], _b: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    pub fn services_in(d: &std::path::Path, up: Arc<dyn iyakki_proxy::Upstream>) -> Arc<dyn iyakki_agent_api::ServicesHandle> {
        no_real_agents_on_path();
        (crate::testkit::kit().expect("install a test kit before the first test helper").open_services)(&d.join("svc"), up.clone(), up).unwrap()
    }

    /// Hermetic tests: a developer PC that has the real `claude` or `copilot` on its PATH must not change what a test sees (the
    /// sign-in refresh would find the real program and its real account). Once per test process, a folder with two stand-ins that
    /// fail at once ("not installed", as on a clean machine) goes first on the PATH. A test that wants an agent sets its own command
    /// or puts a fake in the CLI tile's folder; those are used by their full path.
    fn no_real_agents_on_path() {
        use std::os::unix::fs::PermissionsExt;
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // the agent crate is not compiled as a test here, so its `cfg!(test)` guard is off: say it with the variable instead, or
            // a developer's real ~/Flows (a flow named A) shows up in the shell's screens and tests could write to the real home
            std::env::set_var("IYAKKI_NO_HOST_HOME", "1");
            let d = std::env::temp_dir().join(format!("iyakki-test-no-agents-{}", std::process::id()));
            if std::fs::create_dir_all(&d).is_err() {
                return;
            }
            for n in ["claude", "copilot"] {
                let f = d.join(n);
                if std::fs::write(&f, "#!/bin/sh\nexit 127\n").is_ok() {
                    let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755));
                }
            }
            let mut dirs = vec![d];
            dirs.extend(std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default());
            if let Ok(p) = std::env::join_paths(dirs) {
                std::env::set_var("PATH", p);
            }
        });
    }

    pub fn cx_with_admin_store(tag: &str) -> AppCx {
        cx_with_admin_store_chat(tag, Arc::new(iyakki_shared::chat::Unconfigured))
    }

    /// The same, with a chat backend of the test's own (what the model says is scripted).
    pub fn cx_with_admin_store_chat(tag: &str, chat: Arc<dyn iyakki_chat_model::ChatBackend>) -> AppCx {
        let d = temp_dir(tag);
        let mut store = UserStore::open(&d.join("users.json")).unwrap();
        store.create_first_admin("root", "rootpass12").unwrap();
        let services = services_in(&d, Arc::new(Offline));
        let store = crate::accounts::UsersRef::of_store(&Arc::new(Mutex::new(store)));
        AppCx::from(RunCx {
            session: Session { user: "root".into(), role: Role::Admin, policy: Role::Admin.template() },
            host: Arc::new(MockHost::default()),
            cfg: AiConfig::parse("").unwrap(),
            chat,
            audit: Arc::new(AuditLog::new(&d.join("audit.log"))),
            store: store.clone(),
            mcp_servers: vec![],
            // the real handle over the test's services: the existing tests still see the process-wide mixer
            core: (crate::testkit::kit().expect("install a test kit").core)(&services, Arc::new(StorePolicies(store))),
            agent: (crate::testkit::kit().expect("install a test kit").agent)(),
            store_facets: None,
            services,
            web: Arc::new(iyakki_web::fetch::NoNetwork),
            os: Arc::new(iyakki_core_fake::FakeOs::new()),
        })
    }

    /// The read accessors of the context (alpha.6 split F) reach the real stores of the services, not a copy or a default: the same object, and a write
    /// through one is read through the other.
    #[test]
    fn the_context_read_accessors_are_the_real_stores_not_defaults() {
        let cx = cx_with_admin_store("cx-read-facets");
        // split H: the handle the context holds is the agent's real `Services` (never a fake default: KI-1010), and the accessors of the context read the
        // same objects through it as the concrete type does
        assert!(cx.services.is_real(), "AppCx::services is not the real implementation");
        let real = cx.services.real(); // panics unless the handle is the agent's Services

        cx.settings().lock().unwrap().update(|s| s.tool_log_days = 123).unwrap();
        assert_eq!(real.settings.lock().unwrap().get().tool_log_days, 123, "settings are not the real store");
        cx.kb().add_document("selftest", "t", "t", "the knowledge base is the real store", Default::default()).unwrap();
        assert_eq!(real.kb.lock().unwrap().docs("selftest").len(), 1, "the knowledge base is not the real store");
        assert!(std::ptr::eq(Arc::as_ptr(&cx.devwatch()) as *const u8, Arc::as_ptr(&real.devwatch) as *const u8), "the device watch is not the real one");
        assert!(std::ptr::eq(Arc::as_ptr(&cx.browser()) as *const u8, Arc::as_ptr(&real.browser) as *const u8) && std::ptr::eq(Arc::as_ptr(&cx.screen()) as *const u8, Arc::as_ptr(&real.screen) as *const u8) && std::ptr::eq(Arc::as_ptr(&cx.camera()) as *const u8, Arc::as_ptr(&real.camera) as *const u8));
        assert!(std::ptr::eq(Arc::as_ptr(&cx.devtools()) as *const u8, Arc::as_ptr(&real.devtools) as *const u8));
        assert!(std::ptr::eq(cx.services.dir(), real.dir()), "the data folder is not the real one");
        let (a, b): (Arc<dyn iyakki_agent_api::SessionApi>, Arc<dyn iyakki_agent_api::SessionApi>) = (cx.sessions(), real.sessions.clone());
        assert!(std::ptr::eq(Arc::as_ptr(&a) as *const u8, Arc::as_ptr(&b) as *const u8), "the sessions are not the real store");
        assert!(Arc::ptr_eq(&cx.inbox(), &cx.services.inbox()));
        assert!(Arc::ptr_eq(&cx.calendar(), &cx.services.calendar()));
        assert!(Arc::ptr_eq(&cx.study(), &cx.services.study()));
        assert!(std::ptr::eq(cx.secrets(), cx.services.secrets()));
        assert_eq!(cx.settings().lock().unwrap().get(), cx.services.settings().lock().unwrap().get());
        assert_eq!(cx.kb().namespaces(), cx.services.kb().namespaces());
        assert!(cx.ext_status().get("none").is_none());
        cx.settings().lock().unwrap().update(|s| s.voice.mic = "sweep-mic".into()).unwrap();
        assert_eq!(cx.services.voice_settings().mic, "sweep-mic");
        assert_eq!(cx.voice_settings().mic, "sweep-mic");
        // split G: the usage log and the secret requests are the same objects; the facets write through to the real stores
        assert!(Arc::ptr_eq(&cx.usage(), &cx.services.usage()));
        assert!(Arc::ptr_eq(&cx.secret_requests(), &cx.services.secret_requests()));
        cx.ai().usage_record("root", "p", "m", 3, 4);
        assert_eq!(cx.services.usage().entries(Some("root")).iter().map(|e| e.input + e.output).sum::<u64>(), 7);
        cx.ai().ext_session_set("chat1", "claude-code", "vendor-9");
        assert_eq!(cx.services.real().ext_sessions.get("chat1", "claude-code").as_deref(), Some("vendor-9"));
        assert!(!cx.host_tts().is_enabled() || cx.services.host_tts().is_enabled());
        cx.host_tts().configure(iyakki_shared::hostengines::Env { path: String::new(), os: iyakki_shared::hostengines::Os::Linux, piper_dirs: vec![] });
        assert!(cx.services.host_tts().is_enabled(), "the speech-engine facet is the real HostTts");
        assert_eq!(cx.vault().user_vault_unlocked("nobody"), cx.services.user_vault_unlocked("nobody"));
        assert!(matches!(cx.vault().system_names(), Err(iyakki_shared::vault::VaultError::Locked)) == cx.services.real().system_names().is_err());
    }

    #[test]
    fn a_tile_reads_the_machine_through_cx_os_and_a_test_gets_the_fake_one() {
        let cx = cx_with_admin_store("cx-os");
        assert_eq!(cx.os.sysinfo().product_name().unwrap(), "Test Machine");
        assert_eq!(cx.os.sysinfo().cpu_count().unwrap(), 4);
    }

    /// Point HOME at a fresh temporary folder for the whole test process, so tests that open the FLOWS environment of an account
    /// (`FlowEnv::open`) keep their flows out of the developer's own home. Safe to call from any test.
    pub fn isolated_home() {
        static HOME: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        HOME.get_or_init(|| {
            let d = std::env::temp_dir().join(format!("iyakki-test-home-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&d);
            std::env::set_var("HOME", &d);
        });
    }

    pub fn cx_with_backend(tag: &str, backend: impl ChatBackend + 'static) -> (AppCx, std::path::PathBuf) {
        let mut cx = cx_with_admin_store(tag);
        cx.session.user = "tester".into();
        // the core reads a person's policy from the accounts (F-SDK-1300): the person of these tests is an administrator account there too
        let _ = iyakki_agent_api::AccountsApi::create_user(&iyakki_agent_api::UsersAsApi(cx.store.clone()), &cx.session, "tester", "testerpass12", Role::Admin);
        cx.chat = Arc::new(backend);
        let d = temp_dir(&format!("{tag}-x"));
        cx.audit = Arc::new(AuditLog::new(&d.join("audit.log")));
        (cx, d)
    }
}


/// The engine of Settings -> Voice as a direct voice (an engine of this computer that speaks by itself), `None` for any other.
pub(crate) fn direct_voice(agent: &dyn iyakki_agent_api::AgentApi, e: &iyakki_shared::voice::SpeechEngine) -> Option<std::sync::Arc<dyn iyakki_agent_api::DirectVoice>> {
    match e {
        iyakki_shared::voice::SpeechEngine::Host { engine, program, voice } => agent.host_engines().direct(engine, program.as_deref(), voice.as_deref()),
        _ => None,
    }
}

/// The engine speaks by itself (no sound file is made).
pub(crate) fn speaks_directly(e: &iyakki_shared::voice::SpeechEngine) -> bool {
    matches!(e, iyakki_shared::voice::SpeechEngine::Host { engine, .. } if iyakki_shared::hostengines::Kind::from_id(engine).is_some_and(iyakki_shared::hostengines::Kind::can_speak))
}

/// "Save audio" works with this engine.
pub(crate) fn can_save_audio(e: &iyakki_shared::voice::SpeechEngine) -> bool {
    match e {
        iyakki_shared::voice::SpeechEngine::Host { engine, .. } => iyakki_shared::hostengines::Kind::from_id(engine).is_some_and(iyakki_shared::hostengines::Kind::can_file),
        iyakki_shared::voice::SpeechEngine::Browser => false,
        _ => true,
    }
}
