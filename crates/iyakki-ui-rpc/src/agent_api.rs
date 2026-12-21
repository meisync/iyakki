//! The agent facade (`iyakki_agent_api::AgentApi`, the process-wide `iyakki_apps::agent()`) as the UI program sees it over the core's socket
//! (F-SPLIT-03, D-SPLIT-03-QUIET): the three traits the core serves as roots (`AgentDisplay`, `AgentFiles`, `AgentStore`) are remote objects; every other
//! trait of the facade answers with its own default, which is "this core does not serve this call" or a quiet value. The handle says it is real only
//! while the core answers a call on the files root (KI-1010: a handle that is not real is never taken for the machine).

use std::sync::Arc;

use iyakki_agent_api::{
    AgentChat, AgentCluster, AgentDisplay, AgentFacets, AgentFacetsB1, AgentFacetsB2, AgentFacetsB3, AgentFacetsB4, AgentFacetsB6, AgentFacetsB7, AgentFacetsB8, AgentFacetsS6B, AgentFiles, AgentNetwork, AgentOther, AgentSettings, AgentSound,
    AgentStore, AgentVault,
};
use serde_json::json;

use crate::{RemoteAny, Rpc};

struct NoDevMode;
impl iyakki_agent_api::DevModeFacet for NoDevMode {}

/// `AgentApi` over one UI socket connection.
pub struct RemoteAgentApi {
    rpc: Rpc,
    display: Arc<dyn AgentDisplay>,
    files: Arc<dyn AgentFiles>,
    store: Arc<dyn AgentStore>,
    /// Developer mode of the core as the shell uses it (`iyakki dev input`, `iyakki dev run`, the DEV sign, shell access); the quiet defaults when the core serves none.
    devmode: Option<Arc<crate::RemoteDevMode>>,
    /// Developer mode as the Settings page uses it (`host_probe().devmode(..)`): six objects over the socket; the quiet defaults when the core serves none.
    probe: RemoteHostProbe,
    /// The facets of split bucket b0 as the program has them: only the media player is the core's (KI-1094); every other accessor answers its quiet default.
    b0: ProgramB0,
    /// The core's full web engine (`CoreWebEngine`): the data calls and the sessions of the Browser tile.
    webengine: Option<Arc<crate::RemoteWebEngine>>,
    /// The core's sign-in of the external coding agents (`CoreExtLogin`); a core that serves none is a facet that refuses in words, never the quiet default (KI-1096).
    ext_login: Arc<dyn iyakki_agent_api::ExtLoginFacet>,
    /// The Browser's graphics settings as the core serves them (`CoreWebGraphics`, KI-1097); a core that serves none refuses in words.
    web_graphics: Arc<dyn iyakki_agent_api::WebGraphicsFacet>,
    /// The address rules of the IDE's Browser tab as the core serves them (`CoreIdeBrowser`, KI-44703); an error carries the core's own sentence (the core did not give the object).
    ide_address: Result<Arc<crate::RemoteIdeBrowser>, String>,
    /// The client devices' permissions and red sign (`CoreClientMedia`, KI-1097); a core that serves none refuses in words.
    client_media: Arc<dyn iyakki_agent_api::ClientMediaFacet>,
    /// The wake word's browser-session flag (`CoreBrowserSource`, KI-1097); a core that serves none makes the wake word listen on nothing.
    browser_source: Arc<dyn iyakki_agent_api::BrowserSourceFacet>,
    /// The core's hardware firmware (the Store's firmware card); a core that serves none refuses in words (KI-1097).
    hw_firmware: Arc<dyn iyakki_agent_api::HwFirmwareFacet>,
    /// The core's GPU page; a core that serves none shows its reason on the page (KI-1097).
    gpu_page: Arc<dyn iyakki_agent_api::GpuPageFacet>,
    /// The core's sound probe (the Bluetooth sound route, the mixer state); a core that serves none answers the trait's defaults (KI-1097).
    sound_probe: Arc<dyn iyakki_agent_api::SoundProbeFacet>,
    /// The plain calls of `AgentSettings` (`CoreSettings`, KI-1097); `profilepolicy_clean_site`, `profilepolicy_reader_data_path` and `profilestore_holder_id` stay the trait defaults.
    settings: Arc<dyn AgentSettings>,
    /// The clock from the network (Settings > Time) as the core serves it (`CoreNtp`); a core that serves none refuses in words (KI-1097).
    ntp: Arc<dyn iyakki_agent_api::NtpFacet>,
    /// The core's program runner (`CoreExec`, KI-1106); a core that serves none ends every command with its reason.
    exec: Arc<dyn iyakki_agent_api::ExecFacet>,
    /// The Linux app-image tool of the "Make an image app" button (`CoreToolWraps`, F-SDK-6720); a core that serves none refuses in words.
    tool_wraps: Arc<dyn iyakki_agent_api::ToolWrapFacet>,
    /// The AI IDE's workspace lock as the core serves it (`CoreWorkspaceLocks`, KI-1097); a core that serves none gives no lock (never `Mine`).
    workspace_locks: Arc<dyn iyakki_agent_api::WorkspaceLocks>,
    /// The AI IDE's project-context instructions (`CoreContextIntent`, KI-1097); `detect` is local, a core that serves none refuses every change.
    context_intent: Arc<dyn iyakki_agent_api::ContextIntentFacet>,
    /// The voice test of Settings -> Voice (`CoreHostEngines`, KI-1097); `direct` stays quiet, a core that serves none fails the test with its reason.
    host_engines: Arc<dyn iyakki_agent_api::HostEnginesFacet>,
    /// The System tile's "My processes" (`CoreProcOwner`, KI-1097); a core that serves none gives an empty list and refuses a stop.
    proc_owner: Arc<dyn iyakki_agent_api::ProcOwnerFacet>,
    /// The machine's cameras for the CAMERAS app (`CoreCameras`, F-SDK-1442); a core that serves none gives no source.
    cameras: Arc<dyn iyakki_agent_api::CamerasFacet>,
    /// The dictation wording fix of the voice pages (`CoreDictFix`, KI-1097); a core that serves none gives no model and refuses the switch.
    dict_fix: Arc<dyn iyakki_agent_api::DictFixFacet>,
    /// Where Lemonade runs its models (`CoreLemonadeCompute`, KI-1097); a core that serves none gives the default (the GPU).
    lemonade_compute: Arc<dyn iyakki_agent_api::LemonadeComputeFacet>,
    /// The clusters panel's switch, GPU summary and GPU look (`CoreClusterRegistry`, KI-1097); a core that serves none refuses the switch and gives no summary.
    cluster_registry: Arc<dyn iyakki_agent_api::ClusterFacet>,
    /// The plain calls of the chat, server-place and red-sign pages (`CoreHelpersB4`, KI-1097); every other method stays the trait default.
    helpers_b4: Arc<dyn iyakki_agent_api::HelpersB4>,
    /// The plain calls of the access, download-list, add-on plan and router pages (`CoreHelpersB6`, KI-1097); `git_http`, `camera_feed` and `deploy_kit` stay the trait defaults.
    helpers_b6: Arc<dyn iyakki_agent_api::HelpersB6>,
    /// The reading-aloud status and speech set-ups (`CoreHelpersB7`, KI-1097); the recorders, players and `command_sink` stay the trait defaults.
    helpers_b7: Arc<dyn iyakki_agent_api::HelpersB7>,
    /// The media add-on build consent and codec policy (`CoreAvBuild`, KI-1097); a core that serves none refuses the consent in words.
    av_build: Arc<dyn iyakki_agent_api::AvBuildFacet>,
    /// The AI profile page (`CoreAiProfile`, KI-1097); a core that serves none says "this computer" and refuses nothing it cannot show.
    ai_profile: Arc<dyn iyakki_agent_api::AiProfileFacet>,
    /// The Story page's links in a reply (`CoreScene`, KI-1097); a core that serves none asks for no picture and refuses a fetch with its reason.
    scene: Arc<dyn iyakki_agent_api::SceneFacet>,
    /// The story reader (`CoreStoryReader`, F-SDK-6710): every reader the page makes is the core's; a core that serves none gives a reader that says why in the failed status.
    story: Arc<crate::RemoteStoryFacet>,
    /// The media add-on check (`CoreAvAddon`, KI-1097); a core that serves none says the add-on is not in the image.
    avaddon: Arc<dyn iyakki_agent_api::AvAddonFacet>,
    /// The Apple keyboard and Touch Bar keys (`CoreKeyboardApple`, KI-1097); a core that serves none refuses the write in words.
    keyboard_apple: Arc<dyn iyakki_agent_api::KeyboardAppleFacet>,
    /// The protected browser data (`CoreProfileStore`, KI-1097); a core that serves none reads as off and refuses every action.
    profile_store: Arc<dyn iyakki_agent_api::ProfileStoreFacet>,
    /// The lock screen's browser data hooks (`CoreProfileLock`, KI-1097); a core that serves none seals nothing and says why.
    profile_lock: Arc<dyn iyakki_agent_api::ProfileLockFacet>,
    /// The Developer page's direct link (`CoreDirectLink`, KI-1097); a core that serves none answers every call with its reason, never a made-up cable.
    direct_link: Arc<dyn iyakki_agent_api::DirectLinkB8>,
    /// The Browser's custom request headers (`CoreBrowserHeaders`, KI-1097); a core that serves none has no rules, refuses every change in words and sends nothing with a header.
    browser_headers: Arc<dyn iyakki_agent_api::BrowserHeadersFacet>,
}

