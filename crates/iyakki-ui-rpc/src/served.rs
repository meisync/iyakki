//! The accessors of `ServicesHandle` that took objects of the UI (an audit callback, a login check, a gate, a file rule) and the traits that no
//! generator reaches (F-SPLIT-03 part 3, D-SPLIT-03-SERVED in docs/development/ALPHA-7-DECISIONS.md).
//!
//! The rule of D-SPLIT-03-HANDLE (b) holds for all of them: what the UI would have passed is the core's own (`ServicesRoot::audit`,
//! [`ServedParts`]); the wire carries data arguments only; the answer is a remote object or data. Nothing here makes up a success: a core that
//! lacks the part (no accounts for a login check, no gate) refuses by name.
//!
//! This file holds the common pieces and the accessors whose traits are generated (`store_facets`, `platform_real`) or small (`remote_kit`); the
//! other served forms are in `served_*.rs`. `router_panel` and `sftp_server` are served with the core's `CoreEnv` (D-SPLIT-03-ENV, generator kind `env`).

use std::sync::Arc;

use iyakki_agent_api::{AccountsApi, RemoteKit, StoreCatalog, StoreComponents, StoreDriverSource, StoreDrivers, StoreHub, StoreUpdates};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::gen_remote::{RemoteStoreCatalog, RemoteStoreComponents, RemoteStoreDriverSource, RemoteStoreHub, RemoteStoreUpdates};
use crate::{de, ser, Lost, Obj, Registry, RemoteServicesHandle, Rpc, ServicesRoot};

pub(crate) const NOT_SERVED: &str = "not served over the UI socket";

/// A hand-written object the core hands out (`Obj::Served`): the trait's name and the call by method name.
pub trait Served: Send + Sync {
    fn iface(&self) -> &'static str;
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String>;
    /// The bytes an upload object holds (once; it is emptied). Every other object has none.
    fn take_bytes(&self) -> Option<Vec<u8>> {
        None
    }
}

