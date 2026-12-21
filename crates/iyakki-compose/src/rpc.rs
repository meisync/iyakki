//! The root objects the real core serves over its UI socket (F-SPLIT-03, docs/development/UI-RPC-DESIGN.md section 2).
//!
//! `iyakki-ui-rpc` knows only traits. The composition root is the one place that knows which real object answers each trait, so it builds the
//! [`Host`] the core's `uiserve::served` hands to the transport (`rpc: Some`): the agent's facets (`AgentApiImpl`), the member stores of the real
//! services (through their accessors, so the core's one store answers and nothing is copied), the audit log, and the chat runs once a
//! [`RunStarter`] is given. A UI program therefore reaches exactly the roots listed here; a trait not registered answers "no such object".

use std::sync::Arc;

use iyakki_agent::contract_local::uiserve::RpcFactory;
use iyakki_agent_api::{ChatRunTable, RunStarter, ServicesHandle};
use iyakki_ui_rpc::{Host, Obj, ServicesRoot};

/// The core object the UI socket serves (`RpcRoots::with_core`): the real services of this machine with the accounts as its source of every person's
/// policy. Without the policy source every call that asks the core "do you know this account" (the kept app data, the window's folder, the host files)
/// refuses a signed-in person (KI-4800). One function for the program and its test, so the two cannot differ.
pub fn served_core(services: Arc<iyakki_agent::services::Services>, users: iyakki_agent_api::UsersRef) -> Arc<dyn iyakki_core_api::Core> {
    Arc::new(iyakki_agent::corehandle::AgentCore::new(services).with_policies(Arc::new(iyakki_chatrun::apps::StorePolicies(users))))
}

/// [`served_core`] with the audit log: the post-quantum switch (F-PQ-03) asks the accounts who is an administrator, writes its lines to the log, and every
/// accepted connection of the program becomes one `tls.group` line (F-PQ-04). The program uses this one; `served_core` stays for tests without a log.
pub fn served_core_audited(services: Arc<iyakki_agent::services::Services>, users: iyakki_agent_api::UsersRef, audit: Arc<dyn iyakki_core_api::AuditSink>) -> Arc<dyn iyakki_core_api::Core> {
    use iyakki_core_api::PolicySource;
    let policies = Arc::new(iyakki_chatrun::apps::StorePolicies(users));
    let for_pq = policies.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| for_pq.policy_of(u));
    // the media player of SDK apps (the SAMPLE Media pane reads `core_media` of this core): the installation's one player (KI-13101)
    Arc::new(iyakki_agent::corehandle::AgentCore::new(services).with_policies(policies).with_pq(policy_of.clone(), audit.clone()).with_shared_media(audit.clone(), policy_of.clone()).with_browser_guards(audit, policy_of))
}

/// The machine handle the UI program's Settings calls run over: the raw handle behind the broker, as the caller `settings` (a built-in app) for
/// the person `iyakki-ui`, so the broker's table and its access log decide every change exactly as they do for the Settings app in the core's own
/// screen (D-SPLIT-03-ENV). `data` holds the broker's approvals and log.
pub fn ui_os(raw: Arc<dyn iyakki_core_api::Os>, data: &std::path::Path) -> Arc<dyn iyakki_core_api::Os> {
    ui_os_with_card(raw, data, None)
}

/// [`ui_os`] with the card a press at the screen answers (KI-5958): the hard asks of the fleet pages are made here, at the core. Without a card
/// every hard ask is refused with `no_card`.
pub fn ui_os_with_card(raw: Arc<dyn iyakki_core_api::Os>, data: &std::path::Path, card: Option<Arc<iyakki_core_api::guarded::GestureCard>>) -> Arc<dyn iyakki_core_api::Os> {
    use iyakki_core_api::broker::{Caller, CallerKind};
    let card: Option<Arc<dyn iyakki_core_api::broker::CardAsk>> = card.map(|c| c as Arc<dyn iyakki_core_api::broker::CardAsk>);
    let (broker, _log) = iyakki_shared::accessbroker::local(data, card);
    let caller = Caller { app: "settings".into(), kind: CallerKind::Builtin, person: "iyakki-ui".into(), device: "this".into() };
    Arc::new(iyakki_core_api::guarded::GuardedOs::new(raw, broker, caller))
}

/// The card a press at the machine's own screen answers at the core (KI-5958): a person's own press answers it; a key or tap a paired computer
/// sent only at the trust level the core reads for its name in the developer-mode list (D-DEV-TRUST-1), one audit line per answer (names only).
pub fn press_card(audit: Arc<dyn iyakki_agent_api::AuditApi>, data: &std::path::Path) -> Arc<iyakki_core_api::guarded::GestureCard> {
    struct Lookup {
        audit: Arc<dyn iyakki_agent_api::AuditApi>,
        data: std::path::PathBuf,
    }
    impl iyakki_core_api::devtrust::TrustedDevLookup for Lookup {
        fn level(&self, computer: &str) -> iyakki_core_api::devtrust::DevLevel {
            iyakki_shared::devmode_types::trusted::level_of(&iyakki_agent::devmode::DevMode::open(&self.data).trusted_list(), computer)
        }
        fn note(&self, computer: &str, level: iyakki_core_api::devtrust::DevLevel, card: &str, app: &str) {
            self.audit.record("iyakki-ui", "devmode.card", &format!("{card} answered yes for {app} by {} trust of {computer}", level.word()));
        }
    }
    let card = Arc::new(iyakki_core_api::guarded::GestureCard::new(std::time::Duration::from_secs(1)));
    card.set_trust(Arc::new(Lookup { audit, data: data.to_path_buf() }));
    card
}