impl RemoteAgentApi {
    pub fn new(rpc: Rpc) -> RemoteAgentApi {
        let display = match rpc.root("AgentDisplay") {
            Some(RemoteAny::AgentDisplay(r)) => r,
            _ => unreachable!("AgentDisplay is generated"),
        };
        let files = match rpc.root("AgentFiles") {
            Some(RemoteAny::AgentFiles(r)) => r,
            _ => unreachable!("AgentFiles is generated"),
        };
        let store = match rpc.root("AgentStore") {
            Some(RemoteAny::AgentStore(r)) => r,
            _ => unreachable!("AgentStore is generated"),
        };
        let devmode = crate::RemoteDevMode::connect(&rpc);
        // the full web engine of the Browser tile is the core's (KI-1095); a core that serves none is said once in the log and the tile is told in words
        let webengine = match crate::RemoteWebEngine::connect(&rpc) {
            Ok(e) => Some(e),
            Err(why) => {
                eprintln!("iyakki-ui: web engine: the core did not give one: {why}");
                None
            }
        };
        // F-SDK-7494, KI-3922: the system update centre of Settings > System update is the core's (remove: see served_updatecentre.rs)
        let update: Arc<dyn iyakki_agent_api::UpdateCentre> = match crate::RemoteUpdateCentre::connect(&rpc) {
            Ok(u) => u,
            Err(why) => {
                eprintln!("iyakki-ui: update centre: the core did not give one: {why}");
                Arc::new(crate::RefusingUpdateCentre(why))
            }
        };
        // F-IDE-87: the feature ledger of the Features screen is the core's; a core that serves none refuses in words (remove: see served_featureledger.rs)
        let ledger: Arc<dyn iyakki_agent_api::FeatureLedger> = match crate::RemoteFeatureLedger::connect(&rpc) {
            Ok(l) => l,
            Err(why) => Arc::new(crate::RefusingFeatureLedger(why)),
        };
        // F-IDE-92, F-IDE-93: the work ledger is the core's too (remove: see served_work.rs)
        let work: Arc<dyn iyakki_agent_api::WorkApi> = match crate::RemoteWork::connect(&rpc) {
            Ok(w) => w,
            Err(why) => Arc::new(crate::RefusingWork(why)),
        };
        // F-IDE-84: the Hands-off settings are the core's too (remove: see served_handsoff.rs)
        let handsoff: Arc<dyn iyakki_agent_api::HandsOffFacet> = match crate::RemoteHandsOff::connect(&rpc) {
            Ok(h) => h,
            Err(why) => Arc::new(crate::RefusingHandsOff(why)),
        };
        // KI-4027: what the kernel offers about power is the core's to read (remove: see served_power_read.rs)
        let power: Arc<dyn iyakki_agent_api::PowerReadFacet> = match crate::RemotePowerRead::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: power facts: the core did not give them: {why}");
                Arc::new(crate::RefusingPowerRead(why))
            }
        };
        let probe = RemoteHostProbe { update, ledger, work, handsoff, power, dev: crate::RemoteDevModeApi::connect(&rpc), sharing: crate::RemoteSharing::connect(&rpc).ok(), rpc: rpc.clone(), shares: Default::default(), webengine: webengine.clone() };
        let ext_login: Arc<dyn iyakki_agent_api::ExtLoginFacet> = match crate::RemoteExtLogin::connect(&rpc) {
            Ok(l) => l,
            Err(why) => {
                eprintln!("iyakki-ui: agent sign-in: the core did not give one: {why}");
                Arc::new(crate::RefusingExtLogin(why))
            }
        };
        let ide_address = crate::RemoteIdeBrowser::connect(&rpc);
        let web_graphics: Arc<dyn iyakki_agent_api::WebGraphicsFacet> = match crate::RemoteWebGraphics::connect(&rpc) {
            Ok(w) => w,
            Err(why) => {
                eprintln!("iyakki-ui: browser graphics: the core did not give one: {why}");
                Arc::new(crate::RefusingWebGraphics(why))
            }
        };
        let client_media: Arc<dyn iyakki_agent_api::ClientMediaFacet> = match crate::RemoteClientMedia::connect(&rpc) {
            Ok(c) => c,
            Err(why) => {
                eprintln!("iyakki-ui: client devices: the core did not give one: {why}");
                Arc::new(crate::RefusingClientMedia(why))
            }
        };
        let browser_source: Arc<dyn iyakki_agent_api::BrowserSourceFacet> = match crate::RemoteBrowserSource::connect(&rpc) {
            Ok(b) => b,
            Err(why) => {
                eprintln!("iyakki-ui: browser sessions: the core did not give one: {why}");
                Arc::new(crate::RefusingBrowserSource(why))
            }
        };
        let hw_firmware: Arc<dyn iyakki_agent_api::HwFirmwareFacet> = match crate::RemoteHwFirmware::connect(&rpc) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("iyakki-ui: hardware firmware: the core did not give one: {why}");
                Arc::new(crate::RefusingHwFirmware(why))
            }
        };
        let gpu_page: Arc<dyn iyakki_agent_api::GpuPageFacet> = match crate::RemoteGpuPage::connect(&rpc) {
            Ok(g) => g,
            Err(why) => {
                eprintln!("iyakki-ui: GPU page: the core did not give one: {why}");
                Arc::new(NoGpuPage(why))
            }
        };
        let sound_probe: Arc<dyn iyakki_agent_api::SoundProbeFacet> = match crate::RemoteSoundProbe::connect(&rpc) {
            Ok(s) => s,
            Err(why) => {
                eprintln!("iyakki-ui: sound probe: the core did not give one: {why}");
                Arc::new(iyakki_agent_api::NoS6B)
            }
        };
        let settings: Arc<dyn AgentSettings> = match crate::RemoteSettings::connect(&rpc) {
            Ok(s) => s,
            Err(why) => {
                eprintln!("iyakki-ui: settings helpers: the core did not give one: {why}");
                Arc::new(crate::RefusingSettings(why))
            }
        };
        let exec: Arc<dyn iyakki_agent_api::ExecFacet> = match crate::RemoteExec::connect(&rpc) {
            Ok(e) => e,
            Err(why) => {
                eprintln!("iyakki-ui: running programs: the core did not give one: {why}");
                Arc::new(crate::RefusingExec(why))
            }
        };
        let tool_wraps: Arc<dyn iyakki_agent_api::ToolWrapFacet> = match crate::RemoteToolWraps::connect(&rpc) {
            Ok(t) => t,
            Err(why) => {
                eprintln!("iyakki-ui: tool wrappers: the core did not give one: {why}");
                Arc::new(crate::RefusingToolWraps(why))
            }
        };
        let workspace_locks: Arc<dyn iyakki_agent_api::WorkspaceLocks> = match crate::RemoteWorkspaceLocks::connect(&rpc) {
            Ok(l) => l,
            Err(why) => {
                eprintln!("iyakki-ui: workspace locks: the core did not give one: {why}");
                Arc::new(crate::RefusingWorkspaceLocks(why))
            }
        };
        let context_intent: Arc<dyn iyakki_agent_api::ContextIntentFacet> = match crate::RemoteContextIntent::connect(&rpc) {
            Ok(c) => c,
            Err(why) => {
                eprintln!("iyakki-ui: context intent: the core did not give one: {why}");
                Arc::new(crate::RefusingContextIntent(why))
            }
        };
        let host_engines: Arc<dyn iyakki_agent_api::HostEnginesFacet> = match crate::RemoteHostEngines::connect(&rpc) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("iyakki-ui: speech engines: the core did not give one: {why}");
                Arc::new(crate::RefusingHostEngines(why))
            }
        };
        let cameras: Arc<dyn iyakki_agent_api::CamerasFacet> = match crate::RemoteCameras::connect(&rpc) {
            Ok(c) => c,
            Err(why) => {
                eprintln!("iyakki-ui: cameras: the core did not give one: {why}");
                Arc::new(crate::RefusingCameras(why))
            }
        };
        let proc_owner: Arc<dyn iyakki_agent_api::ProcOwnerFacet> = match crate::RemoteProcOwner::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: process list: the core did not give one: {why}");
                Arc::new(crate::RefusingProcOwner(why))
            }
        };
        let dict_fix: Arc<dyn iyakki_agent_api::DictFixFacet> = match crate::RemoteDictFix::connect(&rpc) {
            Ok(d) => d,
            Err(why) => {
                eprintln!("iyakki-ui: wording fix: the core did not give one: {why}");
                Arc::new(crate::RefusingDictFix(why))
            }
        };
        let lemonade_compute: Arc<dyn iyakki_agent_api::LemonadeComputeFacet> = match crate::RemoteLemonadeCompute::connect(&rpc) {
            Ok(l) => l,
            Err(why) => {
                eprintln!("iyakki-ui: Lemonade compute choice: the core did not give one: {why}");
                Arc::new(crate::RefusingLemonadeCompute(why))
            }
        };
        let cluster_registry: Arc<dyn iyakki_agent_api::ClusterFacet> = match crate::RemoteClusterRegistry::connect(&rpc) {
            Ok(c) => c,
            Err(why) => {
                eprintln!("iyakki-ui: cluster registry: the core did not give one: {why}");
                Arc::new(crate::RefusingClusterRegistry(why))
            }
        };
        let helpers_b4: Arc<dyn iyakki_agent_api::HelpersB4> = match crate::RemoteHelpersB4::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: chat, server-place and camera-sign helpers: the core did not give one: {why}");
                Arc::new(crate::RefusingHelpersB4(why))
            }
        };
        let helpers_b7: Arc<dyn iyakki_agent_api::HelpersB7> = match crate::RemoteHelpersB7::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: reading-aloud helpers: the core did not give one: {why}");
                Arc::new(crate::RefusingHelpersB7(why))
            }
        };
        let helpers_b6: Arc<dyn iyakki_agent_api::HelpersB6> = match crate::RemoteHelpersB6::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: access, download and router helpers: the core did not give one: {why}");
                Arc::new(crate::RefusingHelpersB6(why))
            }
        };
        let av_build: Arc<dyn iyakki_agent_api::AvBuildFacet> = match crate::RemoteAvBuild::connect(&rpc) {
            Ok(a) => a,
            Err(why) => {
                eprintln!("iyakki-ui: media add-on build consent: the core did not give one: {why}");
                Arc::new(crate::RefusingAvBuild(why))
            }
        };
        let ai_profile: Arc<dyn iyakki_agent_api::AiProfileFacet> = match crate::RemoteAiProfile::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: AI profile: the core did not give one: {why}");
                Arc::new(crate::RefusingAiProfile(why))
            }
        };
        let scene: Arc<dyn iyakki_agent_api::SceneFacet> = match crate::RemoteScene::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: story links: the core did not give one: {why}");
                Arc::new(crate::RefusingScene(why))
            }
        };
        let story = Arc::new(crate::RemoteStoryFacet::new(&rpc));
        let avaddon: Arc<dyn iyakki_agent_api::AvAddonFacet> = match crate::RemoteAvAddon::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: media add-on: the core did not give one: {why}");
                Arc::new(crate::RefusingAvAddon(why))
            }
        };
        let keyboard_apple: Arc<dyn iyakki_agent_api::KeyboardAppleFacet> = match crate::RemoteKeyboardApple::connect(&rpc) {
            Ok(k) => k,
            Err(why) => {
                eprintln!("iyakki-ui: Apple keyboard keys: the core did not give one: {why}");
                Arc::new(crate::RefusingKeyboardApple(why))
            }
        };
        let profile_store: Arc<dyn iyakki_agent_api::ProfileStoreFacet> = match crate::RemoteProfileStore::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: browser data: the core did not give one: {why}");
                Arc::new(crate::RefusingProfileStore(why))
            }
        };
        let profile_lock: Arc<dyn iyakki_agent_api::ProfileLockFacet> = match crate::RemoteProfileLock::connect(&rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: browser data lock: the core did not give one: {why}");
                Arc::new(crate::RefusingProfileLock(why))
            }
        };
        let ntp: Arc<dyn iyakki_agent_api::NtpFacet> = match crate::RemoteNtp::connect(&rpc) {
            Ok(n) => n,
            Err(why) => {
                eprintln!("iyakki-ui: clock from the network: the core did not give one: {why}");
                Arc::new(crate::RefusingNtp(why))
            }
        };
        let direct_link: Arc<dyn iyakki_agent_api::DirectLinkB8> = match crate::RemoteDirectLink::connect(&rpc) {
            Ok(d) => d,
            Err(why) => {
                eprintln!("iyakki-ui: direct link: the core did not give one: {why}");
                Arc::new(crate::RefusingDirectLink(why))
            }
        };
        // KI-9172: what the machine check-up reads is the core's (remove: see served_checkup_read.rs)
        let checkup: Arc<dyn iyakki_agent_api::CheckupFacet> = match crate::RemoteCheckupRead::connect(&rpc) {
            Ok(c) => c,
            Err(why) => {
                eprintln!("iyakki-ui: check-up reading: the core did not give it: {why}");
                Arc::new(crate::RefusingCheckupRead(why))
            }
        };
        let browser_headers: Arc<dyn iyakki_agent_api::BrowserHeadersFacet> = match crate::RemoteBrowserHeaders::connect(&rpc) {
            Ok(b) => b,
            Err(why) => {
                eprintln!("iyakki-ui: browser headers: the core did not give one: {why}");
                Arc::new(crate::RefusingBrowserHeaders(why))
            }
        };
        RemoteAgentApi { ide_address, b0: ProgramB0 { quickinstall: crate::RemoteQuickCard::new(&rpc), rpc: rpc.clone(), checkup },  direct_link, browser_headers, keyboard_apple, helpers_b4, helpers_b6, helpers_b7, av_build, ai_profile, scene, story, avaddon, rpc, display, files, store, devmode, probe, webengine, ext_login, hw_firmware, gpu_page, sound_probe, settings, web_graphics, client_media, browser_source, ntp, exec, tool_wraps, workspace_locks, context_intent, host_engines, proc_owner, cameras, dict_fix, lemonade_compute, cluster_registry, profile_store, profile_lock }
    }

    /// True while the core answers a call on the files root (one cheap, pure call).
    pub fn answers(&self) -> bool {
        self.rpc.call::<bool>("AgentFiles", 0, "media_is_mp3", json!(["a.mp3"])).is_ok()
    }
}