/// What only the composition root can supply to the served forms: the core's own objects that the UI used to pass in.
#[derive(Clone, Default)]
pub struct ServedParts {
    /// The machine's accounts: the login check and the account lookup of the SFTP server, and the policy a file rule is judged by.
    pub accounts: Option<Arc<dyn AccountsApi>>,
    /// The file rules of the machine (what an account may read and write).
    pub file_scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    /// The machine's host (power, network status, programs) a terminal session sees.
    pub host: Option<Arc<dyn iyakki_core_api::HostApi>>,
    /// The terminal of the core contract (sessions and whole-session pty), built over the machine's accounts.
    pub core_terminal: Option<Arc<dyn iyakki_core_api::Terminal>>,
    /// The core's own handle: the sound facets (mixer, output selector, cues, sound route) are served from it.
    pub core: Option<Arc<dyn iyakki_core_api::Core>>,
    /// The vault of one account as the git keys' secret store (the UI never reads from it, see `served_git.rs`).
    pub secret_store: Option<SecretStoreOf>,
    /// The developer-mode facet of the core (what the shell hands off to a paired computer): served as `DevModeFacet` (D-SPLIT-10-DEVMODE).
    pub devmode: Option<Arc<dyn iyakki_agent_api::DevModeFacet>>,
    /// The core's developer mode as the Settings page uses it (pairing, keys, scopes, trust, relay, activity): served as six objects (F-SDK-720).
    pub devmode_api: Option<Arc<dyn iyakki_agent_api::DevModeApi>>,
    /// The core's own firewall engine and blocked-connection log (F-SPLIT-10): served as `CoreFirewall`, to the signed-in person of the connection only.
    pub firewall: Option<Arc<dyn iyakki_fw::remote::FirewallApi>>,
    /// The shared-folder manager of one person, made in the core from the account's own role and policy (F-SPLIT-10): served as `CoreShares`.
    pub shares: Option<crate::served_shares::SharesOf>,
    /// The core's one media player (the MEDIA tile): served as `CorePlayer`, every call held to the account signed in on the connection (KI-1094).
    pub player: Option<crate::served_player::PlayerOf>,
    /// The core's full web engine (the Browser tile): served as `CoreWebEngine` and one `CoreWebSession` per tab, every call held to the account signed in (KI-1095).
    pub webengine: Option<crate::served_webengine::WebEngineOf>,
    /// The core's sign-in of the external coding agents (the phone relay, the vendor's program in its terminal): served as `CoreExtLogin` and one `CoreLoginSession` per sign-in (F-SDK-6700).
    pub ext_login: Option<Arc<dyn iyakki_agent_api::ExtLoginFacet>>,
    /// The Browser's graphics settings: served as `CoreWebGraphics` to the signed-in person of the connection (KI-1097).
    pub web_graphics: Option<Arc<dyn iyakki_agent_api::WebGraphicsFacet>>,
    /// The client devices' permissions and red sign: served as `CoreClientMedia` (KI-1097). Changes need an administrator.
    pub client_media: Option<Arc<dyn iyakki_agent_api::ClientMediaFacet>>,
    /// The wake word's "is a browser session active" for the person of the connection: served as `CoreBrowserSource` (KI-1097).
    pub browser_source: Option<Arc<dyn iyakki_agent_api::BrowserSourceFacet>>,
    /// The core's hardware firmware (the Store's firmware card): served as `CoreHwFirmware`, the licence accepted by an administrator (KI-1097).
    pub hw_firmware: Option<Arc<dyn iyakki_agent_api::HwFirmwareFacet>>,
    /// The system update centre (Settings > System update): served as `CoreUpdateCentre`; changes need an administrator (F-SDK-7494, KI-3922; remove: see served_updatecentre.rs).
    pub update_centre: Option<Arc<dyn iyakki_agent_api::UpdateCentre>>,
    /// The person's own feature ledger (the Features screen of the AI IDE): served as `CoreFeatureLedger`; changes ask first (F-IDE-72, D-1202-1).
    pub feature_ledger: Option<Arc<dyn iyakki_agent_api::FeatureLedger>>,
    /// The person's own work ledger (background sessions: digest, status, watch, Keep): served as `CoreWork`; changes ask first (F-IDE-92, F-IDE-93).
    pub work: Option<Arc<dyn iyakki_agent_api::WorkApi>>,
    /// One workspace's Hands-off settings (the Hands-off screen of the AI IDE): served as `CoreHandsOff`; a change is a question first, administrators only (F-IDE-84).
    pub handsoff: Option<Arc<dyn iyakki_agent_api::HandsOffFacet>>,
    /// The compressed build volume (Settings -> This computer, the chat tools): served as `CoreBuildVolume`, made by an administrator only (F-SDK-7413).
    pub build_volume: Option<Arc<dyn iyakki_buildvol::BuildVolume>>,
    /// The core's GPU page (the shell's GPU page): served as `CoreGpuPage` (KI-1097).
    pub gpu_page: Option<Arc<dyn iyakki_agent_api::GpuPageFacet>>,
    /// What the kernel offers about power (Settings > Power): served as `CorePowerRead`, read from the core's own `/sys` (KI-4027; remove: see served_power_read.rs).
    pub power_read: Option<Arc<dyn iyakki_agent_api::PowerReadFacet>>,
    /// Internet sharing (Settings > Network > Share internet): served as `CoreSharing` over the core's own data folder (KI-45001; remove: see served_sharing.rs).
    pub sharing: Option<Arc<dyn iyakki_shared::sharing::control::Backend>>,
    /// The address rules of the IDE's Browser tab: served as `CoreIdeBrowser` (KI-44703; remove: see served_ide_browser.rs).
    pub ide_browser: Option<Arc<dyn iyakki_agent_api::IdeAddressFacet>>,
    /// What the machine check-up reads (the Check-up app): served as `CoreCheckupRead` from the core's own `/sys` and `/proc` (KI-9172; remove: see served_checkup_read.rs).
    pub checkup_read: Option<Arc<dyn iyakki_agent_api::CheckupFacet>>,
    /// The core's quick-install facet, for the Store card of the browser package (KI-16420; remove: see served_browser_card.rs).
    pub quick_card: Option<Arc<dyn iyakki_agent_api::QuickInstallFacet>>,
    /// The core's sound probe (Bluetooth sound route, mixer state): served as `CoreSoundProbe` (KI-1097).
    pub sound_probe: Option<Arc<dyn iyakki_agent_api::SoundProbeFacet>>,
    /// The plain calls of `AgentSettings` (time server rules, browser data timer, file rules of the Data page and pickers): served as `CoreSettings` (KI-1097); four methods are not.
    pub settings: Option<Arc<dyn iyakki_agent_api::AgentSettings>>,
    /// The person's calendar (events, alarms, the clock and zone): served as `CoreCalendar` over the core's own store, one audit line inside each change (F-SDK-8700).
    pub calendar_store: Option<Arc<dyn iyakki_core_api::calendar::CalendarStorage>>,
    /// The clock from the network (Settings > Time): served as `CoreNtp` (F-SDK-6713, KI-1097).
    pub ntp: Option<Arc<dyn iyakki_agent_api::NtpFacet>>,
    /// The core's program runner (the AI IDE terminal, the Git, cluster and chat-link pages): served as `CoreExec`, full terminal level only (KI-1106).
    pub exec: Option<Arc<dyn iyakki_agent_api::ExecFacet>>,
    /// The Linux app-image tool of the shell's "Make an image app" button: served as `CoreToolWraps`, administrators only, the card shown first (F-SDK-6720, KI-1097).
    pub tool_wraps: Option<Arc<dyn iyakki_agent_api::ToolWrapFacet>>,
    /// The AI IDE's workspace lock: served as `CoreWorkspaceLocks` to the signed-in account, folders held to its write scope (KI-1097).
    pub workspace_locks: Option<Arc<dyn iyakki_agent_api::WorkspaceLocks>>,
    /// The AI IDE's project-context instructions: served as `CoreContextIntent`, folders held to the account's write scope (KI-1097).
    pub context_intent: Option<Arc<dyn iyakki_agent_api::ContextIntentFacet>>,
    /// The speech engines of this computer for the voice test of Settings -> Voice: served as `CoreHostEngines`, words only from the screen (KI-1097).
    pub host_engines: Option<Arc<dyn iyakki_agent_api::HostEnginesFacet>>,
    /// The dictation wording fix of the voice pages: served as `CoreDictFix`, the core picks the model and holds the switch to settings managers (KI-1097).
    pub dict_fix: Option<Arc<dyn iyakki_agent_api::DictFixFacet>>,
    /// Where Lemonade runs its models (read only): served as `CoreLemonadeCompute`, the choice is the core's own (KI-1097).
    pub lemonade_compute: Option<Arc<dyn iyakki_agent_api::LemonadeComputeFacet>>,
    /// The clusters panel's switch, GPU summary and GPU look: served as `CoreClusterRegistry`, the account and role of the connection decide (KI-1097).
    pub cluster_registry: Option<Arc<dyn iyakki_agent_api::ClusterFacet>>,
    /// The plain calls of the chat, server-place and red-sign pages: served as `CoreHelpersB4` (KI-1097); every other method of `HelpersB4` is not.
    pub helpers_b4: Option<Arc<dyn iyakki_agent_api::HelpersB4>>,
    /// The plain calls of the access, download-list, add-on plan and router pages: served as `CoreHelpersB6` (KI-1097); `git_http`, `camera_feed` and `deploy_kit` are not.
    pub helpers_b6: Option<Arc<dyn iyakki_agent_api::HelpersB6>>,
    /// The reading-aloud status, its words and the one-click speech set-ups: served as `CoreHelpersB7` (KI-1097); the recorders, players and `command_sink` are not.
    pub helpers_b7: Option<Arc<dyn iyakki_agent_api::HelpersB7>>,
    /// The core-owned audio of a connection (speech, reading aloud, the microphone behind the person's card): served as `CorePlayback`, `CoreStoryReader` and `CoreRecording` (F-SDK-6710).
    pub audio: Option<crate::served_audio::AudioOf>,
    /// The media add-on's build consent words and the tenant's codec policy for the account: served as `CoreAvBuild` (KI-1097).
    pub av_build: Option<Arc<dyn iyakki_agent_api::AvBuildFacet>>,
    /// The AI profile page (machine kind, local capability, model visibility): served as `CoreAiProfile`.
    pub ai_profile: Option<Arc<dyn iyakki_agent_api::AiProfileFacet>>,
    /// The Story page's picture-from-a-link step: served as `CoreScene`; the fetcher and the host rule are the core's (KI-1097).
    pub scene: Option<Arc<dyn iyakki_agent_api::SceneFacet>>,
    /// The Browser pages' media add-on check: served as `CoreAvAddon`; the core looks in its own data folder (KI-1097).
    pub avaddon: Option<Arc<dyn iyakki_agent_api::AvAddonFacet>>,
    /// The Apple keyboard and Touch Bar keys, written from the core's own saved settings: served as `CoreKeyboardApple` (KI-1097); the screen names no folder and no settings.
    pub keyboard_apple: Option<Arc<dyn iyakki_agent_api::KeyboardAppleFacet>>,
    /// The protected browser data of the account: served as `CoreProfileStore`; the browser key is read by the core from the account's vault and never crosses (KI-1097).
    pub profile_store: Option<Arc<dyn iyakki_agent_api::ProfileStoreFacet>>,
    /// The shell lock screen's browser data hooks (seal at lock, open at unlock, timed write-back): served as `CoreProfileLock`, the key is read by the core (KI-1097).
    pub profile_lock: Option<Arc<dyn iyakki_agent_api::ProfileLockFacet>>,
    /// The System tile's "My processes": served as `CoreProcOwner`, the account of the connection decides whose (KI-1097).
    pub proc_owner: Option<Arc<dyn iyakki_agent_api::ProcOwnerFacet>>,
    /// The machine's cameras (the installation's hub: USB cameras, saved cameras, stills, recording, motion and zones): served as `CoreCameras`, the account of the connection decides whose (F-SDK-1442, KI-28303).
    pub cameras: Option<Arc<dyn iyakki_agent_api::CamerasFacet>>,
    /// The core's Git engine (clone, fetch, pull and push of the Git app, and its address check): served as `CoreGit` and one `CoreGitBatch` for each job, every
    /// call held to the account signed in; the keys and the folders stay in the core (KI-3902).
    pub git: Option<Arc<dyn iyakki_agent_api::GitKit>>,
    /// The Developer page's direct link (USB-C, Thunderbolt): served as `CoreDirectLink`, the engine's outputs only; the raw sockets, the Thunderbolt keys and the pairing stay in the core (KI-1097).
    pub direct_link: Option<Arc<dyn iyakki_agent_api::DirectLinkB8>>,
    /// The Browser's custom request headers: served as `CoreBrowserHeaders`; the values come from the account's vault in the core and never cross, the core sends the requests that need them (KI-1097).
    pub browser_headers: Option<Arc<dyn iyakki_agent_api::BrowserHeadersFacet>>,
}