/// What the core serves as roots.
#[derive(Clone, Default)]
pub struct RpcRoots {
    audit: Option<Arc<dyn iyakki_agent_api::AuditApi>>,
    accounts: Option<Arc<dyn iyakki_agent_api::AccountsApi>>,
    runs: Option<Arc<dyn RunStarter>>,
    /// My IYAKKI of a person, built from the core's own context (KI-24700).
    mine: Option<iyakki_ui_rpc::MineHook>,
    file_scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    host: Option<Arc<dyn iyakki_core_api::HostApi>>,
    core: Option<Arc<dyn iyakki_core_api::Core>>,
    env: Option<iyakki_ui_rpc::CoreEnv>,
    player: Option<Arc<dyn iyakki_agent_api::MediaPlay>>,
    web: Option<Arc<iyakki_websession::Broker>>,
    modes: Option<Arc<iyakki_shared::remotemodes::ModeBook>>,
    webengine: Option<Arc<dyn iyakki_agent_api::WebEngineHost>>,
    ext_login: Option<Arc<dyn iyakki_agent_api::ExtLoginFacet>>,
    tool_wraps: Option<Arc<dyn iyakki_agent_api::ToolWrapFacet>>,
    ntp: Option<Arc<dyn iyakki_agent_api::NtpFacet>>,
    update_centre: Option<Arc<dyn iyakki_agent_api::UpdateCentre>>,
    feature_ledger: Option<Arc<dyn iyakki_agent_api::FeatureLedger>>,
    work: Option<Arc<dyn iyakki_agent_api::WorkApi>>,
    handsoff: Option<Arc<dyn iyakki_agent_api::HandsOffFacet>>,
    power_read: Option<Arc<dyn iyakki_agent_api::PowerReadFacet>>,
    sharing: Option<Arc<dyn iyakki_shared::sharing::control::Backend>>,
    checkup_read: Option<Arc<dyn iyakki_agent_api::CheckupFacet>>,
    build_volume: Option<Arc<dyn iyakki_buildvol::BuildVolume>>,
    direct_link: Option<Arc<dyn iyakki_agent_api::DirectLinkB8>>,
    git: Option<Arc<dyn iyakki_agent_api::GitKit>>,
    quick_program: Option<std::path::PathBuf>,
    /// The audio objects of a connection (default: the core's own services, devices and story reader; a test gives made-up ones). F-SDK-6710.
    audio: Option<iyakki_ui_rpc::AudioOf>,
    /// The one speaker and one microphone of the machine: shared by every connection this core serves (a new `RpcRoots` clone keeps the same gate).
    audio_gate: Arc<iyakki_ui_rpc::AudioGate>,
    /// The card a press at the screen answers at the core (KI-5958).
    press_card: Option<Arc<iyakki_core_api::guarded::GestureCard>>,
    /// The machine's cameras (default: the installation's hub over this computer's own cameras; a test gives made-up ones).
    cameras: Option<Arc<dyn iyakki_agent_api::CamerasFacet>>,
}

impl RpcRoots {
    pub fn new() -> RpcRoots {
        RpcRoots::default()
    }

    /// Serve the audit log of the shell as the `AuditApi` root.
    pub fn with_audit(mut self, a: Arc<dyn iyakki_agent_api::AuditApi>) -> RpcRoots {
        self.audit = Some(a);
        self
    }

    /// Serve the machine's accounts as the `AccountsApi` root, wrapped in [`iyakki_agent_api::AccountsGuarded`]: the actor of a change is read again from
    /// the core's own store by name (the role in a `Session` sent over the socket is ignored) and the password hash is never on the wire.
    pub fn with_accounts(mut self, a: Arc<dyn iyakki_agent_api::AccountsApi>) -> RpcRoots {
        self.accounts = Some(Arc::new(iyakki_agent_api::AccountsGuarded(a)));
        self
    }

    /// The same, for the accounts a shell holds as a [`iyakki_agent_api::UsersRef`].
    pub fn with_users(self, u: iyakki_agent_api::UsersRef) -> RpcRoots {
        self.with_accounts(Arc::new(iyakki_agent_api::UsersAsApi(u)))
    }

    /// The core's own machine handle and accounts, passed in place of the objects and closures a UI program would supply for the fleet, router,
    /// SFTP and sound-preview calls (D-SPLIT-03-ENV). `os` should be the guarded handle of the identity those pages use, so the broker's table
    /// still decides what the UI program may change. Without it those calls answer "not served over the UI socket".
    pub fn with_env(mut self, os: Arc<dyn iyakki_core_api::Os>, users: iyakki_agent_api::UsersRef) -> RpcRoots {
        self.env = Some(iyakki_ui_rpc::CoreEnv::new(os, users));
        self
    }

    /// The card a press at the machine's own screen answers for the fleet pages' calls (KI-5958); the same card the core's `ui_os_with_card` handle asks.
    pub fn with_press_card(mut self, c: Arc<iyakki_core_api::guarded::GestureCard>) -> RpcRoots {
        self.press_card = Some(c);
        self
    }

    /// The media player the UI program's MEDIA tile plays through (default: the core's one shared player, `iyakki_agent::media::shared()`; a test gives its own).
    pub fn with_player(mut self, p: Arc<dyn iyakki_agent_api::MediaPlay>) -> RpcRoots {
        self.player = Some(p);
        self
    }

    /// Serve the core's browser sessions to the program `iyakki-ui` as the root object `WebSessions` (F-SDK-1421, mode 2 of the remote client): the
    /// program takes the open commands the core queues, redeems the core-minted tokens and reports the pictures. The broker's audit lines go to the
    /// audit log given with [`RpcRoots::with_audit`] (call that first).
    pub fn with_web_sessions(mut self, b: Arc<iyakki_websession::Broker>) -> RpcRoots {
        if let Some(a) = self.audit.clone() {
            b.set_audit(Arc::new(move |who: &str, event: &str, detail: &str| a.record(who, event, detail)));
        }
        self.web = Some(b);
        self
    }

    /// Serve the remote client mode picker to the program `iyakki-ui` as the root object `ClientModes` (F-SDK-1424): the Settings page reads and changes
    /// the machine default and the person's own choice through it, as the person the core bound to the connection.
    pub fn with_client_modes(mut self, b: Arc<iyakki_shared::remotemodes::ModeBook>) -> RpcRoots {
        self.modes = Some(b);
        self
    }