impl AgentFacets for RemoteAgentApi {
    fn is_real(&self) -> bool {
        self.answers()
    }
    fn devmode(&self) -> &dyn iyakki_agent_api::DevModeFacet {
        match &self.devmode {
            Some(d) => d.as_ref(),
            None => &NoDevMode,
        }
    }
    fn b0(&self) -> &dyn iyakki_agent_api::B0Facets {
        &self.b0
    }
    fn exec(&self) -> &dyn iyakki_agent_api::ExecFacet {
        self.exec.as_ref()
    }
    fn workspace_locks(&self) -> &dyn iyakki_agent_api::WorkspaceLocks {
        self.workspace_locks.as_ref()
    }
}

/// Bucket b0 of the facade in the program: the player of the MEDIA tile is the core's (`CorePlayer`); the rest is the facade's quiet default.
struct ProgramB0 {
    rpc: Rpc,
    /// What the machine check-up reads, as the core serves it (KI-9172).
    checkup: Arc<dyn iyakki_agent_api::CheckupFacet>,
    /// The Store card of the browser package is the core's (KI-16420; remove: see served_browser_card.rs).
    quickinstall: crate::RemoteQuickCard,
}

impl iyakki_agent_api::B0Facets for ProgramB0 {
    fn media(&self) -> &dyn iyakki_agent_api::MediaFacet {
        self
    }
    fn checkup(&self) -> &dyn iyakki_agent_api::CheckupFacet {
        self.checkup.as_ref()
    }
    fn quickinstall(&self) -> &dyn iyakki_agent_api::QuickInstallFacet {
        &self.quickinstall
    }
}