/// The secret store of the named account, made in the core.
pub type SecretStoreOf = Arc<dyn Fn(&str) -> Arc<dyn iyakki_shared::gitkeys::SecretStore> + Send + Sync>;

impl ServedParts {
    pub(crate) fn need<T: Clone>(part: &Option<T>, what: &str) -> Result<T, String> {
        part.clone().ok_or_else(|| format!("{NOT_SERVED}: this core has no {what}"))
    }
}

/// One call on a served object, the quiet value when the core cannot answer.
pub(crate) fn call<T: DeserializeOwned + Lost>(rpc: &Rpc, iface: &str, obj: u64, method: &str, args: Value) -> T {
    rpc.call::<T>(iface, obj, method, args).unwrap_or_else(|e| T::lost(&e))
}

/// The ids of the objects a call handed out (a lost call hands out none; an object that does not exist answers quietly).
fn ids(rpc: &Rpc, method: &str, args: Value) -> Vec<u64> {
    rpc.call::<Vec<u64>>("ServicesHandle", 0, method, args).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The calls of the hand-written accessors, by method name. Any other name is refused (`gen_services.rs` falls through to here).
pub(crate) fn serve_manual(root: &ServicesRoot, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
    let t: &dyn iyakki_agent_api::ServicesHandle = root.svc.as_ref();
    match method {
        "store_facets" => {
            let f = t.store_facets();
            let hub: Arc<dyn StoreHub> = f.clone();
            let updates: Arc<dyn StoreUpdates> = f.clone();
            let components: Arc<dyn StoreComponents> = f.clone();
            let drivers: Arc<dyn StoreDriverSource> = f.clone();
            let catalog: Arc<dyn StoreCatalog> = f;
            ser(&[reg.add(Obj::StoreHub(hub)), reg.add(Obj::StoreUpdates(updates)), reg.add(Obj::StoreComponents(components)), reg.add(Obj::StoreDriverSource(drivers)), reg.add(Obj::StoreCatalog(catalog))])
        }
        "platform_real" => {
            let (user,): (String,) = de(a)?;
            ser(&reg.add(Obj::PlatformApi(t.platform_real(&user, root.audit.clone()))))
        }
        "policy_of" => {
            // the person's own policy as the core reads it: what a UI-side store (the stories) holds in place of a policy the UI would name
            let (user,): (String,) = de(a)?;
            ser(&reg.policy_of(&user)?)
        }
        "remote_kit" => {
            let (user, downloads): (String, String) = de(a)?;
            let scope = ServedParts::need(&root.parts.file_scope, "file rules")?;
            let accounts = ServedParts::need(&root.parts.accounts, "accounts")?;
            let policy = accounts.get_public(&user).ok_or_else(|| format!("{NOT_SERVED}: no account {user}"))?.policy();
            let data = t.dir().to_path_buf();
            let local = local_path_rule(scope, policy, user.clone(), data.clone());
            ser(&reg.add(Obj::Served(Arc::new(RemoteKitObj(t.remote_kit(&user, &data, &downloads, local, root.audit.clone()))))))
        }
        other => crate::served_hosts::serve_hosts(root, reg, other, a.clone()).or_else(|| crate::served_person::serve_person(root, reg, other, a.clone())).or_else(|| crate::served_apps::serve_apps(root, reg, other, a.clone())).or_else(|| crate::served_flows::serve_flows(root, reg, other, a.clone())).or_else(|| crate::served_git::serve_git(root, reg, other, a)).unwrap_or_else(|| Err(format!("ServicesHandle has no call {other}"))),
    }
}

/// The rule a remote-files manager asks before it reads or writes a path of this computer: the same as the tile's own, over the core's file rules.
pub(crate) fn local_path_rule(scope: Arc<dyn iyakki_core_api::FileScope>, policy: iyakki_sec::policy::Policy, user: String, data: std::path::PathBuf) -> Arc<dyn Fn(&str, bool) -> Result<std::path::PathBuf, String> + Send + Sync> {
    Arc::new(move |text: &str, write: bool| {
        let roots = scope.roots(&policy, &user, &data);
        let expanded = std::path::PathBuf::from(roots.expand(text));
        let path = if expanded.is_absolute() { expanded } else { roots.home.join(expanded) };
        if write {
            let name = path.file_name().ok_or("that path has no file name")?.to_owned();
            let parent = std::fs::canonicalize(path.parent().ok_or("that path has no folder")?).map_err(|_| "that folder does not exist or is not allowed".to_string())?;
            let real = parent.join(name);
            if roots.contains(&parent) && roots.write_ok(&policy, &user, &real) { Ok(real) } else { Err("outside the folders your account may write to".to_string()) }
        } else {
            let real = std::fs::canonicalize(&path).map_err(|_| "not found, or not allowed".to_string())?;
            if roots.read_ok(&policy, &user, &real) { Ok(real) } else { Err("outside the folders your account may read".to_string()) }
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

impl RemoteServicesHandle {
    /// The store facets: five remote objects of the generated traits behind one handle.
    pub(crate) fn m_store_facets(&self) -> Arc<dyn iyakki_agent_api::StoreFacets> {
        let v = ids(&self.rpc, "store_facets", json!([]));
        let id = |i: usize| v.get(i).copied().unwrap_or(u64::MAX);
        Arc::new(RemoteStoreFacets {
            hub: RemoteStoreHub::new(self.rpc.clone(), id(0)),
            updates: RemoteStoreUpdates::new(self.rpc.clone(), id(1)),
            components: RemoteStoreComponents::new(self.rpc.clone(), id(2)),
            drivers: RemoteStoreDriverSource::new(self.rpc.clone(), id(3)),
            catalog: RemoteStoreCatalog::new(self.rpc.clone(), id(4)),
        })
    }

    /// The platform services (deploy, upgrade, back up, remove, connect): the core's own runner, cluster settings and audit log; every call that
    /// runs something takes the core's own approval path (`approved` is a flag the person's card set, the core still checks the plan it made).
    pub(crate) fn m_platform_real(&self, user: &str, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn iyakki_agent_api::PlatformApi> {
        let id = self.rpc.call::<u64>("ServicesHandle", 0, "platform_real", json!([user])).unwrap_or(u64::MAX);
        Arc::new(crate::gen_remote::RemotePlatformApi::new(self.rpc.clone(), id))
    }

    /// The same as [`Self::m_platform_real`]: the command runner, the cluster environment and the scratch folder a caller names are the ones of a
    /// test seam, and the UI is never given a way to run a command through the core (D-SPLIT-03-SERVED).
    pub(crate) fn m_platform_with(&self, user: &str, _run: Arc<dyn iyakki_shared::wsexec::Runner>, _env: iyakki_shared::devcluster::Env, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, _tmp: std::path::PathBuf) -> Arc<dyn iyakki_agent_api::PlatformApi> {
        self.m_platform_real(user, audit)
    }

    /// The remote files manager: the core's file rules and audit log stand in for the UI's closures.
    pub(crate) fn m_remote_kit(&self, user: &str, _data: &std::path::Path, downloads: &str, _local: Arc<dyn Fn(&str, bool) -> Result<std::path::PathBuf, String> + Send + Sync>, _audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn RemoteKit> {
        let id = self.rpc.call::<u64>("ServicesHandle", 0, "remote_kit", json!([user, downloads])).unwrap_or(u64::MAX);
        Arc::new(RemoteRemoteKit { rpc: self.rpc.clone(), obj: id })
    }
}

/// The five store facets as one object.
pub(crate) struct RemoteStoreFacets {
    hub: RemoteStoreHub,
    updates: RemoteStoreUpdates,
    components: RemoteStoreComponents,
    drivers: RemoteStoreDriverSource,
    catalog: RemoteStoreCatalog,
}

use iyakki_agent_api::{ComponentReview, WizardLine};
use iyakki_sec::policy::Policy;
use iyakki_shared::store_compapply::{ApplyResult, StoreLine};
use iyakki_shared::store_private::StatusInfo;
use iyakki_shared::store_tilehub::TileEntry;
use iyakki_shared::store_updatecheck::{CheckSettings, Report};
use std::path::{Path, PathBuf};

impl StoreHub for RemoteStoreFacets {
    fn tiles(&self, policy: &Policy, user: &str) -> Vec<TileEntry> {
        self.hub.tiles(policy, user)
    }
    fn preview_tile(&self, user: &str, dir: &Path) -> Result<TileEntry, String> {
        self.hub.preview_tile(user, dir)
    }
    fn add_dev_tile(&self, policy: &Policy, user: &str, dir: &Path) -> Result<TileEntry, String> {
        self.hub.add_dev_tile(policy, user, dir)
    }
    fn remove_dev_tile(&self, user: &str, name: &str) -> Result<(), String> {
        self.hub.remove_dev_tile(user, name)
    }
    fn wasm_tiles_enabled(&self) -> bool {
        self.hub.wasm_tiles_enabled()
    }
}
impl StoreUpdates for RemoteStoreFacets {
    fn update_report(&self) -> Option<Report> {
        self.updates.update_report()
    }
    fn update_check_due(&self, settings: &CheckSettings) -> bool {
        self.updates.update_check_due(settings)
    }
    fn update_check_run(&self, policy: &Policy, user: &str, settings: &CheckSettings, running: &str, variant: &str) -> Report {
        self.updates.update_check_run(policy, user, settings, running, variant)
    }
    fn update_announce_stores(&self) -> Vec<(String, String)> {
        self.updates.update_announce_stores()
    }
    fn pending_wizards(&self, user: &str) -> Vec<WizardLine> {
        self.updates.pending_wizards(user)
    }
}
impl StoreComponents for RemoteStoreFacets {
    fn components_channel(&self) -> String {
        self.components.components_channel()
    }
    fn components_set_channel(&self, channel: &str) -> Result<(), String> {
        self.components.components_set_channel(channel)
    }
    fn components_check_all(&self) -> Vec<StoreLine> {
        self.components.components_check_all()
    }
    fn components_check_lines(&self) -> Vec<String> {
        self.components.components_check_lines()
    }
    fn components_last_result(&self) -> Option<ApplyResult> {
        self.components.components_last_result()
    }
    fn components_review(&self, channel: &str) -> Result<ComponentReview, String> {
        self.components.components_review(channel)
    }
    fn components_apply(&self, review: &ComponentReview, user: &str) -> Result<String, String> {
        self.components.components_apply(review, user)
    }
}
impl StoreDriverSource for RemoteStoreFacets {
    fn drivers(&self) -> Arc<dyn StoreDrivers> {
        self.drivers.drivers()
    }
}
impl StoreCatalog for RemoteStoreFacets {
    fn private_store_status(&self, user: &str) -> StatusInfo {
        self.catalog.private_store_status(user)
    }
    fn permission_words(&self, permission: &str, user: &str) -> Option<String> {
        self.catalog.permission_words(permission, user)
    }
    fn stick_stores(&self) -> Vec<PathBuf> {
        self.catalog.stick_stores()
    }
    fn scaffold_project(&self, kind: &str, name: &str, root: &Path, dir: &str) -> Result<String, String> {
        self.catalog.scaffold_project(kind, name, root, dir)
    }
    fn project_version(&self, dir: &Path) -> String {
        self.catalog.project_version(dir)
    }
}

// ---------------------------------------------------------------------------------------------------------------- remote files

/// The remote files types, for the callers that name them through this crate.
pub use iyakki_tile_api::remote as remote_files;
use iyakki_tile_api::remote::{Conn, Job, JobResult, RemoteSource, TransferInfo, TransferReq};

/// The remote files manager as the UI sees it.
pub struct RemoteRemoteKit {
    pub(crate) rpc: Rpc,
    pub(crate) obj: u64,
}
impl Drop for RemoteRemoteKit {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}
impl RemoteRemoteKit {
    fn c<T: DeserializeOwned + Lost>(&self, m: &str, args: Value) -> T {
        call(&self.rpc, "RemoteKit", self.obj, m, args)
    }
}
impl RemoteSource for RemoteRemoteKit {
    fn connections(&self) -> Vec<Conn> {
        self.c("connections", json!([]))
    }
    fn save(&self, conn: &Conn, password: Option<&str>, replacing: Option<&str>) -> Result<(), String> {
        self.c("save", json!([conn, password, replacing]))
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        self.c("remove", json!([name]))
    }
    fn key_names(&self) -> Vec<String> {
        self.c("key_names", json!([]))
    }
    fn submit(&self, job: Job) -> u64 {
        self.c("submit", json!([job]))
    }
    fn take(&self, ticket: u64) -> Option<JobResult> {
        match self.rpc.call::<Option<JobResult>>("RemoteKit", self.obj, "take", json!([ticket])) {
            Ok(r) => r,
            // a job whose answer cannot be fetched has failed: the tile stops waiting for it
            Err(e) => Some(JobResult::Failed(e)),
        }
    }
    fn trust(&self, name: &str, fingerprint: &str) -> Result<(), String> {
        self.c("trust", json!([name, fingerprint]))
    }
    fn forget_host(&self, name: &str) -> Result<(), String> {
        self.c("forget_host", json!([name]))
    }
    fn close(&self, session: u64) {
        self.c::<bool>("close", json!([session]));
    }
    fn start_transfer(&self, req: &TransferReq) -> Result<u64, String> {
        self.c("start_transfer", json!([req]))
    }
    fn transfers(&self) -> Vec<TransferInfo> {
        self.c("transfers", json!([]))
    }
    fn cancel_transfer(&self, id: u64) {
        self.c::<bool>("cancel_transfer", json!([id]));
    }
    fn retry_transfer(&self, id: u64) -> Result<u64, String> {
        self.c("retry_transfer", json!([id]))
    }
    fn clear_finished(&self) {
        self.c::<bool>("clear_finished", json!([]));
    }
    fn download_dir(&self) -> String {
        self.c("download_dir", json!([]))
    }
}
/// The assistant's `remote_*` tools are built by the core's chat runs; the UI's tool chain is not wrapped.
impl RemoteKit for RemoteRemoteKit {
    fn audit(&self, action: &str, subject: &str) {
        self.c::<bool>("audit", json!([action, subject]));
    }
}

/// The core's end of [`RemoteKit`].
struct RemoteKitObj(Arc<dyn RemoteKit>);
impl Served for RemoteKitObj {
    fn iface(&self) -> &'static str {
        "RemoteKit"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = &self.0;
        match method {
            "connections" => ser(&t.connections()),
            "save" => {
                let (c, p, r): (Conn, Option<String>, Option<String>) = de(a)?;
                ser(&t.save(&c, p.as_deref(), r.as_deref()))
            }
            "remove" => {
                let (n,): (String,) = de(a)?;
                ser(&t.remove(&n))
            }
            "key_names" => ser(&t.key_names()),
            "submit" => {
                let (j,): (Job,) = de(a)?;
                ser(&t.submit(j))
            }
            "take" => {
                let (id,): (u64,) = de(a)?;
                ser(&t.take(id))
            }
            "trust" => {
                let (n, f): (String, String) = de(a)?;
                ser(&t.trust(&n, &f))
            }
            "forget_host" => {
                let (n,): (String,) = de(a)?;
                ser(&t.forget_host(&n))
            }
            "close" => {
                let (id,): (u64,) = de(a)?;
                {
                    t.close(id);
                    ser(&true)
                }
            }
            "start_transfer" => {
                let (r,): (TransferReq,) = de(a)?;
                ser(&t.start_transfer(&r))
            }
            "transfers" => ser(&t.transfers()),
            "cancel_transfer" => {
                let (id,): (u64,) = de(a)?;
                {
                    t.cancel_transfer(id);
                    ser(&true)
                }
            }
            "retry_transfer" => {
                let (id,): (u64,) = de(a)?;
                ser(&t.retry_transfer(id))
            }
            "clear_finished" => {
                t.clear_finished();
                ser(&true)
            }
            "download_dir" => ser(&t.download_dir()),
            "audit" => {
                let (a, s): (String, String) = de(a)?;
                t.audit(&a, &s);
                ser(&true)
            }
            other => Err(format!("RemoteKit has no call {other}")),
        }
    }
}