    /// The full web engine the UI program's Browser tile opens pages in (default: the core's own, `iyakki_agent::webengine_host::RealWebEngine`; a test gives its own).
    pub fn with_webengine(mut self, e: Arc<dyn iyakki_agent_api::WebEngineHost>) -> RpcRoots {
        self.webengine = Some(e);
        self
    }

    /// The sign-in of the external agents the UI program's Settings page runs through (default: the core's own, `iyakki_agent::facets_s6b::RealExtLogin`; a test gives its own).
    pub fn with_ext_login(mut self, e: Arc<dyn iyakki_agent_api::ExtLoginFacet>) -> RpcRoots {
        self.ext_login = Some(e);
        self
    }

    /// The clock from the network of the Settings > Time page (default: the core's own, `iyakki_agent::facets_b2::RealNtp`; a test gives its own).
    pub fn with_ntp(mut self, n: Arc<dyn iyakki_agent_api::NtpFacet>) -> RpcRoots {
        self.ntp = Some(n);
        self
    }

    /// The system update centre the UI program's Settings > System update runs through (default: the core's own, `devmode::centre::Centre::real` over its data
    /// folder; a test gives its own). F-SDK-7494, KI-3922; remove with served_updatecentre.rs.
    /// What the kernel offers about power (default: the core's own `/sys`, `iyakki_agent::facets_b2::RealPowerRead::real()`; a test gives a made-up tree). KI-4027.
    /// What the machine check-up reads (default: the core's own machine, `iyakki_agent::facets_b0::RealB0`; a test gives a made-up one). KI-9172.
    pub fn with_checkup_read(mut self, c: Arc<dyn iyakki_agent_api::CheckupFacet>) -> RpcRoots {
        self.checkup_read = Some(c);
        self
    }
    /// The sharing backend the core serves (default: the real one over the core's data folder; a test gives a made-up machine). KI-45001.
    pub fn with_sharing(mut self, b: Arc<dyn iyakki_shared::sharing::control::Backend>) -> RpcRoots {
        self.sharing = Some(b);
        self
    }
    pub fn with_power_read(mut self, p: Arc<dyn iyakki_agent_api::PowerReadFacet>) -> RpcRoots {
        self.power_read = Some(p);
        self
    }
    /// The Hands-off settings the core serves (default: the real one over the core's store and the person's vault names; a test gives its own). F-IDE-84.
    pub fn with_handsoff(mut self, h: Arc<dyn iyakki_agent_api::HandsOffFacet>) -> RpcRoots {
        self.handsoff = Some(h);
        self
    }
    /// The feature ledger the core serves (default: the real one over each person's own home; a test gives its own). F-IDE-72.
    /// The work ledger the core serves (default: the real one over each person's own home; a test gives its own). F-IDE-92, F-IDE-93.
    pub fn with_work(mut self, w: Arc<dyn iyakki_agent_api::WorkApi>) -> RpcRoots {
        self.work = Some(w);
        self
    }

    pub fn with_feature_ledger(mut self, l: Arc<dyn iyakki_agent_api::FeatureLedger>) -> RpcRoots {
        self.feature_ledger = Some(l);
        self
    }

    pub fn with_update_centre(mut self, c: Arc<dyn iyakki_agent_api::UpdateCentre>) -> RpcRoots {
        self.update_centre = Some(c);
        self
    }

    /// The build volume the UI program's chat and pages make and read (default: the handle the core installed, `iyakki_buildvol::installed`; a test gives its own).
    pub fn with_build_volume(mut self, v: Arc<dyn iyakki_buildvol::BuildVolume>) -> RpcRoots {
        self.build_volume = Some(v);
        self
    }

    /// The direct link machine the UI program's Developer page is served from (default: the core's own, `iyakki_agent::facets_b8::RealDirectLinkB8`: raw sockets, sysfs and the Thunderbolt key store; a test gives a made-up machine).
    pub fn with_direct_link(mut self, d: Arc<dyn iyakki_agent_api::DirectLinkB8>) -> RpcRoots {
        self.direct_link = Some(d);
        self
    }

    /// The Git engine the UI program's Git jobs run through (default: the core's own, `iyakki_agent::facets_b6::GitKitReal`; a test gives its own, for example one that lets a local folder be cloned).
    pub fn with_git_kit(mut self, k: Arc<dyn iyakki_agent_api::GitKit>) -> RpcRoots {
        self.git = Some(k);
        self
    }

    /// The Linux app-image tool the UI program's "Make an image app" button runs through (default: the core's own, `iyakki_agent::facets_b2::RealToolWraps`; a test gives its own).
    pub fn with_tool_wraps(mut self, t: Arc<dyn iyakki_agent_api::ToolWrapFacet>) -> RpcRoots {
        self.tool_wraps = Some(t);
        self
    }

    /// The core-owned audio the UI program's reading, speaking and dictation run through (default: the core's own voice settings, play command, recorders and
    /// story reader over the machine's one speaker and microphone; a test gives made-up devices). F-SDK-6710; remove with served_audio.rs.
    pub fn with_audio(mut self, a: iyakki_ui_rpc::AudioOf) -> RpcRoots {
        self.audio = Some(a);
        self
    }

    /// The program the core's installer jobs run (F-SDK-7400). Left out, the core runs its own program; a test gives a fake installer. Never a call's choice.
    pub fn with_quick_program(mut self, program: std::path::PathBuf) -> RpcRoots {
        self.quick_program = Some(program);
        self
    }

    /// Serve chat runs through `starter` (the core's own tool chain).
    pub fn with_runs(mut self, s: Arc<dyn RunStarter>) -> RpcRoots {
        self.runs = Some(s);
        self
    }

    /// Serve My IYAKKI of a person from the core's own context (`iyakki_compose::mine_hook`).
    pub fn with_mine(mut self, h: iyakki_ui_rpc::MineHook) -> RpcRoots {
        self.mine = Some(h);
        self
    }