impl iyakki_agent_api::MediaFacet for ProgramB0 {
    /// Asked of the core each time the tile opens. A core that gives none is not hidden behind a player that quietly plays nothing: the player
    /// returned refuses every Play with the call's own reason, and the reason is written to the program's log.
    fn player(&self) -> Arc<dyn iyakki_agent_api::MediaPlay> {
        match crate::RemotePlayer::connect(&self.rpc) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: media player: the core did not give one: {why}");
                Arc::new(crate::RefusingPlayer(why))
            }
        }
    }
}

// the traits of the facade the core does not serve: their own defaults answer
impl AgentChat for RemoteAgentApi {}
impl AgentCluster for RemoteAgentApi {
    /// The IDE's runner asks the core before every command whether it may start, stop or install a cluster now (KI-1106).
    fn devcluster_guard(&self, program: &str, args: &[String]) -> Result<(), String> {
        self.exec.cluster_guard(program, args)
    }
}
/// What the tile is told when the core serves no web engine (not "no engine installed": the reason is the core's).
const NO_ENGINE: &str = "unavailable: the core did not give the web engine";

/// The web engine calls (they live in the facade's `AgentNetwork`) of the facade are the core's (KI-1095). `webengine_embedded_helper`, `webengine_prepare_profile`, `webengine_helper_env` and the
/// other calls that name a program or a folder stay the quiet defaults ON PURPOSE: the program must not know the helper or the profile, and starts none.
impl AgentNetwork for RemoteAgentApi {
    fn webengine_offered(&self) -> bool {
        self.webengine.as_ref().is_some_and(|e| e.offered())
    }
    fn webengine_allowed(&self, _policy: &iyakki_sec::policy::Policy, url: &str) -> Result<String, String> {
        self.webengine.as_ref().ok_or_else(|| NO_ENGINE.to_string())?.allowed(url)
    }
    fn webengine_full_by_default(&self, host: &str) -> bool {
        self.webengine.as_ref().is_some_and(|e| e.full_by_default(host))
    }
    fn webengine_missing_engine_banner(&self, host: &str, reader_gave_up: bool, offered: bool) -> Option<(String, String)> {
        self.webengine.as_ref().and_then(|e| e.missing_engine_banner(host, reader_gave_up, offered))
    }
}
impl AgentOther for RemoteAgentApi {
    /// The typed address of the IDE Browser tab is made by the core, for the account signed in (KI-44703).
    fn idebrowser_normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
        match &self.ide_address {
            Ok(a) => iyakki_agent_api::IdeAddressFacet::normalize(a.as_ref(), user, ws, raw),
            Err(why) => Err(format!("unavailable: {why}")),
        }
    }
    /// The workspace's own hosts are kept by the core, where the assistant's browser tools read them too.
    fn idebrowser_set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        if let Ok(a) = &self.ide_address {
            iyakki_agent_api::IdeAddressFacet::set_trusted(a.as_ref(), user, ws, hosts)
        }
    }
    /// The core's rule decides (it also saw the helper's start): the program asks, it does not guess.
    fn webgraphics_died_at_start(&self, log: &[String], why: &str, ready: bool) -> bool {
        self.webengine.as_ref().is_some_and(|e| e.died_at_start(log, why, ready))
    }
}
/// The time server rules, the browser data timer, the file rules and the install row of the start-up page are the core's (`CoreSettings`, KI-1097);
/// `profilepolicy_clean_site`, `profilepolicy_reader_data_path` and `profilestore_holder_id` stay the quiet defaults (reasons in `agent_facets_quiet.rs`).
impl AgentSettings for RemoteAgentApi {
    fn installstartup_report(&self, reg: &iyakki_shared::startup::Registry, jobs: &[iyakki_shared::jobs::Job]) -> bool {
        self.settings.installstartup_report(reg, jobs)
    }
    fn ntp_servers_for(&self, custom: &str) -> Vec<String> {
        self.settings.ntp_servers_for(custom)
    }
    fn ntp_valid_server(&self, s: &str) -> bool {
        self.settings.ntp_valid_server(s)
    }
    fn profilepolicy_timer_reset(&self, data: &std::path::Path, user: &str) {
        self.settings.profilepolicy_timer_reset(data, user)
    }
    fn profilepolicy_clean_site(&self, s: &str) -> Result<String, String> {
        self.settings.profilepolicy_clean_site(s)
    }
    fn profilepolicy_reader_data_path(&self, data: &std::path::Path, user: &str, file_user: &str) -> Option<std::path::PathBuf> {
        self.settings.profilepolicy_reader_data_path(data, user, file_user)
    }
    fn profilestore_holder_id(&self, data: &std::path::Path) -> String {
        self.settings.profilestore_holder_id(data)
    }
    fn scope_home_root(&self, user: &str, data_dir: &std::path::Path) -> std::path::PathBuf {
        self.settings.scope_home_root(user, data_dir)
    }
    fn scope_resolve_for_write(&self, cwd: &std::path::Path, input: &str) -> Result<std::path::PathBuf, String> {
        self.settings.scope_resolve_for_write(cwd, input)
    }
    fn scope_ensure_parent(&self, path: &std::path::Path) -> Result<(), String> {
        self.settings.scope_ensure_parent(path)
    }
    fn scope_explain_io(&self, e: &std::io::Error, path: &std::path::Path, action: &str) -> String {
        self.settings.scope_explain_io(e, path, action)
    }
}
impl AgentSound for RemoteAgentApi {}
impl AgentVault for RemoteAgentApi {}
impl AgentFacetsB1 for RemoteAgentApi {
    /// The IDE's cluster feed is the shared polling thread over the page's own cluster client, whose commands run through the core's program runner (see `local_kube_feed.rs`).
    fn kube_feed(&self) -> &dyn iyakki_agent_api::KubeFeedFacet {
        &crate::LocalKubeFeed
    }
    fn av_build(&self) -> &dyn iyakki_agent_api::AvBuildFacet {
        self.av_build.as_ref()
    }
    fn browser_headers(&self) -> &dyn iyakki_agent_api::BrowserHeadersFacet {
        self.browser_headers.as_ref()
    }
    fn ai_profile(&self) -> &dyn iyakki_agent_api::AiProfileFacet {
        self.ai_profile.as_ref()
    }
    fn scene(&self) -> &dyn iyakki_agent_api::SceneFacet {
        self.scene.as_ref()
    }
    fn story(&self) -> &dyn iyakki_agent_api::StoryFacet {
        self.story.as_ref()
    }
    fn context_intent(&self) -> &dyn iyakki_agent_api::ContextIntentFacet {
        self.context_intent.as_ref()
    }

    fn host_engines(&self) -> &dyn iyakki_agent_api::HostEnginesFacet {
        self.host_engines.as_ref()
    }

    fn hw_firmware(&self) -> &dyn iyakki_agent_api::HwFirmwareFacet {
        self.hw_firmware.as_ref()
    }
    /// The page's devices of a person whose browser tab this program draws: the program's own registry holds the mirror of the page that lives in the
    /// core (F-SDK-1441), so this is a local answer, not a call. No tab of that person: `None`, as for an in-process shell without a browser.
    fn browser_media_for_user(&self, user: &str) -> Option<Arc<dyn iyakki_agent_api::BrowserMediaHandle>> {
        iyakki_shared::browsermedia::for_user(user).map(|m| m as Arc<dyn iyakki_agent_api::BrowserMediaHandle>)
    }
}
impl AgentFacetsB2 for RemoteAgentApi {
    fn proc_owner(&self) -> &dyn iyakki_agent_api::ProcOwnerFacet {
        self.proc_owner.as_ref()
    }
    fn cameras(&self) -> &dyn iyakki_agent_api::CamerasFacet {
        self.cameras.as_ref()
    }
    fn keyboard_apple(&self) -> &dyn iyakki_agent_api::KeyboardAppleFacet {
        self.keyboard_apple.as_ref()
    }
    fn profile_store(&self) -> &dyn iyakki_agent_api::ProfileStoreFacet {
        self.profile_store.as_ref()
    }