    /// The cameras the core serves to the UI program instead of this computer's own (a test gives a made-up machine).
    pub fn with_cameras(mut self, c: Arc<dyn iyakki_agent_api::CamerasFacet>) -> RpcRoots {
        self.cameras = Some(c);
        self
    }

    /// The machine's file rules, for the served forms that judge a path (`ServicesHandle::remote_kit` over the socket).
    pub fn with_file_scope(mut self, f: Arc<dyn iyakki_core_api::FileScope>) -> RpcRoots {
        self.file_scope = Some(f);
        self
    }

    /// The machine's host, for the terminals (the host a UI named is never used).
    pub fn with_host(mut self, h: Arc<dyn iyakki_core_api::HostApi>) -> RpcRoots {
        self.host = Some(h);
        self
    }

    /// The core's own handle, whose sound facets (mixer, output selector, cues, sound route) the UI program asks over the socket.
    pub fn with_core(mut self, c: Arc<dyn iyakki_core_api::Core>) -> RpcRoots {
        self.core = Some(c);
        self
    }

    /// What the served forms take from the core instead of from the UI. `svc` is the core's own services: the terminal of the core contract is
    /// built over them and over the machine's accounts (the policy of an account is read here, never taken from the UI).
    fn parts(&self, svc: Option<&Arc<iyakki_agent::services::Services>>) -> iyakki_ui_rpc::ServedParts {
        let core_terminal: Option<Arc<dyn iyakki_core_api::Terminal>> = match (svc, &self.accounts) {
            (Some(svc), Some(accounts)) => {
                let t = iyakki_agent::terminalfacet::Terminals::shared(svc.clone());
                t.set_policies(Arc::new(AccountPolicies(accounts.clone())));
                Some(t)
            }
            _ => None,
        };
        let secret_store: Option<iyakki_ui_rpc::SecretStoreOf> = svc.map(|svc| {
            let svc = svc.clone();
            let f: iyakki_ui_rpc::SecretStoreOf = Arc::new(move |user: &str| Arc::new(iyakki_agent::gitkeys::ServicesStore::new(&svc, user)));
            f
        });
        // the person's shared folders are made here, from the account's own role and policy (F-SPLIT-10)
        let shares: Option<iyakki_ui_rpc::SharesOf> = svc.map(|s| {
            let data = s.dir().to_path_buf();
            let manager: Arc<dyn Fn(&str, bool, &iyakki_sec::policy::Policy, Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn iyakki_agent_api::SharedFolderMgr> + Send + Sync> = Arc::new(move |user, admin, policy, audit| {
                let allow = iyakki_agent::sharedfolder::allow_fn_for(admin, policy.clone(), user, &data);
                let scope = iyakki_agent::sharedfolder::scope_for(admin, user, &data);
                iyakki_agent::sharedfolder::for_user(&data, user, audit, allow, scope)
            });
            iyakki_ui_rpc::SharesOf { manager, lan: Arc::new(iyakki_agent::sharedfolder::lan_addresses) }
        });
        // the one media player of the machine, as the MEDIA tile of the UI program plays through it (KI-1094)
        let player: Option<iyakki_ui_rpc::PlayerOf> = svc.map(|s| {
            let p: Arc<dyn iyakki_agent_api::MediaPlay> = self.player.clone().unwrap_or_else(|| iyakki_agent::media::shared());
            iyakki_ui_rpc::PlayerOf { player: p, data: s.dir().to_path_buf(), samples: Arc::new(iyakki_shared::media::samples_dir) }
        });
        // the core's web engine: the helper, the profile folders and the sessions of the Browser tile are the core's (KI-1095)
        let webengine: Option<iyakki_ui_rpc::WebEngineOf> = svc.map(|s| {
            let e: Arc<dyn iyakki_agent_api::WebEngineHost> = self.webengine.clone().unwrap_or_else(|| Arc::new(iyakki_agent::webengine_host::RealWebEngine));
            iyakki_ui_rpc::WebEngineOf::new(e, s.dir().to_path_buf())
        });
        // the core's sign-in of the external agents: the vendor's program, its home and its environment are the core's (F-SDK-6700)
        let ext_login: Option<Arc<dyn iyakki_agent_api::ExtLoginFacet>> = svc.map(|_| self.ext_login.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_s6b::RealExtLogin)));
        // the core's Linux app-image tool: built here from the account's own policy, the card token is the core's (F-SDK-6720)
        let tool_wraps: Option<Arc<dyn iyakki_agent_api::ToolWrapFacet>> = svc.map(|_| self.tool_wraps.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_b2::RealToolWraps)));
        // the core's hardware firmware, GPU page and sound probe (KI-1097): the real facets of the core, served one object each
        let hw_firmware: Option<Arc<dyn iyakki_agent_api::HwFirmwareFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::HwFirmwareFacet>);
        let gpu_page: Option<Arc<dyn iyakki_agent_api::GpuPageFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealGpuPage) as Arc<dyn iyakki_agent_api::GpuPageFacet>);
        let checkup_read: Option<Arc<dyn iyakki_agent_api::CheckupFacet>> = svc.map(|_| self.checkup_read.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_b0::RealB0)));
        let quick_card: Option<Arc<dyn iyakki_agent_api::QuickInstallFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b0::RealB0) as Arc<dyn iyakki_agent_api::QuickInstallFacet>);
        let power_read: Option<Arc<dyn iyakki_agent_api::PowerReadFacet>> = svc.map(|_| self.power_read.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_b2::RealPowerRead::real())));
        let sharing: Option<Arc<dyn iyakki_shared::sharing::control::Backend>> = svc.map(|s| self.sharing.clone().unwrap_or_else(|| Arc::new(iyakki_agent::sharing::control::FileBackend { data: s.dir().to_path_buf() })));
        let ide_browser: Option<Arc<dyn iyakki_agent_api::IdeAddressFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealIdeBrowser) as Arc<dyn iyakki_agent_api::IdeAddressFacet>);
        let sound_probe: Option<Arc<dyn iyakki_agent_api::SoundProbeFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_s6b::RealSoundProbe) as Arc<dyn iyakki_agent_api::SoundProbeFacet>);
        // the core's own firewall engine and blocked-connection log, as the UI program's Firewall pages read and change it (F-SPLIT-10)
        let firewall: Option<Arc<dyn iyakki_fw::remote::FirewallApi>> = Some(Arc::new(iyakki_fw::remote::LocalFirewall::global()));
        // the Browser's graphics, the client devices and the wake word's browser-session flag: the core's own (KI-1097); the UI never names a folder
        let web_graphics: Option<Arc<dyn iyakki_agent_api::WebGraphicsFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealWebGraphics) as Arc<dyn iyakki_agent_api::WebGraphicsFacet>);
        let client_media: Option<Arc<dyn iyakki_agent_api::ClientMediaFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b3::RealClientMedia) as Arc<dyn iyakki_agent_api::ClientMediaFacet>);
        let browser_source: Option<Arc<dyn iyakki_agent_api::BrowserSourceFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b3::RealBrowserSource) as Arc<dyn iyakki_agent_api::BrowserSourceFacet>);
        // the core's program runner for the UI program's terminal and pages (KI-1106): the real runner, behind the full-terminal check of CoreExec
        // the plain calls of AgentSettings (time server rules, file rules): the core's own functions, behind the account checks of CoreSettings (KI-1097)
        let settings: Option<Arc<dyn iyakki_agent_api::AgentSettings>> = svc.map(|_| Arc::new(iyakki_agent::AgentApiImpl) as Arc<dyn iyakki_agent_api::AgentSettings>);
        let exec: Option<Arc<dyn iyakki_agent_api::ExecFacet>> = svc.map(|_| Arc::new(iyakki_agent::agentfacets::RealExec) as Arc<dyn iyakki_agent_api::ExecFacet>);
        // the core's workspace lock of the AI IDE (KI-1097): the lock files are written by the core, for the account of the connection
        let workspace_locks: Option<Arc<dyn iyakki_agent_api::WorkspaceLocks>> = svc.map(|_| Arc::new(iyakki_agent::agentfacets::RealLocks) as Arc<dyn iyakki_agent_api::WorkspaceLocks>);
        // the core's system update centre over its own data folder (F-SDK-7494, KI-3922)
        let update_centre: Option<Arc<dyn iyakki_agent_api::UpdateCentre>> = svc.map(|s| self.update_centre.clone().unwrap_or_else(|| iyakki_agent::devmode::centre::Centre::real(s.dir()).into_facet()));
        // F-IDE-84: Hands-off settings over the core's store; the vault is offered by NAME only (`user_names`), the audit line is the core's
        let handsoff: Option<Arc<dyn iyakki_agent_api::HandsOffFacet>> = svc.map(|s| {
            self.handsoff.clone().unwrap_or_else(|| {
                let (names_svc, audit) = (s.clone(), self.audit.clone());
                let names: iyakki_agent::devmode::handsoff_facet::VaultNames = Arc::new(move |user| names_svc.user_names(user).map_err(|e| format!("your vault cannot be listed: {e}")));
                let audit: iyakki_agent::devmode::handsoff_facet::Audit = Arc::new(move |user, e, d| {
                    if let Some(a) = &audit {
                        a.record(user, e, d);
                    }
                });
                Arc::new(iyakki_agent::devmode::handsoff_facet::RealHandsOffFacet::new(s.dir(), names, audit))
            })
        });
        // F-IDE-106: the re-check of the remembered workspace applies the account's own folders (its policy, read from the machine's accounts)
        let accounts_for_ledger = self.accounts.clone();
        let feature_ledger: Option<Arc<dyn iyakki_agent_api::FeatureLedger>> = svc.map(|s| {
            self.feature_ledger.clone().unwrap_or_else(|| {
                let ledger = iyakki_agent::featuresledger_facet::RealFeatureLedger::new(s.dir());
                Arc::new(match accounts_for_ledger {
                    Some(a) => ledger.with_policy(Arc::new(move |user: &str| a.get_public(user).map(|u| u.policy()))),
                    None => ledger,
                })
            })
        });
        let work: Option<Arc<dyn iyakki_agent_api::WorkApi>> = svc.map(|s| self.work.clone().unwrap_or_else(|| Arc::new(iyakki_agent::work_facet::RealWork::new(s.dir()))));
        let build_volume: Option<Arc<dyn iyakki_buildvol::BuildVolume>> = svc.map(|_| self.build_volume.clone().unwrap_or_else(iyakki_buildvol::installed));
        let ntp: Option<Arc<dyn iyakki_agent_api::NtpFacet>> = svc.map(|_| self.ntp.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_b2::RealNtp)));
        // the core's calendar: the events and alarms of each person in the core's own store, the clock and zone the core's (F-SDK-8700)
        let calendar_store: Option<Arc<dyn iyakki_core_api::calendar::CalendarStorage>> = svc.map(|s| Arc::new(iyakki_ui_rpc::CoreCalendarStorage::real(s.calendar.clone())) as Arc<dyn iyakki_core_api::calendar::CalendarStorage>);
        // the core's direct link (USB-C, Thunderbolt) and the Browser's custom headers: the machine, the vault and the sending are the core's (KI-1097)
        let direct_link: Option<Arc<dyn iyakki_agent_api::DirectLinkB8>> = svc.map(|_| self.direct_link.clone().unwrap_or_else(|| Arc::new(iyakki_agent::facets_b8::RealDirectLinkB8)));
        let browser_headers: Option<Arc<dyn iyakki_agent_api::BrowserHeadersFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::BrowserHeadersFacet>);
        // the core's Git engine: the jobs, the keys and the folders of the Git app are the core's (KI-3902)
        let git: Option<Arc<dyn iyakki_agent_api::GitKit>> = svc.map(|s| self.git.clone().unwrap_or_else(|| iyakki_agent_api::ServicesB6::git_kit(s)));
        let context_intent: Option<Arc<dyn iyakki_agent_api::ContextIntentFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::ContextIntentFacet>);
        // the core's speech engines for the voice test: the program and the player come from the saved voice setting, never from the screen (KI-1097)
        let host_engines: Option<Arc<dyn iyakki_agent_api::HostEnginesFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::HostEnginesFacet>);
        // the core's own process list for the System tile's My processes (KI-1097): the core reads /proc for the account of the connection
        let proc_owner: Option<Arc<dyn iyakki_agent_api::ProcOwnerFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealProcOwner) as Arc<dyn iyakki_agent_api::ProcOwnerFacet>);
        // the core's dictation text fix (KI-1097): the model is the saved one of Settings, never the screen's
        let dict_fix: Option<Arc<dyn iyakki_agent_api::DictFixFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealDictFix) as Arc<dyn iyakki_agent_api::DictFixFacet>);
        // the core's Lemonade GPU/CPU choice read for the Models page (KI-1097): the core reads its own data folder, never the screen's
        let lemonade_compute: Option<Arc<dyn iyakki_agent_api::LemonadeComputeFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealLemonadeCompute) as Arc<dyn iyakki_agent_api::LemonadeComputeFacet>);
        // the core's cluster registry for the Settings pages (KI-1097): the account and its role come from the connection, never from the screen
        let cluster_registry: Option<Arc<dyn iyakki_agent_api::ClusterFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealClusters) as Arc<dyn iyakki_agent_api::ClusterFacet>);
        // the core's browser-profile store and its screen lock (KI-1097): the vault key never crosses the socket
        let profile_store: Option<Arc<dyn iyakki_agent_api::ProfileStoreFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b2::RealProfileStore) as Arc<dyn iyakki_agent_api::ProfileStoreFacet>);
        let profile_lock: Option<Arc<dyn iyakki_agent_api::ProfileLockFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b3::RealProfileLock) as Arc<dyn iyakki_agent_api::ProfileLockFacet>);
        // the machine's cameras for the UI program's CAMERAS app: the installation's hub of the core, never a camera opened by the program (F-SDK-1442, KI-28303)
        let cameras: Option<Arc<dyn iyakki_agent_api::CamerasFacet>> = svc.map(|s| {
            if let Some(c) = &self.cameras {
                return c.clone();
            }
            let scope: Arc<dyn iyakki_core_api::FileScope> = self.file_scope.clone().unwrap_or_else(|| Arc::new(iyakki_agent::corehandle::LocalFileScope));
            Arc::new(crate::cameras_served::CoreCameras::real(s.b4(), self.accounts.clone(), self.audit.clone(), scope, s.dir())) as Arc<dyn iyakki_agent_api::CamerasFacet>
        });
        let helpers_b4: Option<Arc<dyn iyakki_agent_api::HelpersB4>> = svc.map(|_| Arc::new(iyakki_agent::facets_b4::RealHelpersB4) as Arc<dyn iyakki_agent_api::HelpersB4>);
        let helpers_b6: Option<Arc<dyn iyakki_agent_api::HelpersB6>> = svc.map(|_| Arc::new(iyakki_agent::facets_b6::RealHelpersB6) as Arc<dyn iyakki_agent_api::HelpersB6>);
        // the core-owned audio objects: the core's own voice settings, play command, microphone and story reader behind one gate for the whole machine (F-SDK-6710)
        let audio: Option<iyakki_ui_rpc::AudioOf> = self.audio.clone().or_else(|| {
            svc.map(|s| {
                let env: Arc<dyn ServicesHandle> = s.clone();
                iyakki_ui_rpc::AudioOf::new(Arc::new(iyakki_ui_rpc::SvcEnv(env)), Arc::new(iyakki_agent::facets_b7::RealHelpersB7), Arc::new(iyakki_agent::facets_b1::RealB1)).with_gate(self.audio_gate.clone())
            })
        });
        let helpers_b7: Option<Arc<dyn iyakki_agent_api::HelpersB7>> = svc.map(|_| Arc::new(iyakki_agent::facets_b7::RealHelpersB7) as Arc<dyn iyakki_agent_api::HelpersB7>);
        let av_build: Option<Arc<dyn iyakki_agent_api::AvBuildFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::AvBuildFacet>);
        let ai_profile: Option<Arc<dyn iyakki_agent_api::AiProfileFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::AiProfileFacet>);
        let scene: Option<Arc<dyn iyakki_agent_api::SceneFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b1::RealB1) as Arc<dyn iyakki_agent_api::SceneFacet>);
        let avaddon: Option<Arc<dyn iyakki_agent_api::AvAddonFacet>> = svc.map(|_| Arc::new(iyakki_agent::facets_b3::RealAvAddon) as Arc<dyn iyakki_agent_api::AvAddonFacet>);
        // the Apple keyboard keys follow the core's own saved settings: the screen names no folder and no settings (KI-1097)
        let keyboard_apple: Option<Arc<dyn iyakki_agent_api::KeyboardAppleFacet>> = svc.map(|s| Arc::new(iyakki_agent::facets_b2::SavedKeyboardApple::new(s.clone())) as Arc<dyn iyakki_agent_api::KeyboardAppleFacet>);
        iyakki_ui_rpc::ServedParts { audio, settings, direct_link, browser_headers, helpers_b4, helpers_b6, helpers_b7, av_build, ai_profile, scene, avaddon, keyboard_apple, profile_store, profile_lock, cluster_registry, lemonade_compute, dict_fix, proc_owner, git, exec, tool_wraps, workspace_locks, context_intent, host_engines, cameras, ntp, calendar_store, update_centre, feature_ledger, work, handsoff, build_volume, hw_firmware, gpu_page, power_read, sharing, ide_browser, checkup_read, quick_card, sound_probe, firewall, shares, player, webengine, ext_login, web_graphics, client_media, browser_source, accounts: self.accounts.clone(), file_scope: self.file_scope.clone(), host: self.host.clone(), core: self.core.clone(), core_terminal, secret_store, devmode: Some(Arc::new(iyakki_agent::agentfacets::RealDevMode)), devmode_api: svc.map(|s| iyakki_agent::devmode::facet::open(s.dir())) }
    }

    /// The names of the roots a host built over these services would register (what a UI can ask for), sorted.
    pub fn root_names(&self) -> Vec<&'static str> {
        let mut v = ROOTS.to_vec();
        if self.audit.is_some() {
            v.push("AuditApi");
        }
        if self.accounts.is_some() {
            v.push("AccountsApi");
        }
        if self.runs.is_some() {
            v.push("ChatRuns");
        }
        if self.web.is_some() {
            v.push("WebSessions");
        }
        if self.modes.is_some() {
            v.push("ClientModes");
        }
        v.sort_unstable();
        v
    }

    /// The audit callback the core passes for the `ServicesHandle` calls that carry one in the trait (the UI never sends its own): a line of the
    /// shell's audit log under the UI program's name; without an audit log given, nothing is written (a core built for tests).
    fn audit_fn(&self) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
        match self.audit.clone() {
            Some(a) => Arc::new(move |event: &str, detail: &str| a.record("iyakki-ui", event, detail)),
            None => Arc::new(|_: &str, _: &str| {}),
        }
    }

    /// The host for one set of services (the terminal of the core contract is served only by [`RpcRoots::host_over`]).
    pub fn host(&self, svc: Arc<dyn ServicesHandle>) -> Arc<Host> {
        self.host_with(svc, None)
    }

    /// The host for the real services of this core.
    pub fn host_over(&self, svc: &Arc<iyakki_agent::services::Services>) -> Arc<Host> {
        let h: Arc<dyn ServicesHandle> = svc.clone();
        // a UI program that connects after a core restart finds the speaker registered too (the call is idempotent)
        install_bluetooth_speaker(svc);
        self.host_with(h, Some(svc))
    }

    fn host_with(&self, svc: Arc<dyn ServicesHandle>, real: Option<&Arc<iyakki_agent::services::Services>>) -> Arc<Host> {
        use iyakki_agent_api as api;
        let agent = Arc::new(iyakki_agent::AgentApiImpl);
        let mut h = Host::new()
            .with_root(Obj::AgentDisplay(agent.clone()))
            .with_root(Obj::AgentFiles(agent.clone()))
            .with_root(Obj::AgentStore(agent.clone()))
            .with_root(Obj::AgentFacetsB2(agent.clone()))
            .with_root(Obj::AgentFacetsB4(agent.clone()))
            .with_root(Obj::AgentFacetsB6(agent.clone()))
            .with_root(Obj::AgentFacetsB7(agent.clone()))
            .with_root(Obj::AgentFacetsB8(agent.clone()))
            .with_root(Obj::AgentFacetsS6B(agent))
            .with_root(Obj::InboxApi(Arc::new(api::InboxVia(svc.clone()))))
            .with_root(Obj::CalendarApi(Arc::new(api::CalendarVia(svc.clone()))))
            .with_root(Obj::StudyApi(Arc::new(api::StudyVia(svc.clone()))))
            .with_root(Obj::SecretsApi(Arc::new(api::SecretsVia(svc.clone()))))
            .with_root(Obj::DevWatchApi(Arc::new(api::DevWatchVia(svc.clone()))))
            .with_root(Obj::BrowserStateApi(Arc::new(api::BrowserStateVia(svc.clone()))))
            .with_root(Obj::SettingsApi(Arc::new(api::SettingsVia(svc.clone()))))
            .with_root(Obj::KnowledgeBaseApi(Arc::new(api::KnowledgeBaseVia(svc.clone()))))
            .with_root(Obj::ConsentApi(Arc::new(api::ConsentVia(svc.clone()))))
            .with_root(Obj::BrowserJobsApi(Arc::new(api::BrowserJobsVia(svc.clone()))))
            .with_root(Obj::ScreenCaptureApi(Arc::new(api::ScreenCaptureVia(svc.clone()))))
            .with_root(Obj::DevToolsApi(Arc::new(api::DevToolsVia(svc.clone()))))
            .with_root(Obj::SecretRequestsApi(Arc::new(api::SecretRequestsVia(svc.clone()))))
            .with_root(Obj::UsageLogApi(Arc::new(api::UsageLogVia(svc.clone()))))
            .with_root(Obj::ExtStatusApi(Arc::new(api::ExtStatusVia(svc.clone()))))
            .with_root(Obj::McpApi(Arc::new(api::McpVia(svc.clone()))))
            .with_root(Obj::ServicesHandle(Arc::new({
                let root = ServicesRoot::new(svc, self.audit_fn()).with_parts(self.parts(real));
                match self.env.clone() {
                    Some(e) => root.with_env(e),
                    None => root,
                }
            })));
        if let Some(real) = real {
            // the platform calls that name the install's services as an `Arc<dyn Any>` are given the core's own (D-SPLIT-03-APPS2)
            let any: Arc<dyn std::any::Any + Send + Sync> = ServicesHandle::as_any_arc(real.clone());
            h = h.with_services(any);
            if let Some(m) = &self.mine {
                h = h.with_mine(m.clone());
            }
            {
                let real = real.clone();
                h = h.with_radio_person(Arc::new(move |who: &str| {
                    let cmd = iyakki_agent_api::ServicesHandle::voice_settings(&*real).play_cmd;
                    let mine = real.b5().radio_stations(who).map(|s| s.list()).unwrap_or_default();
                    (cmd, mine)
                }));
            }
            // the Doctor's slow reads look in the core's own recent audit lines (lane CA2); the screen sends none
            if let Some(a) = self.audit.clone() {
                h = h.with_audit_recent(Arc::new(move |n: usize| a.recent(n)));
            }
            if let Some(program) = &self.quick_program {
                h = h.with_quick_program(program.clone());
            }
            // the store calls use the core's own fetch and audit, and read the person and the folder rules from the core's accounts (D-SPLIT-03-STORE)
            if let Some(accounts) = &self.accounts {
                let fetch: Arc<dyn iyakki_shared::store_catalog::Fetch> = Arc::new(iyakki_shared::store_catalog::HttpFetch(real.quick_upstream()));
                h = h.with_store_side(fetch, self.audit_fn(), accounts.clone(), self.file_scope.clone(), real.dir().to_path_buf());
                h = h.with_web_fetch(core_web(real.dir()));
                // the acting person is the one who signed in over the connection, and an approval is a core-issued ticket (alpha.8 SEC3)
                h = h.with_login_binding();
                // the core learns who the program acts as, by any route (password or resume): what it runs for the person follows their home
                {
                    let real = real.clone();
                    h = h.with_bound_hook(Arc::new(move |who: &str| real.note_person_bound(who)));
                }
                // a restarted UI program is put back (and finds the vault the core kept open) only as the person the core's own resume ticket
                // names: developer mode on, the switch on, this boot, fresh (F-SDK-1370). Without a core handle nobody can be put back.
                // recordings and motion watches the person switched on start again once their vault is open: the core does it (the program's call is quiet,
                // F-SDK-2310), on a thread of its own so the sign-in answer does not wait for the cameras
                if let Some(audit) = self.audit.clone() {
                    let (real, accounts) = (real.clone(), accounts.clone());
                    h = h.with_sign_in_hook(Arc::new(move |_who: &str| {
                        let (real, accounts, audit) = (real.clone(), accounts.clone(), audit.clone());
                        std::thread::spawn(move || {
                            let people: Arc<dyn Fn() -> Vec<String> + Send + Sync> = Arc::new(move || accounts.list_public().into_iter().map(|u| u.name).collect());
                            let sink: Arc<dyn Fn(&str, &str, &str) + Send + Sync> = Arc::new(move |u, e, d| audit.record(u, e, d));
                            iyakki_chatrun::apps::cameras::resume_in_core(&real.b4(), sink, people);
                        });
                    }));
                }
                let core = self.core.clone();
                h = h.with_resume_check(Arc::new(move |who: &str| {
                    core.as_ref().is_some_and(|c| c.session_resume().who().as_deref() == Some(who))
                }));
            }
        }
        if let Some(c) = &self.press_card {
            h = h.with_press_card(c.clone());
        }
        if let Some(a) = &self.audit {
            h = h.with_root(Obj::AuditApi(a.clone()));
        }
        if let Some(a) = &self.accounts {
            h = h.with_root(Obj::AccountsApi(a.clone()));
        }
        if let Some(b) = &self.web {
            h = h.with_root(iyakki_ui_rpc::serve_web_sessions(b.clone()));
        }
        if let Some(b) = &self.modes {
            h = h.with_root(iyakki_ui_rpc::serve_client_modes(b.clone()));
        }
        if let Some(s) = &self.runs {
            h = h.with_root(Obj::ChatRuns(Arc::new(ChatRunTable::new(s.clone()))));
        }
        Arc::new(h)
    }

    /// What `uiserve::watch` needs: one host per core, built over the core's own services.
    pub fn factory(self) -> RpcFactory {
        Arc::new(move |core| {
            let h: Arc<dyn iyakki_ui_client::server::RpcServe> = self.host_over(&core.svc);
            h
        })
    }
}