    fn dict_fix(&self) -> &dyn iyakki_agent_api::DictFixFacet {
        self.dict_fix.as_ref()
    }

    fn lemonade_compute(&self) -> &dyn iyakki_agent_api::LemonadeComputeFacet {
        self.lemonade_compute.as_ref()
    }

    fn cluster_registry(&self) -> &dyn iyakki_agent_api::ClusterFacet {
        self.cluster_registry.as_ref()
    }

    fn web_graphics(&self) -> &dyn iyakki_agent_api::WebGraphicsFacet {
        self.web_graphics.as_ref()
    }
    fn ntp(&self) -> &dyn iyakki_agent_api::NtpFacet {
        self.ntp.as_ref()
    }
    fn gpu_page(&self) -> &dyn iyakki_agent_api::GpuPageFacet {
        self.gpu_page.as_ref()
    }
    fn tool_wraps(&self) -> &dyn iyakki_agent_api::ToolWrapFacet {
        self.tool_wraps.as_ref()
    }
}
/// The GPU page when the core gives none: the page's own line says why, and the report is empty.
struct NoGpuPage(String);
impl iyakki_agent_api::GpuPageFacet for NoGpuPage {
    fn quick_report(&self, _root: &std::path::Path, _data: &std::path::Path) -> iyakki_shared::gpu::Report {
        iyakki_shared::gpu::Report { pods_note: self.0.clone(), ..Default::default() }
    }
}
impl AgentFacetsB3 for RemoteAgentApi {
    fn avaddon(&self) -> &dyn iyakki_agent_api::AvAddonFacet {
        self.avaddon.as_ref()
    }
    fn profile_lock(&self) -> &dyn iyakki_agent_api::ProfileLockFacet {
        self.profile_lock.as_ref()
    }
    fn client_media(&self) -> &dyn iyakki_agent_api::ClientMediaFacet {
        self.client_media.as_ref()
    }
    fn browser_source(&self) -> &dyn iyakki_agent_api::BrowserSourceFacet {
        self.browser_source.as_ref()
    }
}
impl AgentFacetsB4 for RemoteAgentApi {
    fn helpers_b4(&self) -> &dyn iyakki_agent_api::HelpersB4 {
        self.helpers_b4.as_ref()
    }
}
impl AgentFacetsB6 for RemoteAgentApi {
    fn helpers_b6(&self) -> &dyn iyakki_agent_api::HelpersB6 {
        self.helpers_b6.as_ref()
    }
}
impl AgentFacetsB7 for RemoteAgentApi {
    fn helpers_b7(&self) -> &dyn iyakki_agent_api::HelpersB7 {
        self.helpers_b7.as_ref()
    }
}
impl AgentFacetsB8 for RemoteAgentApi {
    fn direct_link_b8(&self) -> &dyn iyakki_agent_api::DirectLinkB8 {
        self.direct_link.as_ref()
    }
}
impl AgentFacetsS6B for RemoteAgentApi {
    fn ext_login(&self) -> &dyn iyakki_agent_api::ExtLoginFacet {
        self.ext_login.as_ref()
    }
    fn sound_probe(&self) -> &dyn iyakki_agent_api::SoundProbeFacet {
        self.sound_probe.as_ref()
    }
    fn host_probe(&self) -> &dyn iyakki_agent_api::HostProbeFacet {
        &self.probe
    }
}

/// The host probe of the UI program: only developer mode is served (F-SDK-720); every other call answers the quiet default of the trait.
struct RemoteHostProbe {
    /// The system update centre as the core serves it (`CoreUpdateCentre`, KI-3922); a core that serves none refuses in words.
    update: Arc<dyn iyakki_agent_api::UpdateCentre>,
    /// The feature ledger as the core serves it (`CoreFeatureLedger`, F-IDE-87).
    ledger: Arc<dyn iyakki_agent_api::FeatureLedger>,
    /// The work ledger as the core serves it (`CoreWork`, F-IDE-92).
    work: Arc<dyn iyakki_agent_api::WorkApi>,
    /// The Hands-off settings as the core serves them (`CoreHandsOff`, F-IDE-84).
    handsoff: Arc<dyn iyakki_agent_api::HandsOffFacet>,
    /// What the kernel offers about power, as the core reads it (KI-4027).
    power: Arc<dyn iyakki_agent_api::PowerReadFacet>,
    dev: Option<Arc<crate::RemoteDevModeApi>>,
    /// Internet sharing as the core serves it (`CoreSharing`, KI-45001); `None` when the core serves none (the page says so in words).
    sharing: Option<Arc<crate::RemoteSharing>>,
    rpc: Rpc,
    /// The shared folders of the person who asks, as the core keeps them (F-SPLIT-10).
    shares: crate::SharesCache,
    /// The core's web engine (KI-1095).
    webengine: Option<Arc<crate::RemoteWebEngine>>,
}