/// The roots every host has (the audit log, the accounts and chat runs join when given).
pub const ROOTS: [&str; 26] = [
    "AgentDisplay", "AgentFacetsB2", "AgentFacetsB4", "AgentFacetsB6", "AgentFacetsB7", "AgentFacetsB8", "AgentFacetsS6B", "AgentFiles", "AgentStore", "BrowserJobsApi", "BrowserStateApi", "CalendarApi", "ConsentApi", "DevToolsApi", "DevWatchApi", "ExtStatusApi", "InboxApi", "KnowledgeBaseApi", "McpApi", "ScreenCaptureApi", "SecretRequestsApi", "ServicesHandle", "SettingsApi", "SecretsApi", "StudyApi", "UsageLogApi",
];

/// The policy of an account, read from the machine's own accounts (the embedded terminal never takes a policy from the UI).
struct AccountPolicies(Arc<dyn iyakki_agent_api::AccountsApi>);
impl iyakki_core_api::PolicySource for AccountPolicies {
    fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
        self.0.get_public(user).map(|u| u.policy())
    }
}

/// The network of the pages of the tile apps the core runs for the UI (D-SPLIT-03-TILES): the browser's HTTP client behind the connection limits, the
/// person's proxy setting, the ad and tracker filter and the known-bad site list. The app's own host list and the account's policy are checked by the
/// tile runtime before a request gets here; there is no page cache.
fn core_web(data: &std::path::Path) -> Arc<dyn iyakki_web::Fetch> {
    use iyakki_web::net::{LimitedFetch, Limiter, GLOBAL, PER_HOST};
    let fetch = match iyakki_proxy::proxyset::load(data).and_then(|px| iyakki_proxy::https::BrowserFetch::default().with_proxy(px).ok()) {
        Some(f) => f,
        None => iyakki_proxy::https::BrowserFetch::default(),
    };
    let limited: Arc<dyn iyakki_web::Fetch> = Arc::new(LimitedFetch::new(fetch, Arc::new(Limiter::new(PER_HOST, GLOBAL))));
    Arc::new(iyakki_web::badsites::BadSiteFetch::new(Arc::new(iyakki_web::blocker_state::FilteredFetch::new(limited, iyakki_web::blocker_state::Filter::global())), iyakki_web::badsites::Guard::global()))
}

/// Teaches the core's Bluetooth audio listeners (the AVDTP server a phone connects to) how to play: the mixer source named after the phone, on the
/// play command of the machine's voice settings, read when a sound starts. Called when the core starts, so a phone that connects before any screen
/// or Devices pane exists, or after a core restart, finds a speaker (it used to be registered only when the Devices pane was created).
pub fn install_bluetooth_speaker(svc: &Arc<iyakki_agent::services::Services>) {
    let svc = svc.clone();
    iyakki_agent::btaudiotools::install(move || ServicesHandle::voice_settings(&*svc).play_cmd);
}