impl iyakki_agent_api::HostProbeFacet for RemoteHostProbe {
    fn devmode(&self, _data: &std::path::Path) -> Arc<dyn iyakki_agent_api::DevModeApi> {
        match &self.dev {
            Some(d) => d.clone(),
            None => Arc::new(iyakki_agent_api::NoDev),
        }
    }
    /// The person's shared folders are the core's: the manager is the one the core builds for the account signed in on this connection (F-SPLIT-10). A core
    /// that serves none answers every change in words (the trait's default) and lists nothing.
    fn shared_folders(&self, _data: &std::path::Path, user: &str, _admin: bool, _policy: &iyakki_sec::policy::Policy, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn iyakki_agent_api::SharedFolderMgr> {
        match self.shares.of(&self.rpc, user) {
            Some(m) => m,
            None => Arc::new(iyakki_agent_api::NoS6B),
        }
    }
    /// The update centre is the core's whatever data folder the page names (KI-3922).
    fn update_centre(&self, _data: &std::path::Path) -> Arc<dyn iyakki_agent_api::UpdateCentre> {
        self.update.clone()
    }
    /// The feature ledger is the core's whatever data folder is named (F-IDE-87); the core knows the account of the connection.
    fn feature_ledger(&self, _data: &std::path::Path) -> Arc<dyn iyakki_agent_api::FeatureLedger> {
        self.ledger.clone()
    }
    /// The work ledger is the core's whatever data folder is named (F-IDE-92); the core knows the account of the connection.
    fn work(&self, _data: &std::path::Path) -> Arc<dyn iyakki_agent_api::WorkApi> {
        self.work.clone()
    }
    /// The Hands-off settings are the core's whatever data folder is named (F-IDE-84).
    fn handsoff(&self, _data: &std::path::Path) -> Arc<dyn iyakki_agent_api::HandsOffFacet> {
        self.handsoff.clone()
    }
    /// The screen's folder is dropped: the core reads its own `/sys` and `/proc` (KI-4027, KI-3974).
    fn power_caps(&self, _env: &iyakki_shared::power::PowerEnv) -> iyakki_shared::power::Caps {
        self.power.power_caps()
    }
    fn power_current(&self, _env: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::Profile> {
        self.power.power_current()
    }
    /// The sharing is the core's whatever data folder the page names (KI-45001).
    fn sharing_backend(&self, _data: &std::path::Path) -> Option<Arc<dyn iyakki_shared::sharing::control::Backend>> {
        self.sharing.clone().map(|s| s as Arc<dyn iyakki_shared::sharing::control::Backend>)
    }
    fn lan_addresses(&self) -> Vec<String> {
        self.shares.lan_addresses()
    }
    /// Stop all and the running count of the page are the signed-in person's own shares, asked of the core (KI-1089).
    fn shares_running_total(&self) -> usize {
        self.shares.running_total()
    }
    fn shares_stop_everything(&self) -> usize {
        self.shares.stop_everything()
    }
    fn webengine_offered(&self) -> bool {
        self.webengine.as_ref().is_some_and(|e| e.offered())
    }
    /// The platform sentence is a `&'static str` in the trait: the core's one sentence is kept for the life of the program (it never changes).
    fn webengine_platform_note(&self) -> Option<&'static str> {
        static NOTE: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
        *NOTE.get_or_init(|| self.webengine.as_ref().and_then(|e| e.platform_note()).map(|s| &*Box::leak(s.into_boxed_str())))
    }
    fn webengine_session_served(&self) -> bool {
        self.webengine.as_ref().is_some_and(|e| e.offered())
    }
    fn webengine_open(&self, _data: &std::path::Path, user: &str, spec: &iyakki_agent_api::EngineSpec, _policy: &iyakki_sec::policy::Policy) -> Result<Box<dyn iyakki_webview::View>, String> {
        self.webengine.as_ref().ok_or_else(|| NO_ENGINE.to_string())?.open(user, spec)
    }
    fn webengine_fall_back(&self, _data: &std::path::Path, user: &str, reason: &str) -> Result<Vec<iyakki_agent_api::GraphicsFallback>, String> {
        self.webengine.as_ref().ok_or_else(|| NO_ENGINE.to_string())?.fall_back_to_software(user, reason)
    }
    fn devmode_is_on(&self, _data: &std::path::Path) -> bool {
        use iyakki_agent_api::DevPairing;
        self.dev.as_ref().is_some_and(|d| d.is_on())
    }
}

impl AgentDisplay for RemoteAgentApi {
    fn cameras_release_screen_at(&self, data: &std::path::Path, shown: &[String]) {
        self.display.cameras_release_screen_at(data, shown)
    }
    fn camrec_active_ids(&self, data: &std::path::Path) -> Vec<String> {
        self.display.camrec_active_ids(data)
    }
    fn camrec_active_names(&self, data: &std::path::Path) -> Vec<String> {
        self.display.camrec_active_names(data)
    }
    fn camrec_stop_all_for(&self, data: &std::path::Path, user: &str) -> usize {
        self.display.camrec_stop_all_for(data, user)
    }
}

impl AgentFiles for RemoteAgentApi {
    fn disks_account_owner(&self, user: &str, passwd: &str) -> Option<(u32, u32)> {
        self.files.disks_account_owner(user, passwd)
    }
    fn disks_media_dir(&self, home: &str) -> String {
        self.files.disks_media_dir(home)
    }
    fn disks_set_signout_pref(&self, home: &str, on: bool) -> Result<(), String> {
        self.files.disks_set_signout_pref(home, on)
    }
    fn disks_signout_pref(&self, home: &str) -> bool {
        self.files.disks_signout_pref(home)
    }
    fn gitconn_host_of(&self, url: &str) -> String {
        self.files.gitconn_host_of(url)
    }
    fn media_is_mp3(&self, path: &str) -> bool {
        self.files.media_is_mp3(path)
    }
    fn pkg_newer(&self, new: &str, old: &str) -> bool {
        self.files.pkg_newer(new, old)
    }
    fn sharedfolder_ask_share(&self, folder: &str) {
        self.files.sharedfolder_ask_share(folder)
    }
    fn sharedfolder_on_logout(&self, user: &str) {
        self.files.sharedfolder_on_logout(user)
    }
    fn sharedfolder_random_hex(&self, bytes: usize) -> String {
        self.files.sharedfolder_random_hex(bytes)
    }
    fn sharedfolder_running_total(&self) -> usize {
        self.files.sharedfolder_running_total()
    }
    fn sharedfolder_stop_everything(&self) -> usize {
        self.files.sharedfolder_stop_everything()
    }
    fn sharedfolder_take_share_ask(&self) -> Option<String> {
        self.files.sharedfolder_take_share_ask()
    }
    fn wsexec_git_available(&self) -> bool {
        self.files.wsexec_git_available()
    }
    fn wsexec_on_path(&self, name: &str) -> bool {
        self.files.wsexec_on_path(name)
    }
}

impl AgentStore for RemoteAgentApi {
    fn linuxapps_ide_context(&self) -> Option<(std::path::PathBuf, String)> {
        self.store.linuxapps_ide_context()
    }
    fn linuxapps_ide_wrap(&self, cwd: &std::path::Path, argv: Vec<String>) -> Result<Vec<String>, String> {
        self.store.linuxapps_ide_wrap(cwd, argv)
    }
    fn linuxapps_set_ide_context(&self, data: &std::path::Path, user: &str) {
        self.store.linuxapps_set_ide_context(data, user)
    }
    fn linuxapps_valid_name(&self, n: &str) -> bool {
        self.store.linuxapps_valid_name(n)
    }
    fn linuxapps_valid_package(&self, p: &str) -> bool {
        self.store.linuxapps_valid_package(p)
    }
    fn linuxapps_workspace_root_of(&self, cwd: &std::path::Path) -> Option<std::path::PathBuf> {
        self.store.linuxapps_workspace_root_of(cwd)
    }
}
