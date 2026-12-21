//! The real `iyakki_core_api::Core` for the program that holds the agent (UI program step, alpha.5 item 0a). The UI never names the agent for
//! what is on this handle; it asks `cx.core`. Built once, in the shell's composition root.

use crate::mixer::{self, SourceKind};
use crate::services::Services;
use iyakki_core_api::{AppData, Desktop, FlowsView, HomeFiles, SessionResume, SettingsView, VaultView, UiSocket, AppStatus, AppStatuses, Core, Mixer, MixerStats, MonitorInfo, Monitors, SoundKind, StatusKind};
use iyakki_sec::policy::App as PApp;
use std::any::Any;
use std::sync::Arc;

/// What the session resume reads besides its files: the time (whole seconds) and the id of this boot. The system's by default. A test
/// names both (`AgentCore::with_resume_env`), so that "inside the window", "a later second" and "another boot" are choices of the test and
/// not of the machine's clock (gate 2026-12-15: a test that read the system clock twice failed when a second began in between), and the
/// resume is tested on an operating system that has no boot id.
#[derive(Clone)]
pub(crate) struct ResumeEnv {
    now: Arc<dyn Fn() -> u64 + Send + Sync>,
    boot: Option<String>,
}

impl ResumeEnv {
    /// The system clock and the kernel's boot id.
    pub fn system() -> ResumeEnv {
        ResumeEnv { now: Arc::new(|| crate::clock::now_unix() as u64), boot: None }
    }
    /// A clock and a boot id of the caller's (tests).
    #[cfg(test)]
    pub fn named(now: Arc<dyn Fn() -> u64 + Send + Sync>, boot: &str) -> ResumeEnv {
        ResumeEnv { now, boot: Some(boot.to_string()) }
    }
    pub fn now(&self) -> u64 {
        (self.now)()
    }
    /// The resume files of `dir`, read with this environment's boot id.
    pub fn resume(&self, dir: &std::path::Path) -> iyakki_core_local::resume::Resume {
        match &self.boot {
            Some(b) => iyakki_core_local::resume::Resume::with_boot(dir, b),
            None => iyakki_core_local::resume::Resume::new(dir),
        }
    }
}

pub struct AgentCore {
    /// The clock and the boot id the session resume reads (the system's; a test names both).
    resume_env: ResumeEnv,
    services: Arc<Services>,
    ui_state: iyakki_core_local::uistate::LocalUiState,
    settings: Arc<crate::contract_local::CoreSettings>,
    /// The assistant an app embeds (the shell gives it the model, the accounts' limits and the audit log through `with_assistant`).
    assistant: Option<Arc<crate::embedassist::AgentAssistant>>,
    vault: crate::contract_local::CoreVault,
    /// The camera views an app embeds (the shell gives it the hub's seams through `with_cameras`).
    cameras: Option<Arc<crate::embedcameras::AgentCameras>>,
    /// Stereo depth over the same camera views (F-CAM-26).
    stereo: Option<Arc<iyakki_core_api::stereo::StereoCore>>,
    /// The IDE workspaces that work in the background (F-IDE-162): a view over the core's background runs and jobs.
    workspaces: Arc<crate::workspaces::AgentWorkspaces>,
    /// The events delivered to apps: the engine of the services plus the sources that are looked at when an app asks (`appevent_sources.rs`).
    app_events: Arc<crate::appevent_sources::SourcedEvents>,
    /// What an app's event handler may do (a note, a flow, a tool request that waits for the person).
    app_actions: crate::appactions_real::AgentActions,
    /// Opening an address an app shows (F-SDK-3904): a card per use, the checked address back once.
    open_address: crate::openaddr_real::AgentOpenAddress,
    /// The post-quantum key exchange status and switch (F-PQ-03); the switch is refused until `with_pq` gives it the accounts' policies.
    pq: crate::pq_real::AgentPq,
    cloud_drive: crate::gdrive_door::AgentCloudDrive,
    /// F-SDK-9580: the object storage door (an S3-compatible bucket as a place of the Files app).
    object_door: crate::objectstore_door::AgentObjectDoor,
    /// F-SDK-9900: the door to the computer of a connected window (one offered folder, the copy queue).
    pub(crate) host_door: Arc<iyakki_core_api::hostdoor_engine::HostDoor>,
    /// The media player an app embeds (the shell gives it the audit log through `with_media`).
    media: Option<Arc<crate::embedmedia::AgentMedia>>,
    embedded: Arc<crate::embedbrowser::Embedded>,
    terminals: Arc<crate::terminalfacet::Terminals>,
    file_book: iyakki_core_api::ChangeBook,
    /// F-SDK-9965: the picked-file tickets (one per person and app).
    pick_book: iyakki_core_api::files::PickBook,
    /// F-SDK-9966: the shares of single folders (SFTP), one manager for the machine.
    shares: Arc<crate::foldershare::FolderShares>,
    /// F-SDK-9904: the SDK apps' own folders and their home permissions (one scope per person and app).
    app_files: crate::appfiles_real::AppFilesBook,
    pub(crate) host_jobs: crate::hostfiles_real::HostJobs,
    /// F-NET-40: the phone of the person on the screen.
    phone: crate::phonefacet::PersonPhone,
}

impl AgentCore {
    /// The embedded assistant: sessions that apps open, with the host's model and limits and the audit sink of the machine.
    pub fn with_assistant(mut self, host: Arc<dyn crate::embedassist::AssistantHost>, audit: Arc<dyn iyakki_core_api::AuditSink>) -> AgentCore {
        self.assistant = Some(Arc::new(crate::embedassist::AgentAssistant::new(host, audit)));
        self
    }

    /// [`AgentCore::with_assistant`] with the device's host: the account's agent switch and budget come from `policy_of`, the model is `chat`.
    pub fn with_embedded_assistant(self, chat: Arc<dyn crate::chat::ChatBackend>, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>, audit: Arc<dyn iyakki_core_api::AuditSink>) -> AgentCore {
        let host = Arc::new(crate::embedassist::ServicesHost { services: self.services.clone(), chat, policy_of });
        self.with_assistant(host, audit)
    }

    /// The embedded camera views of this machine, over the camera hub, the motion watcher and the recorder that the sign-in started
    /// (`embedcameras::from_running`): the same object for every handle over the same services. `policy_of` gives an account's policy.
    pub fn with_embedded_cameras(mut self, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>) -> AgentCore {
        let cams = crate::embedcameras::from_running(self.services.dir(), policy_of);
        self.stereo = Some(crate::embedcameras::stereo_shared(self.services.dir(), &cams));
        self.cameras = Some(cams);
        self
    }

    /// The embedded media player over the device's home folder, mixer and radio list.
    pub fn with_media(mut self, audit: Arc<dyn iyakki_core_api::AuditSink>, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>) -> AgentCore {
        let host = Arc::new(crate::embedmedia::ServicesMediaHost { services: self.services.clone(), policy_of });
        let media = Arc::new(crate::embedmedia::AgentMedia::new(host, audit));
        // apps that play sound through the SDK (`iyakki.media`, `iyakki.audio`) use the same player (F-SDK-14)
        let _ = crate::store::sdkv2_playback::install_player(media.clone());
        self.media = Some(media);
        self
    }

    /// [`with_media`](Self::with_media) for the cores of one program that serve the same installation (the core the UI socket serves, the assistant's
    /// core, the core of a chat run): they hold ONE player (`embedmedia::shared`, by data folder), made with the first caller's audit sink and policy
    /// lookup. Without it the split image answered `this core has no media player` (KI-49901, KI-13101).
    pub fn with_shared_media(mut self, audit: Arc<dyn iyakki_core_api::AuditSink>, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>) -> AgentCore {
        let services = self.services.clone();
        let media = crate::embedmedia::shared(self.services.dir(), move || crate::embedmedia::AgentMedia::new(Arc::new(crate::embedmedia::ServicesMediaHost { services, policy_of }), audit));
        let _ = crate::store::sdkv2_playback::install_player(media.clone());
        self.media = Some(media);
        self
    }

    /// The embedded browser of this installation gets the account's host policy and the audit log (F-SDK-63): a host the person's account does not
    /// list is refused before anything is sent (an account the core does not know may open nothing), and every `browser.embed.*` line goes to the
    /// audit sink instead of the program log. The browser is one per data folder, so the last caller's hooks serve every handle.
    pub fn with_browser_guards(self, audit: Arc<dyn iyakki_core_api::AuditSink>, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>) -> AgentCore {
        self.embedded.set_audit(Arc::new(move |user: &str, event: &str, detail: &str| audit.record(user, event, detail)));
        self.embedded.set_policy(Arc::new(move |user: &str, host: &str| policy_of(user).is_some_and(|p| p.allows_host(host))));
        self
    }

    /// The session resume reads this clock and boot id instead of the system's (see [`ResumeEnv`]).
    #[cfg(test)]
    pub(crate) fn with_resume_env(mut self, env: ResumeEnv) -> AgentCore {
        self.resume_env = env;
        self
    }

    pub fn new(services: Arc<Services>) -> AgentCore {
        let settings = Arc::new(crate::contract_local::CoreSettings::new(services.settings.clone()));
        // the sources look on a clock of the core's own, so what happens while an app is closed waits for it
        let events = Arc::new(crate::appevent_sources::SourcedEvents::new(services.app_events.clone(), crate::appevent_sources::real_inputs(&services)));
        crate::appevent_sources::SourcedEvents::spawn_ticker(&events);
        AgentCore { resume_env: ResumeEnv::system(), app_actions: crate::appactions_real::AgentActions::new(services.clone()), open_address: crate::openaddr_real::AgentOpenAddress::new(services.clone()), pq: crate::pq_real::AgentPq::new(None, Arc::new(NoAudit)), cloud_drive: crate::gdrive_door::AgentCloudDrive::new(services.clone()), object_door: crate::objectstore_door::AgentObjectDoor::new(services.clone()), host_door: crate::hostdoor_real::new_door(&services), app_events: events, cameras: None, stereo: None, workspaces: crate::workspaces::AgentWorkspaces::new(services.dir()), media: None, embedded: crate::embedbrowser::for_dir(services.dir()), assistant: None, ui_state: iyakki_core_local::uistate::LocalUiState::new(services.dir()), settings, vault: crate::contract_local::CoreVault::new(services.clone()), terminals: crate::terminalfacet::Terminals::shared(services.clone()), file_book: Default::default(), pick_book: Default::default(), shares: crate::foldershare::folder_shares_for(&services), app_files: crate::appfiles_real::AppFilesBook::new(services.clone()), host_jobs: Default::default(), phone: crate::phonefacet::PersonPhone::on_screen(services.dir()), services }
    }

    /// The core's app events as one shared handle (the web service gives them to WASM tiles, F-SDK-202).
    pub fn shared_app_events(&self) -> Arc<dyn iyakki_core_api::AppEvents> {
        self.app_events.clone()
    }

    /// The embedded browser as a shared handle (the web service's tile host serves a tile's `browser` calls through it).
    pub fn shared_browser(&self) -> Arc<dyn iyakki_core_api::BrowserSessions> {
        Arc::new(crate::embedbrowser::SharedSessions(self.embedded.clone()))
    }

    /// The embedded assistant as a shared handle (the web service's tile host serves a tile's `assistant` calls through it); without one, a
    /// handle that refuses in plain words.
    pub fn shared_assistant(&self) -> Arc<dyn iyakki_core_api::Assistant> {
        match &self.assistant {
            Some(a) => a.clone(),
            None => Arc::new(iyakki_core_api::NoAssistant),
        }
    }

    /// The terminal facet as a shared handle (the web service's tile host serves a tile's `terminal` calls through it).
    pub fn shared_terminal(&self) -> Arc<dyn iyakki_core_api::Terminal> {
        self.terminals.clone()
    }

    /// The bytes of a file in the person's home (a picture a tile asks for): the file browser's own rules, names inside the home, no links.
    pub fn home_bytes(&self, user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        iyakki_core_local::homebrowse::read_bytes(&crate::scope::home_root_for_writes(user, self.services.dir()), path, max)
    }

    /// The embedded camera views as a shared handle (the web service's tile host serves a tile's `cameras` calls through it); without them, a
    /// handle that refuses in plain words.
    pub fn shared_cameras(&self) -> Arc<dyn iyakki_core_api::Cameras> {
        match &self.cameras {
            Some(c) => c.clone(),
            None => Arc::new(iyakki_core_api::NoCameras),
        }
    }

    /// The stereo facet over the embedded camera views as a shared handle (F-CAM-34: the UI socket serves it to the UI program's STEREO app); without
    /// camera views, the quiet handle that says there is no stereo depth.
    pub fn shared_stereo(&self) -> Arc<dyn iyakki_core_api::Stereo> {
        match &self.stereo {
            Some(s) => s.clone(),
            None => Arc::new(iyakki_core_api::NoStereo),
        }
    }

    /// Tell the core where a person's policy comes from (the accounts), which the embedded terminal needs. Without it the terminal says it
    /// has no account to serve.
    pub(crate) fn terminals_policy(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
        self.terminals.policy_of(user)
    }

    pub(crate) fn services_browser_audit(&self, user: &str, action: &str, detail: &str) {
        self.services.browser.audit(user, action, detail);
    }

    pub(crate) fn data_root(&self) -> &std::path::Path {
        self.services.dir()
    }

    pub(crate) fn config_path(&self, name: &str) -> std::path::PathBuf {
        self.services.dir().join(format!("{name}.json"))
    }

    /// F-SDK-9900: the connector offers one folder of the window's computer (a one-time handle; the connector object answers the core's list, read, write and mkdir). The reply is the card
    /// the person answers (`host_door` with `OfferAnswer`). Nothing is open before the yes.
    pub fn hostdoor_offer(&self, user: &str, computer: &str, folder: &str, handle: &str, conn: Arc<dyn iyakki_core_api::hostdoor::DoorConnector>) -> Result<iyakki_core_api::hostdoor::DoorReply, String> {
        self.hostdoor_ready(user)?;
        self.host_door.offer(user, computer, folder, handle, conn)
    }

    /// The post-quantum switch with the accounts' policies (who is an administrator) and the audit log; accepted connections then write their
    /// `tls.group` lines (F-PQ-03, F-PQ-04).
    pub fn with_pq(mut self, policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>, audit: Arc<dyn iyakki_core_api::AuditSink>) -> AgentCore {
        let audit_for_bt = audit.clone();
        self.pq = crate::pq_real::AgentPq::new(Some(policy_of), audit);
        self.pq.install_audit_sink();
        iyakki_core_local::install_bt_recover_audit(audit_for_bt);
        self
    }

    pub fn with_policies(self, p: Arc<dyn iyakki_core_api::PolicySource>) -> AgentCore {
        self.terminals.set_policies(p);
        self
    }
}

/// The audit of a core nobody gave one: lines go nowhere (the switch is refused anyway without policies).
struct NoAudit;
impl iyakki_core_api::AuditSink for NoAudit {
    fn record(&self, _: &str, _: &str, _: &str) {}
}

fn kind(k: SoundKind) -> SourceKind {
    match k {
        SoundKind::Radio => SourceKind::Radio,
        SoundKind::Media => SourceKind::Media,
        SoundKind::Notification => SourceKind::Notification,
        SoundKind::Speech => SourceKind::Speech,
        SoundKind::Alarm => SourceKind::Alarm,
    }
}

impl Mixer for AgentCore {
    fn stats(&self) -> Option<MixerStats> {
        mixer::stats_if_enabled().map(|s| MixerStats { sink_open: s.sink_open, detail: s.detail(), last_error: s.last_error.clone() })
    }

    fn active_sources(&self) -> Vec<(String, u32)> {
        mixer::active_sources()
    }

    fn play_wav(&self, k: SoundKind, label: &str, wav: &[u8]) -> Result<Box<dyn Any + Send>, String> {
        let out = self.services.play_wav_output(kind(k), label, wav)?;
        Ok(Box::new(out))
    }
}

impl iyakki_core_api::SoundControl for AgentCore {
    fn state(&self) -> iyakki_core_api::SoundState {
        let g = crate::audioout::global();
        if !g.is_active() {
            return iyakki_core_api::SoundState::default();
        }
        let st = g.status();
        iyakki_core_api::SoundState {
            active: true,
            chosen: st.choice.output,
            reason: st.choice.reason,
            by_person: st.choice.chosen,
            sound_server: st.sound_server,
            mix_channels: st.mix.map(|m| m.channels),
            starting: st.starting,
            hw_ignored: st.hw_ignored,
            busy: st.busy,
            softvol_card: st.softvol,
        }
    }
    fn refresh_starting(&self) -> Option<String> {
        let g = crate::audioout::global();
        if g.is_active() { g.refresh().starting } else { None }
    }
    fn prefs(&self) -> iyakki_core_api::soundtypes::SoundSettings {
        crate::audioout::global().prefs()
    }
    fn outputs_at(&self, proc_root: &std::path::Path) -> Vec<iyakki_core_api::soundtypes::Output> {
        crate::audioout::outputs_at(proc_root)
    }
    fn card_starting(&self, proc_root: &std::path::Path, sys: &std::path::Path) -> Option<u32> {
        crate::audioout::card_starting(proc_root, sys)
    }
    fn outputs_via(&self, route: &dyn iyakki_core_api::AudioRoute) -> Vec<iyakki_core_api::soundtypes::Output> {
        crate::audioout::outputs_via(route)
    }
    fn card_starting_via(&self, route: &dyn iyakki_core_api::AudioRoute) -> Option<u32> {
        crate::audioout::card_starting_via(route)
    }
    fn volume_note(&self) -> Option<String> {
        crate::audioout::global().volume_note()
    }
    fn take_notices(&self) -> Vec<String> {
        crate::audioout::global().take_notices()
    }
    fn server_running(&self) -> bool {
        crate::audioout::sound_server_running()
    }
    fn command_with_device(&self, play_cmd: &str, device: &str) -> Result<String, String> {
        crate::audioout::command_with_device(play_cmd, device)
    }
}

impl iyakki_core_api::CuePlayer for AgentCore {
    fn out(&self) -> Arc<dyn iyakki_core_api::soundtypes::CueOut> {
        self.services.cue_out()
    }
    fn play(&self, cue: iyakki_core_api::soundtypes::Cue, out: Arc<dyn iyakki_core_api::soundtypes::CueOut>) -> iyakki_core_api::soundtypes::CueHandle {
        self.services.play_cue(cue, out)
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The statuses of three more apps from facts the core already keeps (F-LAUNCH-09): INBOX (unread entries that need the person, the
/// bell's number), CAMERAS (the cameras recording now) and K8S (the dev cluster runs). Pure, so a test gives it the facts.
pub(crate) fn more_statuses(inbox_attention: usize, recording: &[String], cluster_running: bool, flows_running: usize) -> Vec<(String, AppStatus)> {
    let mut v = Vec::new();
    if inbox_attention > 0 {
        let line = plural(inbox_attention, "message needs you", "messages need you");
        v.push((PApp::Inbox.id().into(), AppStatus { kind: StatusKind::Attention, line: line.clone(), count: inbox_attention, needs: Some(("Inbox".into(), line)) }));
    }
    if !recording.is_empty() {
        let line = if recording.len() == 1 { format!("Recording {}", recording[0]) } else { format!("Recording {} cameras", recording.len()) };
        v.push((PApp::Cameras.id().into(), AppStatus { kind: StatusKind::Running, line, count: 0, needs: None }));
    }
    if flows_running > 0 {
        v.push((PApp::Flows.id().into(), AppStatus { kind: StatusKind::Running, line: plural(flows_running, "flow running", "flows running"), count: 0, needs: None }));
    }
    if cluster_running {
        v.push((PApp::K8s.id().into(), AppStatus { kind: StatusKind::Running, line: "Dev cluster running".into(), count: 0, needs: None }));
    }
    v
}

/// The apps whose engines publish a number (F-LAUNCH-09, round 4): USAGE (tokens in the last 24 hours), VOICE (the wake listener has the
/// microphone open), DOCTOR (problems the last report found) and LEARN (study sessions due today or earlier). AUTH (one-time codes) and CAMERA
/// (opened on demand; CAMERAS says what records) have no state to say and keep their static lines (D-LAUNCH-09). Pure.
pub(crate) fn engine_statuses(tokens_24h: Option<(u64, u64, u64)>, voice_listening: bool, doctor_problems: Option<usize>, learn_due: usize) -> Vec<(String, AppStatus)> {
    let mut v = Vec::new();
    if let Some((tin, tout, _)) = tokens_24h {
        let n = tin + tout;
        let line = if n >= 1_000_000 { format!("{:.1}M tokens in 24 h", n as f64 / 1e6) } else if n >= 1000 { format!("{}k tokens in 24 h", n / 1000) } else { format!("{n} tokens in 24 h") };
        v.push((PApp::Usage.id().into(), AppStatus { kind: StatusKind::Running, line, count: 0, needs: None }));
    }
    if voice_listening {
        v.push((PApp::Voice.id().into(), AppStatus { kind: StatusKind::Running, line: "Listening for the wake phrase".into(), count: 0, needs: None }));
    }
    if let Some(n) = doctor_problems.filter(|n| *n > 0) {
        let line = plural(n, "problem found", "problems found");
        v.push((PApp::Doctor.id().into(), AppStatus { kind: StatusKind::Attention, line: line.clone(), count: n, needs: Some(("Doctor".into(), format!("{line} in DOCTOR"))) }));
    }
    if learn_due > 0 {
        let line = plural(learn_due, "session due", "sessions due");
        v.push((PApp::Learn.id().into(), AppStatus { kind: StatusKind::Attention, line: line.clone(), count: learn_due, needs: Some(("Study".into(), format!("{line} in LEARN"))) }));
    }
    v
}

impl AppStatuses for AgentCore {
    /// What the apps have to say, from the places the core already keeps it: the approvals the assistant waits on (CHAT), overdue tasks
    /// (CALENDAR), the update check (STORE), the boot drive (DISKS), the station that plays (RADIO), the song or video that plays (MEDIA)
    /// and the jobs that run (RUNS). An app that has nothing to say is not in the list.
    fn all(&self, user: &str) -> Vec<(String, AppStatus)> {
        let mut v: Vec<(String, AppStatus)> = Vec::new();
        let sv = &self.services;
        let approvals = sv.approvals(user).len() + sv.secret_requests.pending(user).len() + sv.browser.consent.pending(user).len();
        if approvals > 0 {
            v.push((PApp::Chat.id().into(), AppStatus { kind: StatusKind::Attention, line: format!("{} waiting for you", approvals), count: approvals, needs: Some(("Approvals waiting".into(), format!("{approvals} waiting for you"))) }));
        }
        let counts = sv.inbox.counts(user, crate::clock::now_unix());
        if counts.overdue > 0 {
            let line = plural(counts.overdue, "overdue task", "overdue tasks");
            v.push((PApp::Calendar.id().into(), AppStatus { kind: StatusKind::Attention, line: line.clone(), count: counts.overdue, needs: Some(("Overdue".into(), line)) }));
        }
        let updates = crate::store::updatecheck::Report::load(sv.dir()).map_or(0, |r| r.count());
        if updates > 0 {
            v.push((PApp::Store.id().into(), AppStatus { kind: StatusKind::Setup, line: plural(updates, "update", "updates"), count: updates, needs: Some(("Updates".into(), format!("{updates} waiting in STORE"))) }));
        }
        if !iyakki_core_local::keptlog::drive_healthy() {
            v.push((PApp::Disks.id().into(), AppStatus { kind: StatusKind::Attention, line: "drive problem".into(), count: 0, needs: Some(("Boot drive".into(), "a drive problem was found: open SYSTEM".into())) }));
        }
        match sv.radio.state() {
            crate::radio::RadioState::Playing { station, .. } => v.push((PApp::Radio.id().into(), AppStatus { kind: StatusKind::Running, line: format!("Playing {station}{}", sv.radio.notice().map_or(String::new(), |n| format!(" ({n})"))), count: 0, needs: None })),
            crate::radio::RadioState::Connecting(station) => v.push((PApp::Radio.id().into(), AppStatus { kind: StatusKind::Running, line: format!("Connecting to {station}{}", sv.radio.notice().map_or(String::new(), |n| format!(" ({n})"))), count: 0, needs: None })),
            _ => {}
        }
        if let Some(label) = crate::media::shared().now_playing() {
            v.push((PApp::Media.id().into(), AppStatus { kind: StatusKind::Running, line: format!("Playing {label}"), count: 0, needs: None }));
        }
        // what browser tiles say about their own icons: only for an app that has nothing of its own to say above
        let said: Vec<(String, (Option<u32>, String))> = sv.tile_status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().filter(|((u, _), _)| u == user).map(|((_, t), v)| (t.clone(), v.clone())).collect();
        for (tile, (badge, line)) in said {
            if !v.iter().any(|(id, _)| *id == tile) {
                v.push((tile, AppStatus { kind: StatusKind::Running, line, count: badge.unwrap_or(0) as usize, needs: None }));
            }
        }
        // F-IDE-136: the agent runs that wait for the person, on the AI IDE's tile
        if let Some(st) = crate::work_inbox_status::ide_status(sv.dir(), user) {
            if !v.iter().any(|(id, _)| id == PApp::Ide.id()) {
                v.push((PApp::Ide.id().into(), st));
            }
        }
        let running = sv.jobs.running_count(user);
        if running > 0 {
            v.push((PApp::Runs.id().into(), AppStatus { kind: StatusKind::Running, line: plural(running, "job running", "jobs running"), count: 0, needs: None }));
        }
        let waiting = crate::store::sdkv2_engines::viewer_waiting(&self.ui_state, user).len();
        if waiting > 0 {
            let line = plural(waiting, "document waiting", "documents waiting");
            v.push((PApp::Markdown.id().into(), AppStatus { kind: StatusKind::Attention, line: line.clone(), count: waiting, needs: Some(("Documents".into(), format!("{line} in MARKDOWN"))) }));
        }
        let now = crate::clock::now_unix();
        let due = crate::appfacts::learn_due(&sv.study.plans(user), &crate::appfacts::today_text(&iyakki_clock::Zone::system(), now));
        v.extend(engine_statuses(self.tokens_24h(user), crate::appfacts::voice_listening(), crate::appfacts::doctor_problems(), due));
        v.extend(more_statuses(counts.attention, &crate::camrec::active_names(sv.dir()), crate::k3sdev::managed_running(), crate::flows::running_for(user)));
        v
    }

    fn waiting_calls(&self, user: &str) -> Vec<iyakki_core_api::WaitingCall> {
        self.services.approvals(user).into_iter().map(|a| iyakki_core_api::WaitingCall { tool: a.tool, summary: a.summary }).collect()
    }

    fn tokens_24h(&self, user: &str) -> Option<(u64, u64, u64)> {
        let from = crate::clock::now_unix() - 86_400;
        let (mut tin, mut tout, mut calls) = (0u64, 0u64, 0u64);
        for t in self.services.usage.by_source(Some(user), from) {
            tin += t.input;
            tout += t.output;
            calls += t.calls;
        }
        (calls > 0).then_some((tin, tout, calls))
    }
}

/// The screen the person chose is kept in this file of the data folder (one id).
const CHOSEN_FILE: &str = "ddcci-chosen";

impl AgentCore {
    fn screens(&self) -> Vec<crate::ddcci_bus::Screen> {
        crate::ddcci_bus::list_real(std::path::Path::new(iyakki_core_local::kernelfacts::SYS), std::path::Path::new(iyakki_core_local::kernelfacts::DEV))
    }
    fn chosen_id(&self) -> Option<String> {
        std::fs::read_to_string(self.services.dir().join(CHOSEN_FILE)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

impl Monitors for AgentCore {
    fn list(&self) -> Vec<MonitorInfo> {
        let chosen = self.chosen_id();
        self.screens().into_iter().map(|s| MonitorInfo { chosen: s.id.is_some() && s.id == chosen, id: s.id, label: s.label, connector: s.connector, percent: s.brightness }).collect()
    }
    fn choose(&self, id: Option<&str>) -> Result<(), String> {
        let file = self.services.dir().join(CHOSEN_FILE);
        match id {
            None => {
                let _ = std::fs::remove_file(&file);
                Ok(())
            }
            Some(i) => {
                if !self.screens().iter().any(|s| s.id.as_deref() == Some(i)) {
                    return Err("no screen with that id answers over DDC/CI now (monitor_brightness lists them)".into());
                }
                std::fs::write(&file, i).map_err(|e| format!("the choice could not be kept: {e}"))
            }
        }
    }
    fn set_brightness(&self, percent: u8) -> Result<u8, String> {
        let id = self.chosen_id().ok_or("no screen is chosen; choose one first")?;
        let buses = iyakki_core_local::i2c::ddc_buses(std::path::Path::new(iyakki_core_local::kernelfacts::SYS));
        crate::ddcci_bus::set(&buses, &mut |n| crate::ddcci_bus::open_real(std::path::Path::new(iyakki_core_local::kernelfacts::DEV), n), &crate::ddcci::Chosen(Some(id.clone())), &id, percent).map(|b| b.percent()).map_err(|e| e.to_string())
    }
}

impl AppData for AgentCore {
    fn get(&self, user: &str, app: &str, key: &str) -> Option<String> {
        self.ui_state.get(user, app, key)
    }
    fn set(&self, user: &str, app: &str, key: &str, value: &str) -> Result<(), String> {
        self.ui_state.set(user, app, key, value)
    }
    fn remove(&self, user: &str, app: &str, key: &str) -> Result<(), String> {
        self.ui_state.remove(user, app, key)
    }
    fn keys(&self, user: &str, app: &str) -> Vec<String> {
        self.ui_state.keys(user, app)
    }
}

impl Desktop for AgentCore {
    fn screen_size(&self) -> Option<(u32, u32)> {
        self.ui_state.screen_size()
    }
    fn dock(&self, user: &str) -> Option<Vec<String>> {
        self.ui_state.dock(user)
    }
    fn set_dock(&self, user: &str, items: &[String]) -> Result<(), String> {
        self.ui_state.set_dock(user, items)
    }
    fn wallpaper(&self, user: &str) -> Option<String> {
        self.ui_state.wallpaper(user)
    }
    fn set_wallpaper(&self, user: &str, key: &str) -> Result<(), String> {
        self.ui_state.set_wallpaper(user, key)
    }
    fn screen_wallpaper(&self, user: &str, screen: u32) -> Option<String> {
        self.ui_state.screen_wallpaper(user, screen)
    }
    fn set_screen_wallpaper(&self, user: &str, screen: u32, key: &str) -> Result<(), String> {
        self.ui_state.set_screen_wallpaper(user, screen, key)
    }
    fn screen_dock(&self, user: &str, screen: u32) -> Option<String> {
        self.ui_state.screen_dock(user, screen)
    }
    fn set_screen_dock(&self, user: &str, screen: u32, position: &str) -> Result<(), String> {
        self.ui_state.set_screen_dock(user, screen, position)
    }
}

impl UiSocket for AgentCore {
    fn status(&self) -> String {
        crate::contract_local::uiserve::status_text(self.services.dir(), false)
    }
    fn enabled(&self) -> bool {
        crate::contract_local::uiserve::load(self.services.dir()).enabled
    }
    fn set_enabled(&self, on: bool) -> Result<String, String> {
        let mut c = crate::contract_local::uiserve::load(self.services.dir());
        c.enabled = on;
        crate::contract_local::uiserve::save(self.services.dir(), &c)?;
        Ok(UiSocket::status(self))
    }
}

/// The start-up state of the machine's services, as the core's registry holds it. In the split nobody else polls the facts that only the machine
/// knows (network, clock, sound, touch, cluster, shares), so the first look at the rows starts ONE poller thread in this process: about every 2 s
/// while something is on its way, every 10 s once all is up. (In one process the shell polls; there nobody asks for these rows.)
impl iyakki_core_api::StartupFacts for AgentCore {
    fn rows(&self) -> Vec<iyakki_core_api::StartupRow> {
        ensure_startup_poller(&self.services);
        crate::startup::global().export_rows()
    }
}

/// Start the ONE poller thread of the start-up facts (network, clock, sound, touch, cluster, shares) if it is not running. The core calls it at boot, so the rows
/// move whether or not a screen program ever asks (a screen program that connected while the core was still starting once left every row at "pending" for
/// good on a cold start), and `rows` calls it again as a second way in. A panic in one look does not end the thread, and a look that takes long is logged.
pub fn ensure_startup_poller(svc: &Arc<crate::services::Services>) {
    static POLLER: std::sync::Once = std::sync::Once::new();
    let svc = svc.clone();
    POLLER.call_once(move || {
        let _ = std::thread::Builder::new().name("iyakki-startup-poll".into()).spawn(move || {
            let mut first = true;
            loop {
                let t0 = std::time::Instant::now();
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::startup_probe::poll(&svc, crate::startup::global(), iyakki_fw::service::alert()))).is_ok();
                let took = t0.elapsed();
                if first || took > std::time::Duration::from_secs(5) || !done {
                    log::info!("startup: {} look at the services took {} ms{}", if first { "the first" } else { "a" }, took.as_millis(), if done { "" } else { " and PANICKED (the poller goes on)" });
                    first = false;
                }
                let busy = crate::startup::global().summary().busy();
                std::thread::sleep(std::time::Duration::from_secs(if busy { 2 } else { 10 }));
            }
        });
    });
}

/// The text of a setting value, the way a settings page would say it.
pub fn setting_text(v: &iyakki_core_api::contract::SettingValue) -> String {
    use iyakki_core_api::contract::SettingValue as V;
    match v {
        V::Bool(b) => b.to_string(),
        V::Int(i) => i.to_string(),
        V::Text(t) => t.clone(),
    }
}

impl HomeFiles for AgentCore {
    fn list_markdown(&self, user: &str) -> Vec<String> {
        iyakki_core_local::homefiles::list_markdown(&crate::scope::home_root_for_writes(user, self.services.dir()))
    }
    fn read_markdown(&self, user: &str, name: &str) -> Result<String, String> {
        iyakki_core_local::homefiles::read_markdown(&crate::scope::home_root_for_writes(user, self.services.dir()), name)
    }
}

impl iyakki_core_api::Files for AgentCore {
    fn list(&self, user: &str, dir: &str) -> Result<iyakki_core_api::Listing, String> {
        iyakki_core_local::homebrowse::list(&crate::scope::home_root_for_writes(user, self.services.dir()), dir)
    }
    fn read_text(&self, user: &str, path: &str, max: usize) -> Result<String, String> {
        iyakki_core_local::homebrowse::read_text(&crate::scope::home_root_for_writes(user, self.services.dir()), path, max)
    }
    fn read_bytes(&self, user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        iyakki_core_local::homebrowse::read_bytes(&crate::scope::home_root_for_writes(user, self.services.dir()), path, max.min(iyakki_core_api::files::MAX_UPLOAD))
    }
    fn book(&self) -> Option<&iyakki_core_api::ChangeBook> {
        Some(&self.file_book)
    }
    fn apply(&self, user: &str, c: &iyakki_core_api::FileChange) -> Result<String, String> {
        let dir = self.services.dir();
        let trash = dir.join("trash").join(user.chars().filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')).collect::<String>());
        iyakki_core_local::homebrowse::apply(&crate::scope::home_root_for_writes(user, dir), &trash, c)
    }
    fn change(&self, user: &str, c: &iyakki_core_api::FileChange) -> Result<iyakki_core_api::ChangeAsk, String> {
        iyakki_core_api::files::check_change(c)?;
        let ask = self.file_book.ask(user, c)?;
        // names only: the text of a save is never in the log
        self.services.browser.audit(user, "files.change.asked", &iyakki_core_api::files::describe(c));
        Ok(ask)
    }
    fn decide(&self, user: &str, call: &str, approve: bool) -> Result<String, String> {
        let c = self.file_book.take(user, call).ok_or("there is no such question waiting")?;
        let what = iyakki_core_api::files::describe(&c);
        if !approve {
            self.services.browser.audit(user, "files.change.denied", &what);
            return Ok("Not changed: you said no.".into());
        }
        self.services.browser.audit(user, "files.change.approved", &what);
        let r = iyakki_core_api::files::check_change(&c).and_then(|_| iyakki_core_api::Files::apply(self, user, &c));
        self.services.browser.audit(user, if r.is_ok() { "files.change.done" } else { "files.change.failed" }, &what);
        r
    }
    fn app_list(&self, user: &str, app: &str, dir: &str) -> Result<iyakki_core_api::Listing, String> {
        self.app_files.list(user, app, dir)
    }
    fn app_read_text(&self, user: &str, app: &str, path: &str, max: usize) -> Result<String, String> {
        self.app_files.read_text(user, app, path, max)
    }
    fn app_change(&self, user: &str, app: &str, c: &iyakki_core_api::FileChange) -> Result<iyakki_core_api::ChangeAsk, String> {
        self.app_files.change(user, app, c)
    }
    fn app_decide(&self, user: &str, app: &str, call: &str, approve: bool) -> Result<String, String> {
        self.app_files.decide(user, app, call, approve)
    }
    fn app_files_state(&self, user: &str, app: &str) -> Result<iyakki_core_api::files::AppFilesState, String> {
        self.app_files.state(user, app)
    }
    fn app_home_ask(&self, user: &str, app: &str, folder: &str) -> Result<iyakki_core_api::ChangeAsk, String> {
        self.app_files.home_ask(user, app, folder)
    }
    // F-SDK-9910: the cloud drive door (Google Drive): the client, the OAuth steps and the vault entries are the core's; the audit holds names only.
    // F-SDK-9900: the host door of a connected window's computer. The account must be known, an administrator can switch the door off, and the audit holds names and sizes only.
    fn host_door(&self, user: &str, app: &str, req: &iyakki_core_api::hostdoor::DoorReq) -> Result<iyakki_core_api::hostdoor::DoorReply, String> {
        self.hostdoor_ready(user)?;
        self.host_door.call(self, user, app, req)
    }
    // F-SDK-9571: the usage and the gathered views of the apps' own folders (reads only: the roots engine counts and walks the person's `.data`, and a path is the app's own, never the real one).
    fn app_data_usage(&self, user: &str) -> Result<Vec<iyakki_core_api::files::AppDataUsage>, String> {
        self.app_data_ready(user)?;
        Ok(crate::store::tools_roots_more::usage_rows_in(&crate::scope::user_home(user)).into_iter().map(|(app, used, limit)| iyakki_core_api::files::AppDataUsage { app, used, limit }).collect())
    }
    fn app_data_view(&self, user: &str, word: &str, max: usize) -> Result<(Vec<iyakki_core_api::files::AppDataRow>, usize), String> {
        iyakki_core_api::files::check_app_data_view(word, max)?;
        self.app_data_ready(user)?;
        let (rows, left) = crate::store::tools_roots_more::view_rows_in(&crate::scope::user_home(user), word, max)?;
        Ok((rows.into_iter().map(|(app, path, size)| iyakki_core_api::files::AppDataRow { app, path, size }).collect(), left))
    }
    fn object_store(&self, user: &str, app: &str, req: &iyakki_core_api::objectdoor::ObjectReq) -> Result<iyakki_core_api::objectdoor::ObjectReply, String> {
        self.object_door.call(user, app, req)
    }

    fn cloud_drive(&self, user: &str, app: &str, req: &iyakki_core_api::clouddrive::DriveReq) -> Result<iyakki_core_api::clouddrive::DriveReply, String> {
        self.cloud_drive.call(user, app, req)
    }
    // F-SDK-9966: the network share of ONE folder. The core checks that the app holds the folder (ALL the files, or a folder that holds it), then the manager asks the card, serves only that folder,
    // lists who is connected and ends the share with its folder, a Stop or the sign-out.
    fn net_share_ask(&self, user: &str, app: &str, req: &iyakki_core_api::files::NetShareRequest) -> Result<iyakki_core_api::files::NetShareAsk, String> {
        iyakki_core_api::files::check_net_share(req)?;
        let held = self.app_files.state(user, app)?;
        if !held.folders.iter().any(|g| g.is_empty() || req.folder == *g || req.folder.starts_with(&format!("{g}/"))) {
            self.services.browser.audit(user, "net_share.refused", &format!("{app} {}: the app does not hold that folder", req.folder));
            return Err(format!("{app} has no permission for the folder {}: allow it in Settings, Apps", req.folder));
        }
        self.shares.ask(user, app, req)
    }
    fn net_share_answer(&self, user: &str, call: &str, approve: bool) -> Result<Option<iyakki_core_api::files::NetShareInfo>, String> {
        self.shares.answer(user, call, approve)
    }
    fn net_share_list(&self, user: &str) -> Result<Vec<iyakki_core_api::files::NetShareInfo>, String> {
        self.shares.list(user)
    }
    fn net_share_stop(&self, user: &str, id: &str) -> Result<String, String> {
        self.shares.stop(user, id)
    }
    // F-SDK-9965: the picked-file door. The ticket rules are the trait's defaults; the core adds the book and the audit lines (names only).
    fn pick_book(&self) -> Option<&iyakki_core_api::files::PickBook> {
        Some(&self.pick_book)
    }
    fn pick_audit(&self, user: &str, line: &str) {
        self.services.browser.audit(user, "app.files.pick", line);
    }
}

impl FlowsView for AgentCore {
    fn list(&self, user: &str, may_use: bool) -> Result<Vec<(String, String)>, String> {
        if !may_use {
            return Err("your account may not use FLOWS".into());
        }
        let env = crate::flows::FlowEnv::existing(&self.services, user).ok_or("no flows engine is running for this person (it opens when they sign in)")?;
        Ok(env.summaries().into_iter().map(|s| (s.id, s.name)).collect())
    }
    fn scheduler_running(&self, user: &str) -> bool {
        crate::flows::FlowEnv::scheduler_running(&self.services, user)
    }
    fn last_flow_recorded(&self, user: &str) -> bool {
        crate::flows::last_flow_recorded(&self.services, user)
    }
    fn clear_last_flow(&self, user: &str) {
        crate::flows::clear_last_flow(&self.services, user);
    }
    fn stop_for_logout(&self, user: &str) {
        crate::flows::FlowEnv::stop_for_logout(&self.services, user);
    }
}

impl VaultView for AgentCore {
    fn status(&self, user: &str) -> Result<(bool, u32), String> {
        use iyakki_core_api::contract::{CallContext, Vault as _};
        self.vault.status(&CallContext::local(user, false)).map(|s| (s.locked, s.entries)).map_err(|e| e.to_string())
    }
}

impl SettingsView for AgentCore {
    fn keys(&self) -> Vec<String> {
        use iyakki_core_api::contract::{CallContext, Settings as _};
        let mut k: Vec<String> = self.settings.schema(&CallContext::local("ui", false)).map(|s| s.into_iter().map(|x| x.key).collect()).unwrap_or_default();
        k.sort();
        k
    }
    fn get(&self, key: &str) -> Result<String, String> {
        use iyakki_core_api::contract::{CallContext, Settings as _};
        self.settings.get(&CallContext::local("ui", false), key).map(|v| setting_text(&v)).map_err(|e| e.to_string())
    }
}

impl SessionResume for AgentCore {
    fn allowed(&self) -> bool {
        // a live restart of the core hands the signed-in person over for a short window, whatever the switch says (F-SDK-760)
        (crate::devmode::is_on(self.services.dir()) && self.switch_on()) || self.resume_env.resume(self.services.dir()).hand_over_open(self.resume_env.now())
    }
    fn switch_on(&self) -> bool {
        self.resume_env.resume(self.services.dir()).switch_on()
    }
    fn set_switch(&self, on: bool) -> Result<(), String> {
        self.resume_env.resume(self.services.dir()).set_switch(on)
    }
    fn remember(&self, user: &str) {
        let r = self.resume_env.resume(self.services.dir());
        let now = self.resume_env.now();
        if self.allowed() {
            let _ = r.remember(user, now);
        } else {
            r.forget();
        }
        // F-SDK-4901: the open apps are kept for a live restart of the core whatever the developer switch says (never a way to sign in: it is read only in a hand-over window)
        let _ = r.touch_live(user, now);
        // the marker that lets the next screen say it ended unexpectedly (F-LIFE-16): for everybody, no name in it
        let _ = r.note_open(now);
    }
    fn take_unexpected_end(&self) -> bool {
        self.resume_env.resume(self.services.dir()).take_unexpected_end()
    }
    /// F-SDK-9100: the ticket moves to another person of the live restart's hand-over list (names only, this boot, `HANDOVER_SECS`); `Resume::switch_to` refuses everybody
    /// else. No password and no key cross here: the vault keys of the handed-over people travelled in the live restart's own memory file.
    fn switch_to(&self, user: &str) -> Result<(), String> {
        self.resume_env.resume(self.services.dir()).switch_to(user, self.resume_env.now())
    }
    /// F-SDK-9100: the ticket by account for a second connection: a person of the hand-over list, nothing moved.
    fn ticket_for(&self, user: &str) -> Result<(), String> {
        self.resume_env.resume(self.services.dir()).ticket_for(user, self.resume_env.now())
    }
    fn who(&self) -> Option<String> {
        if !self.allowed() {
            return None;
        }
        self.resume_env.resume(self.services.dir()).who(self.resume_env.now())
    }
    fn forget(&self) {
        let r = self.resume_env.resume(self.services.dir());
        r.forget();
        r.forget_live();
    }
    fn remember_apps(&self, apps: &[String]) {
        let r = self.resume_env.resume(self.services.dir());
        let now = self.resume_env.now();
        // F-SDK-4901: the live record of the person on the screen, allowed or not
        if let Some(u) = r.live_screen() {
            let _ = r.update_live_apps(&u, apps, now);
        }
        if !self.allowed() {
            return;
        }
        if let Some(who) = r.who(now) {
            let _ = r.remember_apps(&who, apps, now);
        }
    }
    fn apps(&self) -> Vec<String> {
        if !self.allowed() {
            return Vec::new();
        }
        self.resume_env.resume(self.services.dir()).apps(self.resume_env.now())
    }
    fn remember_items(&self, items: &[(String, String)]) {
        let r = self.resume_env.resume(self.services.dir());
        let now = self.resume_env.now();
        if let Some(u) = r.live_screen() {
            let _ = r.update_live_items(&u, items, now);
        }
        if !self.allowed() {
            return;
        }
        if let Some(who) = r.who(now) {
            let _ = r.remember_items(&who, items, now);
        }
    }
    /// F-SDK-9943: the live record of THIS person only (a connector or web session); `write_live` refuses an empty name, a long one or one with control characters.
    fn remember_apps_for(&self, user: &str, apps: &[String]) {
        let _ = self.resume_env.resume(self.services.dir()).update_live_apps(user, apps, self.resume_env.now());
    }
    fn remember_items_for(&self, user: &str, items: &[(String, String)]) {
        let _ = self.resume_env.resume(self.services.dir()).update_live_items(user, items, self.resume_env.now());
    }
    fn items(&self) -> Vec<(String, String)> {
        if !self.allowed() {
            return Vec::new();
        }
        self.resume_env.resume(self.services.dir()).items(self.resume_env.now())
    }
}

impl iyakki_core_api::CloudModes for AgentCore {
    fn detect(&self) -> iyakki_cloudmode::CloudMode {
        crate::cloudmode::detect(self.services.cloud_setting())
    }
}

/// The file scope of this computer (no services needed): what the UI asks through `iyakki_apps::file_scope()` and `Core::file_scope()`.
pub struct LocalFileScope;

impl iyakki_core_api::FileScope for LocalFileScope {
    fn check_read(&self, policy: &iyakki_sec::policy::Policy, user: &str, p: &std::path::Path) -> Result<(), String> {
        crate::scope::check_read(policy, user, p)
    }
    fn check_write(&self, policy: &iyakki_sec::policy::Policy, user: &str, p: &std::path::Path) -> Result<(), String> {
        crate::scope::check_write(policy, user, p)
    }
    fn home_root(&self, user: &str, data_dir: &std::path::Path) -> std::path::PathBuf {
        crate::scope::home_root(user, data_dir)
    }
    fn roots(&self, policy: &iyakki_sec::policy::Policy, user: &str, data_dir: &std::path::Path) -> iyakki_filescope::FileRoots {
        crate::scope::file_roots(policy, user, data_dir)
    }
    fn roots_with_home(&self, policy: &iyakki_sec::policy::Policy, user: &str, data_dir: &std::path::Path, home: std::path::PathBuf) -> iyakki_filescope::FileRoots {
        crate::scope::file_roots_with_home(policy, user, data_dir, home)
    }
    fn home_root_for_writes(&self, user: &str, data_dir: &std::path::Path) -> std::path::PathBuf {
        crate::scope::home_root_for_writes(user, data_dir)
    }
    fn system_home(&self, user: &str) -> Option<std::path::PathBuf> {
        crate::scope::system_home(user)
    }
    fn resolve(&self, cwd: &std::path::Path, input: &str) -> Result<std::path::PathBuf, String> {
        crate::scope::resolve(cwd, input)
    }
    fn resolve_for_write(&self, cwd: &std::path::Path, input: &str) -> Result<std::path::PathBuf, String> {
        crate::scope::resolve_for_write(cwd, input)
    }
    fn ensure_parent(&self, path: &std::path::Path) -> Result<(), String> {
        crate::scope::ensure_parent(path)
    }
    fn explain_io(&self, e: &std::io::Error, path: &std::path::Path, action: &str) -> String {
        crate::scope::explain_io(e, path, action)
    }
}

/// The machine facts of this computer (no services needed: `iyakki top` uses it too).
pub struct LocalHost;

impl iyakki_core_api::HostFacts for LocalHost {
    fn cmdline(&self) -> String {
        crate::sysinfo::cmdline(crate::sysinfo::proc_root())
    }
    fn memory(&self) -> iyakki_core_api::sysinfo::Memory {
        crate::sysinfo::memory(&crate::sysinfo::SysRoots::real())
    }
    fn product_name(&self) -> String {
        crate::sysinfo::product_name(crate::sysinfo::sys_root())
    }
    fn uptime_secs(&self) -> u64 {
        crate::sysinfo::uptime_now()
    }
    fn self_owner(&self) -> (u32, u32) {
        crate::sysinfo::self_owner(crate::sysinfo::proc_root())
    }
    fn shared_memory_dir(&self) -> std::path::PathBuf {
        crate::sysinfo::shared_memory_dir()
    }
    fn cpu_times(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> iyakki_core_api::sysinfo::CpuTimes {
        crate::sysinfo::cpu_times(r)
    }
    fn cpu_count(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> usize {
        crate::sysinfo::cpu_count(r)
    }
    fn memory_of(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> iyakki_core_api::sysinfo::Memory {
        crate::sysinfo::memory(r)
    }
    fn load_average(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> (f32, f32, f32) {
        crate::sysinfo::load_average(r)
    }
    fn uptime_of(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> u64 {
        crate::sysinfo::uptime_secs(r)
    }
    fn hottest_temp(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> Option<f32> {
        crate::sysinfo::hottest_temp(r)
    }
    fn net_counters(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> Vec<iyakki_core_api::sysinfo::NetCounters> {
        crate::sysinfo::net_counters(r)
    }
    fn disk_counters(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> Vec<iyakki_core_api::sysinfo::DiskCounters> {
        crate::sysinfo::disk_counters(r)
    }
    fn signal(&self, pid: u32, hard: bool) -> Result<(), String> {
        crate::sysinfo::signal(pid, hard)
    }
    fn processes(&self, r: &iyakki_core_api::sysinfo::SysRoots) -> Vec<iyakki_core_api::sysinfo::Proc> {
        crate::sysinfo::processes(r)
    }
    fn net_use(&self, r: &iyakki_core_api::sysinfo::SysRoots, pids: &[u32]) -> std::collections::HashMap<u32, iyakki_core_api::sysinfo::NetUse> {
        // the per-process byte figures need the kernel's per-connection counters: switched on once, the first time the figures are asked
        // for on the real machine (a made-up root is left alone); refused without root, then the figures simply have no bytes
        static COUNTERS: std::sync::Once = std::sync::Once::new();
        if r.proc == crate::sysinfo::proc_root() {
            COUNTERS.call_once(|| {
                let _ = crate::sysinfo::enable_conntrack_accounting(crate::sysinfo::proc_root());
            });
        }
        crate::sysinfo::net_use(r, pids)
    }
    fn release_text(&self) -> String {
        std::fs::read_to_string(iyakki_shared::relinfo::RELEASE_FILE).unwrap_or_default()
    }
    fn av_bridge_map(&self) -> String {
        std::fs::read_to_string(std::path::Path::new(iyakki_shared::avbuild::BRIDGE_DIR).join("versions.map")).unwrap_or_default()
    }
    fn family_usage(&self, root_pid: u32) -> (u32, u64, u64) {
        let u = iyakki_shared::linuxwin::usage_of(crate::sysinfo::proc_root(), root_pid);
        (u.procs, u.rss_kb, u.ticks)
    }
    fn backlights(&self, which: iyakki_core_api::LightKind) -> Vec<iyakki_core_api::LightInfo> {
        crate::hostdevices::DeviceRoots::real().backlights(which)
    }
    fn backlight_step(&self, which: iyakki_core_api::LightKind, op: iyakki_core_api::LightOp) -> Result<iyakki_core_api::LightChange, String> {
        crate::hostdevices::DeviceRoots::real().backlight_step(which, op)
    }
    fn backlight_test(&self, which: iyakki_core_api::LightKind) -> Result<String, String> {
        crate::hostdevices::DeviceRoots::real().backlight_test(which)
    }
    fn backlight_set(&self, which: iyakki_core_api::LightKind, percent: u8) -> Result<iyakki_core_api::LightChange, String> {
        crate::hostdevices::DeviceRoots::real().backlight_set(which, percent)
    }
    fn radio_switches(&self) -> Vec<iyakki_core_api::RadioSwitch> {
        crate::hostdevices::DeviceRoots::real().radio_switches()
    }
    fn radio_toggle(&self, kind: iyakki_core_api::RadioKind) -> Result<String, String> {
        crate::hostdevices::DeviceRoots::real().radio_toggle(kind)
    }
    fn panel_hold(&self, op: iyakki_core_api::PanelOp) -> Result<iyakki_core_api::PanelState, String> {
        Ok(crate::hostdevices::DeviceRoots::real().panel_hold(op))
    }
    fn apple_keyboard(&self) -> iyakki_core_api::AppleKeyboard {
        crate::hostdevices::DeviceRoots::real().apple_keyboard()
    }
    fn apple_keyboard_apply(&self, keyboard_settings_json: &str) -> Result<Vec<String>, String> {
        crate::hostdevices::DeviceRoots::real().apple_keyboard_apply(keyboard_settings_json)
    }
    fn touch_screens(&self) -> Vec<String> {
        crate::hostdevices::DeviceRoots::real().touch_screens()
    }
    fn touch_probe(&self, level: u8) -> Result<String, String> {
        Ok(crate::hostdevices::DeviceRoots::real().touch_probe(level))
    }
    fn microphones(&self) -> Vec<iyakki_core_api::MicInfo> {
        crate::hostdevices::DeviceRoots::real().microphones()
    }
    fn cameras(&self) -> Vec<iyakki_core_api::CamInfo> {
        crate::hostdevices::DeviceRoots::real().cameras()
    }
    fn t2_microphone(&self) -> iyakki_core_api::T2MicState {
        crate::hostdevices::DeviceRoots::real().t2_microphone()
    }
    fn set_t2_microphone(&self, on: bool) -> Result<(), String> {
        crate::hostdevices::DeviceRoots::real().set_t2_microphone(on)
    }
    fn t2_mic_hidden(&self) -> bool {
        iyakki_shared::voicedesk::t2_mic_hidden(crate::sysinfo::proc_root())
    }
    fn camera_firmware_hardware(&self) -> bool {
        crate::camfw::camera_in(crate::sysinfo::sys_root())
    }
    fn firmware_pack_present(&self, pack_id: &str) -> bool {
        let Some(d) = iyakki_shared::fwpack::DEFS.iter().find(|d| d.pack_id == pack_id) else { return false };
        let sys = crate::sysinfo::sys_root();
        if d.source == iyakki_shared::fwpack::Source::Rpi5 {
            // the Raspberry Pi 5 card: a Pi 5, and the kernel log asks for a missing Wi-Fi or Bluetooth file (or the pack is there, so it can be removed);
            // the kernel log is read only on a Pi 5
            return iyakki_shared::fwrpi5::is_pi5(sys) && iyakki_shared::fwrpi5::offered(sys, &iyakki_core_local::starters::dmesg(), iyakki_shared::fwpack::installed(std::path::Path::new(&std::env::var("IYAKKI_DATA").unwrap_or_else(|_| iyakki_core_local::startupdisk::DATA_DIR.into())), d).is_some());
        }
        iyakki_shared::fwpack::present_in(sys, d)
    }
}

impl Core for AgentCore {
    fn host(&self) -> &dyn iyakki_core_api::HostFacts {
        &LocalHost
    }
    fn files(&self) -> &dyn iyakki_core_api::Files {
        self
    }
    fn terminal(&self) -> &dyn iyakki_core_api::Terminal {
        &*self.terminals
    }
    fn port_files(&self) -> &dyn iyakki_core_api::PortFiles {
        self
    }
    fn host_files(&self) -> &dyn iyakki_core_api::HostFilesCore {
        self
    }
    fn file_scope(&self) -> &dyn iyakki_core_api::FileScope {
        &LocalFileScope
    }
    fn cloud(&self) -> &dyn iyakki_core_api::CloudModes {
        self
    }
    fn flows_view(&self) -> &dyn FlowsView {
        self
    }
    fn home_files(&self) -> &dyn HomeFiles {
        self
    }
    fn vault_view(&self) -> &dyn VaultView {
        self
    }
    fn settings_view(&self) -> &dyn SettingsView {
        self
    }
    fn session_resume(&self) -> &dyn SessionResume {
        self
    }
    fn startup(&self) -> &dyn iyakki_core_api::StartupFacts {
        self
    }
    fn ui_socket(&self) -> &dyn UiSocket {
        self
    }
    fn braille(&self) -> &dyn iyakki_core_api::BrailleLink {
        &crate::braille_link::REAL
    }
    fn app_data(&self) -> &dyn AppData {
        self
    }
    fn desktop(&self) -> &dyn Desktop {
        self
    }
    fn phone(&self) -> &dyn iyakki_core_api::phone::Phone {
        &self.phone
    }
    fn assistant(&self) -> &dyn iyakki_core_api::Assistant {
        match &self.assistant {
            Some(a) => &**a,
            None => &iyakki_core_api::NoAssistant,
        }
    }
    fn app_actions(&self) -> &dyn iyakki_core_api::AppActions {
        &self.app_actions
    }
    fn open_address(&self) -> &dyn iyakki_core_api::OpenAddress {
        &self.open_address
    }
    fn pq_security(&self) -> &dyn iyakki_core_api::PqSecurity {
        &self.pq
    }
    fn app_events(&self) -> &dyn iyakki_core_api::AppEvents {
        &*self.app_events
    }
    /// The tools of the open SDK apps as the program serves them: the broker of this process, which the run engine's host reads (F-SDK-2480).
    fn app_tools(&self) -> &dyn iyakki_core_api::AppTools {
        iyakki_core_api::apptools::shared_ref()
    }
    fn workspaces(&self) -> &dyn iyakki_core_api::Workspaces {
        &*self.workspaces
    }
    fn stereo(&self) -> &dyn iyakki_core_api::Stereo {
        match &self.stereo {
            Some(s) => &**s,
            None => &iyakki_core_api::NoStereo,
        }
    }
    fn cameras(&self) -> &dyn iyakki_core_api::Cameras {
        match &self.cameras {
            Some(c) => &**c,
            None => &iyakki_core_api::NoCameras,
        }
    }
    fn media(&self) -> &dyn iyakki_core_api::Media {
        match &self.media {
            Some(m) => &**m,
            None => &iyakki_core_api::NoMedia,
        }
    }
    fn monitors(&self) -> &dyn Monitors {
        self
    }
    fn browser(&self) -> &dyn iyakki_core_api::BrowserSessions {
        self.embedded.sessions()
    }
    fn mixer(&self) -> &dyn Mixer {
        self
    }
    fn audio_route(&self) -> Arc<dyn iyakki_core_api::AudioRoute> {
        Arc::new(iyakki_core_local::audioroute::LocalAudioRoute::system())
    }
    fn audio_route_at(&self, proc_root: &std::path::Path, sys_root: &std::path::Path) -> Arc<dyn iyakki_core_api::AudioRoute> {
        // a made-up tree keeps no mixer: the real one is only run on this computer
        if proc_root == std::path::Path::new(iyakki_core_local::kernelfacts::PROC) { self.audio_route() } else { Arc::new(iyakki_core_local::audioroute::LocalAudioRoute::at(proc_root, sys_root)) }
    }
    fn sound(&self) -> &dyn iyakki_core_api::SoundControl {
        self
    }
    fn cues(&self) -> &dyn iyakki_core_api::CuePlayer {
        self
    }
    fn app_status(&self) -> &dyn AppStatuses {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_proxy::{Upstream, UpstreamResponse};

    struct Dead;
    impl Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    fn core_in(tag: &str) -> (AgentCore, Arc<Services>, std::path::PathBuf) {
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-appstatus-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        (AgentCore::new(svc.clone()), svc, d)
    }

    /// F-NET-40 (test first; red: the real core answered the default `NoPhone` for everybody).
    #[test]
    fn the_real_core_serves_the_phone_of_the_person_on_the_screen() {
        use iyakki_core_api::phone::*;
        let (core, _svc, d) = core_in("phone");
        assert!(core.phone().allow_remove("+15550100", &Approval::answered_yes(Action::AllowRemove { number: "+15550100".into() }, false)).unwrap_err().contains("nobody is signed in"));
        if iyakki_core_local::resume::boot_id().is_empty() {
            // the live record is keyed by the Linux boot id: on another OS (a Mac build host) the signed-in part cannot run; it runs on Linux
            eprintln!("SKIPPED the signed-in part: no boot id on this OS");
            let _ = std::fs::remove_dir_all(d);
            return;
        }
        core.remember("alice");
        let a = Approval::answered_yes(Action::AllowAdd { name: "Mum".into(), number: "+15550100".into(), kind: NumberKind::Family }, false);
        core.phone().allow_add("Mum", "+15550100", NumberKind::Family, &a).unwrap();
        assert_eq!(core.phone().allowed().len(), 1);
        core.remember("bob");
        assert!(core.phone().allowed().is_empty(), "bob is on the screen now: his own list");
        let e = core.phone().messages(3).unwrap_err();
        assert!(!e.contains("no phone link"), "{e}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_core_answers_file_scope_exactly_as_the_agents_own_checks_do() {
        let (core, _svc, d) = core_in("scope");
        for role in [iyakki_sec::policy::Role::Admin, iyakki_sec::policy::Role::User] {
        let pol = iyakki_sec::policy::Policy::resolve(role, &Default::default());
        for p in [d.join("x"), std::path::PathBuf::from("/etc/passwd")] {
            assert_eq!(core.file_scope().check_read(&pol, "alice", &p), crate::scope::check_read(&pol, "alice", &p));
            assert_eq!(core.file_scope().check_write(&pol, "alice", &p), crate::scope::check_write(&pol, "alice", &p));
        }
        }
        assert_eq!(core.file_scope().home_root("alice", &d), crate::scope::home_root("alice", &d));
        let pol = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::User, &Default::default());
        assert_eq!(core.file_scope().roots(&pol, "alice", &d), crate::scope::file_roots(&pol, "alice", &d));
        assert_eq!(core.file_scope().resolve(&d, "sub/../x"), crate::scope::resolve(&d, "sub/../x"));
        let _ = std::fs::remove_dir_all(d);
    }

    /// F-SDK-4901 (test first; red: the apps were dropped when no ticket may be written, so `apps()` after the hand-over was empty).
    /// A person with NO developer switch and NO ticket still gets the open apps back after a live restart of the core, and the live record is gone at a sign-out.
    ///
    /// On the test kit since 2026-12-15 (F-TESTKIT-10): the real core on a private root, the test's own clock and boot id. Before, the test read
    /// the system clock once at its start and the core read it again at every call; in two of three gate runs a second began in between (the
    /// core syncs a file to disk there, slow on a loaded machine), the hand-over was then stamped EARLIER than the record it reads, and the
    /// record was refused as "from the future" (the next test shows exactly that). It also ran on Linux only (it needs a boot id).
    #[test]
    fn a_person_without_the_developer_switch_gets_the_open_apps_back_after_a_live_restart_and_a_sign_out_forgets_them() {
        iyakki_testkit::run("live-apps", |cx| {
            let fx = iyakki_testkit::fixture::boot::<crate::testfix::Real>(cx);
            let core = &fx.core.core;
            assert!(!core.allowed(), "no switch, no window");
            core.remember("alice");
            // the person works for a while: the screen refreshes the record seconds after the sign-in
            cx.clock().advance(std::time::Duration::from_secs(7));
            core.remember_apps(&["ide".to_string(), "chat".to_string()]);
            core.remember_items(&[("ide".to_string(), "/home/alice/a.rs".to_string())]);
            assert!(core.who().is_none() && core.apps().is_empty(), "not a ticket: nothing is signed in by it");
            // the live restart hands alice over: the NEW core stamps the hand-over with its own clock, a moment later
            cx.clock().advance(std::time::Duration::from_secs(2));
            let keys = vec![("alice".to_string(), "user".to_string(), [1u8; 32])];
            assert_eq!(crate::livekeys::hand_over_sessions_in(&fx.core.resume, &keys, cx.clock().now_unix()), vec!["alice".to_string()]);
            let again = fx.core.restarted_handle();
            assert!(again.allowed(), "the window is open");
            assert_eq!(again.who().as_deref(), Some("alice"));
            assert_eq!(again.apps(), vec!["ide".to_string(), "chat".to_string()]);
            assert_eq!(again.items(), vec![("ide".to_string(), "/home/alice/a.rs".to_string())]);
            // a sign-out forgets the record for good and ends the window
            core.forget();
            assert!(fx.core.resume.live_of("alice", cx.clock().now_unix()).0.is_empty());
            assert!(!again.allowed() && again.apps().is_empty());
        });
    }

    /// The cause of the gate failures of the test above (2026-12-15), made on purpose: a hand-over stamped one second EARLIER than the last
    /// refresh of the record (a clock read before the refresh, used after it) gives the apps back to nobody. The rule itself is right (a record
    /// "from the future" is not trusted, as after a clock that went back); the old test broke it whenever a second began between its two reads.
    #[test]
    fn a_hand_over_stamped_before_the_last_refresh_of_the_record_gives_no_apps_back() {
        iyakki_testkit::run("live-apps-stale-stamp", |cx| {
            let fx = iyakki_testkit::fixture::boot::<crate::testfix::Real>(cx);
            let core = &fx.core.core;
            let read_too_early = cx.clock().now_unix();
            core.remember("alice");
            cx.clock().advance(std::time::Duration::from_secs(1)); // the second that began in between
            core.remember_apps(&["ide".to_string(), "chat".to_string()]);
            let keys = vec![("alice".to_string(), "user".to_string(), [1u8; 32])];
            assert_eq!(crate::livekeys::hand_over_sessions_in(&fx.core.resume, &keys, read_too_early), vec!["alice".to_string()]);
            let again = fx.core.restarted_handle();
            assert_eq!(again.who().as_deref(), Some("alice"), "the person is put back");
            assert!(again.apps().is_empty(), "but the record is newer than the hand-over's stamp: it is not trusted");
            // the same steps with the stamp read at the hand-over (what the core does) give them back
            assert_eq!(crate::livekeys::hand_over_sessions_in(&fx.core.resume, &keys, cx.clock().now_unix()), vec!["alice".to_string()]);
            let again = fx.core.restarted_handle();
            assert_eq!(again.apps(), vec!["ide".to_string(), "chat".to_string()]);
            // the window closes by the clock (nobody waits two minutes for it): after it nothing is given back
            cx.clock().advance(std::time::Duration::from_secs(iyakki_core_local::resume::HANDOVER_SECS + 1));
            assert!(!again.allowed() && again.apps().is_empty(), "the hand-over window is over");
        });
    }

    /// F-SDK-9943 (test first; red: `remember_apps_for` did not exist): the open apps of a SECOND person (a connector or web session; only the screen wrote before) are kept in that
    /// person's own live record, come back after a live restart that handed them over, never touch the record of the person on the screen, and a name the record cannot hold writes nothing.
    #[test]
    fn the_apps_of_a_second_person_on_a_connector_session_come_back_after_a_live_restart_and_leave_the_screens_record_alone() {
        if iyakki_core_local::resume::boot_id().is_empty() {
            return; // a machine without a readable boot id (macOS) holds no ticket: nothing is handed over there, so there is nothing to test (the livekeys test checks that refusal)
        }
        let (core, svc, d) = core_in("live-apps-second");
        let now = crate::clock::now_unix() as u64;
        core.remember("alice");
        core.remember_apps(&["ide".to_string()]);
        core.remember_apps_for("bob", &["chat".to_string(), "files".to_string()]);
        core.remember_items_for("bob", &[("files".to_string(), "state:place=own;dir=Documents".to_string())]);
        core.remember_apps_for("", &["chat".to_string()]);
        core.remember_apps_for("mal\nlory", &["chat".to_string()]);
        let keys = vec![("alice".to_string(), "user".to_string(), [1u8; 32]), ("bob".to_string(), "user".to_string(), [2u8; 32])];
        assert_eq!(crate::livekeys::hand_over_sessions(svc.dir(), &keys, now), vec!["alice".to_string(), "bob".to_string()]);
        let r = iyakki_core_local::resume::Resume::new(svc.dir());
        assert_eq!(r.live_of("alice", now).0, vec!["ide".to_string()], "the screen's record is its own");
        let (apps, items) = r.live_of("bob", now);
        assert_eq!(apps, vec!["chat".to_string(), "files".to_string()]);
        assert_eq!(items, vec![("files".to_string(), "state:place=own;dir=Documents".to_string())]);
        assert!(r.live_of("mal\nlory", now).0.is_empty() && r.live_of("", now).0.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_core_answers_machine_facts_like_the_agents_own_readers() {
        let (core, _svc, d) = core_in("host");
        assert_eq!(core.host().cmdline(), crate::sysinfo::cmdline(crate::sysinfo::proc_root()));
        assert_eq!(core.host().product_name(), crate::sysinfo::product_name(crate::sysinfo::sys_root()));
        assert!(core.host().backlights(iyakki_core_api::LightKind::All).iter().all(|l| l.max > 0), "the core answers from its own /sys");
        assert_eq!(core.host().mem_total_kb(), crate::sysinfo::mem_total_kb(&crate::sysinfo::SysRoots::real()));
        assert!(core.host().shared_memory_dir().is_dir());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_local_host_reads_the_system_page_figures_like_the_sysinfo_functions_and_refuses_to_signal_process_one() {
        use iyakki_core_api::HostFacts;
        let r = iyakki_core_api::sysinfo::SysRoots::real();
        assert_eq!(super::LocalHost.cpu_count(&r), crate::sysinfo::cpu_count(&r));
        assert_eq!(super::LocalHost.memory_of(&r).total, crate::sysinfo::memory(&r).total);
        assert!(!super::LocalHost.processes(&r).is_empty());
        assert!(super::LocalHost.signal(1, true).is_err());
    }

    #[test]
    fn the_generated_facade_delegates_to_the_agents_own_functions() {
        use iyakki_agent_api::{AgentFiles, AgentOther};
        let api = crate::AgentApiImpl;
        assert_eq!(api.devtools_scrub_url("https://x.test/?token=abc"), crate::devtools::scrub_url("https://x.test/?token=abc"));
        assert_eq!(api.gitconn_host_of("git@example.test:a/b.git"), crate::gitconn::host_of("git@example.test:a/b.git"));
    }

    #[test]
    fn the_flows_facet_remembers_and_forgets_the_last_workflow_and_says_no_scheduler_without_an_engine() {
        let (core, svc, d) = core_in("flowslast");
        let f = core.flows_view();
        assert!(!f.last_flow_recorded("alice") && !f.scheduler_running("alice"), "nothing recorded, nothing running");
        crate::flows::set_last_flow(&svc, "alice", "nightly", "Nightly backup");
        assert!(f.last_flow_recorded("alice"), "the facet reads what the agent's own function wrote");
        f.clear_last_flow("alice");
        assert!(!f.last_flow_recorded("alice") && !crate::flows::last_flow_recorded(&svc, "alice"));
        f.stop_for_logout("alice"); // no engine: nothing to stop, no panic
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_core_decides_cloud_mode_from_the_machines_own_setting() {
        let (core, svc, d) = core_in("cloud");
        let said = core.cloud().detect();
        assert_eq!(said, crate::cloudmode::detect(svc.cloud_setting()), "the facet is the agent's own decision, with the person's setting read by the core");
        assert!(!said.why.is_empty(), "the mode always says why");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_core_says_nothing_when_there_is_nothing_to_say_and_names_overdue_tasks_and_running_jobs_with_the_real_numbers() {
        let (core, svc, d) = core_in("status");
        let said = |c: &AgentCore| -> Vec<(String, AppStatus)> { c.app_status().all("alice") };
        assert!(said(&core).iter().all(|(id, _)| id != "calendar" && id != "runs"), "no overdue task, no job: no status, no made-up figure");
        // an overdue task: CALENDAR needs the person, with the count as the badge
        let now = crate::clock::now_unix();
        svc.inbox.add_task("alice", "Pay the bill", "", Some(now - 3600), crate::inbox::Priority::Normal, "alice", now - 7200).unwrap();
        let (_, cal) = said(&core).into_iter().find(|(id, _)| id == "calendar").expect("calendar says something");
        assert_eq!((cal.kind, cal.count, cal.line.as_str()), (StatusKind::Attention, 1, "1 overdue task"));
        assert_eq!(cal.needs.as_ref().map(|n| n.0.as_str()), Some("Overdue"));
        assert!(core.app_status().all("bob").iter().all(|(id, _)| id != "calendar"), "another person's tasks are not shown");
        // a real job that runs: RUNS says so (a real process, started and stopped through the job manager)
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let spec = crate::jobs::Spec { label: "wait".into(), cmd: crate::jobs::Cmd::Shell("sleep 30".into()), cwd: work, workspace: String::new() };
        let job = svc.jobs.start("alice", &spec, &|_| Ok(())).unwrap();
        let (_, runs) = said(&core).into_iter().find(|(id, _)| id == "runs").expect("runs says something");
        assert_eq!((runs.kind, runs.line.as_str(), runs.needs.clone()), (StatusKind::Running, "1 job running", None));
        svc.jobs.stop("alice", &job.id, std::time::Duration::from_secs(2)).unwrap();
        assert!(said(&core).iter().all(|(id, _)| id != "runs"), "the job ended: the line goes away");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn usage_voice_doctor_and_learn_say_something_only_when_their_engine_published_a_number() {
        assert!(engine_statuses(None, false, None, 0).is_empty(), "nothing published: nothing said");
        assert!(engine_statuses(None, false, Some(0), 0).is_empty(), "a report with no problem says nothing");
        let v = engine_statuses(Some((900_000, 300_000, 12)), true, Some(2), 3);
        let by = |id: &str| v.iter().find(|(i, _)| i == id).map(|(_, s)| s.clone()).unwrap_or_else(|| panic!("{id} says nothing"));
        assert_eq!(by("usage").line, "1.2M tokens in 24 h");
        assert_eq!(by("voice").line, "Listening for the wake phrase");
        let d = by("doctor");
        assert_eq!((d.kind, d.count, d.line.as_str()), (StatusKind::Attention, 2, "2 problems found"));
        let l = by("learn");
        assert_eq!((l.kind, l.count, l.line.as_str()), (StatusKind::Attention, 3, "3 sessions due"));
        assert_eq!(l.needs.as_ref().map(|n| n.0.as_str()), Some("Study"));
        assert_eq!(engine_statuses(Some((1500, 0, 1)), false, None, 0)[0].1.line, "1k tokens in 24 h");
        assert_eq!(engine_statuses(Some((12, 3, 1)), false, None, 0)[0].1.line, "15 tokens in 24 h");
        assert_eq!(engine_statuses(None, false, Some(1), 1).iter().map(|(_, s)| s.line.clone()).collect::<Vec<_>>(), vec!["1 problem found".to_string(), "1 session due".to_string()]);
    }

    #[test]
    fn study_sessions_are_due_from_the_local_date_of_the_computers_zone_and_done_ones_are_not() {
        use iyakki_shared::study::{Plan, Session};
        let session = |date: &str, done: bool| Session { date: date.into(), time: "18:00".into(), minutes: 30, title: "t".into(), notes: String::new(), done };
        let plans = vec![Plan { id: "p".into(), topic: "x".into(), created: 0, unit: "days".into(), count: 4, every: "daily".into(), sessions: vec![session("2026-11-16", false), session("2026-11-17", true), session("2026-11-18", false), session("2026-11-19", false)], events: vec![] }];
        assert_eq!(crate::appfacts::learn_due(&plans, "2026-11-18"), 2, "yesterday's open one and today's");
        assert_eq!(crate::appfacts::learn_due(&plans, "2026-11-15"), 0);
        // the day boundary is the zone's midnight: the same instant is two different dates in two zones
        let zone = iyakki_clock::Zone::from_posix("UTC-9").expect("a fixed zone nine hours ahead");
        let late_utc = 1_795_000_000 - 1_795_000_000 % 86_400 + 20 * 3600; // 20:00 UTC
        let (utc, ahead) = (crate::appfacts::today_text(&iyakki_clock::Zone::utc(), late_utc), crate::appfacts::today_text(&zone, late_utc));
        assert_ne!(utc, ahead, "{utc} {ahead}");
    }

    #[test]
    fn inbox_cameras_and_the_dev_cluster_say_something_only_when_they_have_something_to_say() {
        assert!(more_statuses(0, &[], false, 0).is_empty());
        let v = more_statuses(2, &["Door".into(), "Yard".into()], true, 3);
        let by = |id: &str| v.iter().find(|(i, _)| i == id).map(|(_, s)| s.clone()).unwrap_or_else(|| panic!("{id} missing"));
        let inbox = by("inbox");
        assert_eq!((inbox.kind, inbox.count, inbox.line.as_str()), (StatusKind::Attention, 2, "2 messages need you"));
        assert_eq!(inbox.needs.as_ref().map(|n| n.0.as_str()), Some("Inbox"));
        assert_eq!(by("cameras").line, "Recording 2 cameras");
        assert_eq!(by("k8s").kind, StatusKind::Running);
        assert_eq!(by("flows").line, "3 flows running");
        assert_eq!(more_statuses(0, &[], false, 1)[0].1.line, "1 flow running");
        assert_eq!(crate::flows::running_for("nobody-has-an-engine"), 0);
        assert_eq!(more_statuses(1, &["Door".into()], false, 0).iter().find(|(i, _)| i == "cameras").unwrap().1.line, "Recording Door");
        assert_eq!(more_statuses(1, &[], false, 0)[0].1.line, "1 message needs you");
    }

    #[test]
    fn the_kinds_map_one_to_one_and_keep_their_priority_order() {
        let all = [SoundKind::Radio, SoundKind::Media, SoundKind::Notification, SoundKind::Speech, SoundKind::Alarm];
        for (i, k) in all.iter().enumerate() {
            assert_eq!(kind(*k).priority() as usize, i);
        }
    }

    #[test]
    fn what_a_tile_says_about_its_icon_comes_back_through_the_core_for_that_person_only_and_clears() {
        let (core, svc, d) = core_in("tilestatus");
        svc.set_tile_status("alice", "sample", Some(3), "3 things\u{7}here");
        let said = |u: &str| core.app_status().all(u).into_iter().find(|(id, _)| id == "sample");
        let (_, st) = said("alice").expect("the tile's words are in the list");
        assert_eq!((st.count, st.line.as_str(), st.kind), (3, "3 thingshere", StatusKind::Running));
        assert!(said("bob").is_none(), "another person does not see it");
        svc.set_tile_status("alice", "sample", Some(7), "x".repeat(100).as_str());
        assert_eq!(said("alice").unwrap().1.line.chars().count(), 40);
        svc.set_tile_status("alice", "sample", None, "");
        assert!(said("alice").is_none(), "an empty status clears it");
        for i in 0..80 {
            svc.set_tile_status("alice", &format!("t{i}"), Some(1), "x");
        }
        assert_eq!(core.app_status().all("alice").len(), 64, "at most 64 tiles are kept per person");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A one-page web server on a free loopback port (a thread of the test).
    fn page_server(body: &'static str) -> u16 {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { break };
                let mut got = Vec::new();
                let mut buf = [0u8; 1024];
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => got.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        port
    }

    /// A loopback page server that stops in Drop (the thread ends when the flag is set and a last connection wakes it).
    struct PageGuard {
        port: u16,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }
    impl PageGuard {
        fn start(body: &'static str) -> PageGuard {
            use std::io::{Read, Write};
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = stop.clone();
            let thread = std::thread::spawn(move || {
                for s in l.incoming() {
                    if flag.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let Ok(mut s) = s else { break };
                    let mut got = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => got.extend_from_slice(&buf[..n]),
                        }
                    }
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
            });
            PageGuard { port, stop, thread: Some(thread) }
        }
    }
    impl Drop for PageGuard {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    #[test]
    fn a_page_that_cannot_be_reached_says_so_in_words_and_the_next_page_still_loads_through_the_real_transport() {
        use iyakki_core_api::browsersession::{Navigate, OpenSpec};
        let (core, _svc, d) = core_in("embed-browser-down");
        let b = core.browser();
        let id = b.open("alice", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
        // nothing listens on this port: the state must end with a sentence for the person, never stay loading or empty
        let down = iyakki_testkit::closed_port();
        b.navigate("alice", "sample", id, &Navigate::Url(format!("http://127.0.0.1:{down}/"))).unwrap();
        let st = iyakki_testkit::wait_for_state(std::time::Duration::from_secs(20), || {
            let st = b.state("alice", "sample", id).map_err(|e| format!("{e:?}"))?;
            if st.loading { Err("still loading".to_string()) } else { Ok(st) }
        });
        let said = st.error.clone().unwrap_or_default();
        assert!(!said.trim().is_empty(), "an unreachable page must come with a sentence, got {st:?}");
        // the same view then loads a real page from a loopback server that stops when the test ends
        let page = PageGuard::start("<html><head><title>Back again</title></head><body><p>Second page</p></body></html>");
        b.navigate("alice", "sample", id, &Navigate::Url(format!("http://127.0.0.1:{}/", page.port))).unwrap();
        let st = iyakki_testkit::wait_for_state(std::time::Duration::from_secs(20), || {
            let st = b.state("alice", "sample", id).map_err(|e| format!("{e:?}"))?;
            if st.loading || st.title != "Back again" { Err(format!("{st:?}")) } else { Ok(st) }
        });
        assert_eq!(st.error, None);
        assert!(b.frame("alice", "sample", id, 0).unwrap().unwrap().list.contains("Second"));
        drop(page);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_device_core_serves_embedded_browser_views_over_the_real_transport_and_obeys_its_switch_and_the_known_bad_list() {
        use iyakki_core_api::browsersession::{BrowserError, Navigate, OpenSpec, Refusal};
        let (core, _svc, d) = core_in("embed-browser");
        let port = page_server("<html><head><title>Embedded</title></head><body><h1>Hello from the loopback</h1></body></html>");
        let b = core.browser();
        let id = b.open("alice", "sample", &OpenSpec::new(320.0, 240.0)).unwrap();
        b.navigate("alice", "sample", id, &Navigate::Url(format!("http://127.0.0.1:{port}/"))).unwrap();
        let t = std::time::Instant::now();
        let st = loop {
            let st = b.state("alice", "sample", id).unwrap();
            if !st.loading || t.elapsed().as_secs() > 15 {
                break st;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!((st.title.as_str(), st.error), ("Embedded", None));
        assert!(b.frame("alice", "sample", id, 0).unwrap().unwrap().list.contains("Hello"));
        // another AgentCore over the same data folder sees the same session (the shell builds more than one handle)
        let again = AgentCore::new(core.services.clone());
        assert!(again.browser().state("alice", "sample", id).is_ok());
        // a site on the person's known-bad list is refused by the core before anything is sent
        let guard = iyakki_web::badsites::Guard::global();
        let mut list = iyakki_web::badsites::BadSites::default();
        list.read_text("embed-bad.example phishing\n");
        guard.set(list, true);
        let e = b.navigate("alice", "sample", id, &Navigate::Url("https://embed-bad.example/".into())).unwrap_err();
        guard.set(iyakki_web::badsites::BadSites::default(), true);
        assert!(matches!(e, BrowserError::Refused(Refusal::KnownBad { .. })), "{e:?}");
        // the person's switch: off ends the views and refuses new ones; on opens again
        b.set_enabled("alice", false).unwrap();
        assert!(!b.enabled("alice"));
        assert_eq!(b.state("alice", "sample", id), Err(BrowserError::NoSuchSession));
        assert_eq!(b.open("alice", "sample", &OpenSpec::new(100.0, 100.0)), Err(BrowserError::Refused(Refusal::Off)));
        assert!(b.open("bob", "sample", &OpenSpec::new(100.0, 100.0)).is_ok(), "the switch is the person's");
        b.set_enabled("alice", true).unwrap();
        assert!(b.enabled("alice") && b.open("alice", "sample", &OpenSpec::new(100.0, 100.0)).is_ok());
        assert_eq!(b.open_views("alice"), 1);
        assert!(b.set_enabled("../x", false).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    struct Everyone;
    impl iyakki_core_api::PolicySource for Everyone {
        fn policy_of(&self, user: &str) -> Option<iyakki_sec::policy::Policy> {
            match user {
                "admin" => Some(iyakki_sec::policy::Role::Admin.template()),
                "guest" => {
                    let mut p = iyakki_sec::policy::Role::Guest.template();
                    p.cli = iyakki_sec::policy::CliLevel::Off;
                    Some(p)
                }
                _ => None,
            }
        }
    }

    /// KI-49505 (found in a QEMU run of the split image, F-SDK-1462): the audit sink of the port lines (`files.port.read` and the others, written through
    /// `services.browser`) was set only by the web agent's tick in the UI program, so on a machine where the UI is its own program the core wrote none of them.
    /// `Services::wire_port_audit` is what the core's start calls. Test first (red: no such method).
    #[test]
    fn the_core_wires_the_audit_of_the_port_lines_at_its_start_and_a_later_wire_keeps_the_first() {
        let (core, svc, d) = core_in("portauditwire");
        let core = core.with_policies(Arc::new(Everyone));
        let f = d.join("w.txt");
        std::fs::write(&f, b"abc").unwrap();
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        assert!(!svc.browser.has_audit());
        let l2 = lines.clone();
        svc.wire_port_audit(Arc::new(move |u: &str, e: &str, d: &str| l2.lock().unwrap().push(format!("{u} {e} {d}"))));
        assert!(svc.browser.has_audit());
        let other = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let o2 = other.clone();
        svc.wire_port_audit(Arc::new(move |u: &str, e: &str, d: &str| o2.lock().unwrap().push(format!("{u} {e} {d}"))));
        if core.port_files().read("admin", &f.display().to_string(), 100).is_ok() {
            let log = lines.lock().unwrap().join("\n");
            assert!(log.contains("admin files.port.read w.txt 3 bytes"), "{log}");
            assert!(other.lock().unwrap().is_empty(), "the second wire must not replace the first");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn files_for_the_ports_follow_the_persons_file_rules_name_only_in_the_audit_and_keep_the_machine_config_for_administrators() {
        let (core, svc, d) = core_in("portfiles");
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        svc.browser.set_audit(Arc::new(move |u: &str, e: &str, d: &str| l2.lock().unwrap().push(format!("{u} {e} {d}"))));
        let core = core.with_policies(Arc::new(Everyone));
        let pf = core.port_files();
        let docs = d.join("docs");
        std::fs::create_dir_all(docs.join("STICK")).unwrap();
        std::fs::write(docs.join("a.PDF"), b"%PDF-secret-words").unwrap();
        std::fs::write(docs.join("b.txt"), b"text").unwrap();
        let (file, dir) = (docs.join("a.PDF").display().to_string(), docs.display().to_string());
        let admin = iyakki_sec::policy::Role::Admin.template();
        // the answer is the file rules' answer: allowed exactly where `scope::check_read` allows it, in the same words when refused
        let allowed = crate::scope::check_read(&admin, "admin", &docs.join("a.PDF"));
        assert_eq!(pf.read("admin", &file, 100).map(|b| b.len()).map_err(|e| e.contains("permission denied")), allowed.clone().map(|_| 17).map_err(|_| true));
        assert!(pf.read("admin", "relative/x", 10).unwrap_err().contains("not a full path"));
        assert!(pf.read("nobody", &file, 10).unwrap_err().contains("does not know"), "an account the core does not know reads nothing");
        assert!(pf.read("guest", "/etc/shadow", 10).is_err(), "a guest reads no system file");
        if allowed.is_ok() {
            assert!(pf.read("admin", &file, 5).unwrap_err().contains("bigger"));
            let st = pf.stat("admin", &file).unwrap();
            assert!(st.is_file && st.len == 17);
            assert_eq!(pf.list_ext("admin", &dir, "pdf", 10).unwrap(), [("a.PDF".to_string(), file.clone())]);
            assert_eq!(pf.list_dirs("admin", &dir, 10).unwrap().len(), 1);
            if crate::scope::check_write(&admin, "admin", &docs.join("a (filled).PDF")).is_ok() {
                assert_eq!(pf.write_copy_beside("admin", &file, "filled", b"%PDF-new").unwrap(), "a (filled).PDF");
                assert_eq!(pf.write_copy_beside("admin", &file, "filled", b"%PDF-newer").unwrap(), "a (filled 2).PDF", "never over a copy that is there");
                assert_eq!(std::fs::read(docs.join("a.PDF")).unwrap(), b"%PDF-secret-words", "the original is untouched");
                assert_eq!(std::fs::read(docs.join("a (filled).PDF")).unwrap(), b"%PDF-new");
                assert!(pf.write_copy_beside("admin", &file, "../x", b"x").is_err());
            }
            assert!(pf.write_copy_beside("guest", "/etc/shadow", "filled", b"x").is_err(), "a guest writes next to no system file");
            assert!(pf.remove_inside("admin", &dir, "../x").is_err() && pf.remove_inside("admin", &dir, "STICK").is_err(), "a folder or a way out is no plain file");
            if crate::scope::check_write(&admin, "admin", &docs.join("b.txt")).is_ok() {
                pf.remove_inside("admin", &dir, "b.txt").unwrap();
                assert!(!docs.join("b.txt").exists());
            }
        }
        // the machine's config: named, read by anybody the core knows, written by an administrator
        assert_eq!(pf.config_get("guest", "mesh").unwrap(), "");
        assert!(pf.config_set("guest", "mesh", "{}").unwrap_err().contains("only an administrator"));
        assert!(pf.config_set("admin", "passwd", "x").is_err() && pf.config_get("admin", "../x").is_err());
        pf.config_set("admin", "mesh", "{\"address\":\"a\"}").unwrap();
        assert_eq!(pf.config_get("guest", "mesh").unwrap(), "{\"address\":\"a\"}");
        assert_eq!(std::fs::read_to_string(svc.dir().join("mesh.json")).unwrap(), "{\"address\":\"a\"}", "the file the Mesh page always used");
        let log = lines.lock().unwrap().join("\n");
        assert!(log.contains("admin files.port.config.set mesh") && log.contains("guest files.port.config.refused mesh"), "{log}");
        assert!(!log.contains("secret-words") && !log.contains("address"), "what is in a file is never in the audit: {log}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn host_files_are_done_by_the_core_inside_the_host_home_for_a_known_person_and_audited_by_names() {
        use iyakki_core_api::hostfacet::{HfCopy, HfOnExists};
        use iyakki_shared::hostfiles as hf;
        let _g = hf::test_guard();
        let (core, svc, d) = core_in("hostfiles");
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        svc.browser.set_audit(Arc::new(move |u: &str, e: &str, d: &str| l2.lock().unwrap().push(format!("{u} {e} {d}"))));
        let core = core.with_policies(Arc::new(Everyone));
        let host = d.join("host");
        for p in ["Documents", "Music/Album", ".ssh"] {
            std::fs::create_dir_all(host.join(p)).unwrap();
        }
        std::fs::write(host.join("Documents/a.csv"), "id\n1\n").unwrap();
        std::fs::write(host.join(".ssh/id_rsa"), "secret").unwrap();
        std::os::unix::fs::symlink("/etc", host.join("etc")).unwrap();
        let host = std::fs::canonicalize(host).unwrap();
        hf::set_enabled(true);
        hf::set_host_home(Some(host.clone()));
        let hfc = core.host_files();
        let s = |p: &std::path::Path| p.display().to_string();
        // a person the core does not know gets nothing, whatever the program says
        assert!(hfc.availability("nobody").unwrap_err().contains("does not know"));
        assert!(hfc.listing("nobody", &s(&host)).is_err() && hfc.home("nobody").is_none() && hfc.mounts("nobody").is_empty());
        assert!(hfc.copy_start("nobody", &[s(&host.join("Documents"))], HfOnExists::Fail, None).is_err());
        // browsing: no hidden folder, no link that leads out, a folder outside the home gives the home
        let l = hfc.listing("admin", "").unwrap();
        assert_eq!(l.dirs.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Documents", "Music"], "{l:?}");
        assert_eq!(hfc.listing("admin", "/etc").unwrap().dir, s(&host));
        assert!(hfc.resolve("admin", &s(&host.join(".ssh/id_rsa"))).is_none() && hfc.resolve("admin", "/etc/passwd").is_none());
        // the person's consent and shares
        assert!(!hfc.consented("admin"));
        hfc.consent("admin").unwrap();
        assert!(hfc.consented("admin") && !hfc.consented("guest"));
        let m = hfc.link("admin", &s(&host.join("Music/Album"))).unwrap();
        assert_eq!((m.name.as_str(), m.write), ("Album", false));
        assert!(hfc.link("admin", &s(&host)).is_err() && hfc.link("admin", "/etc").is_err());
        assert!(hfc.mounts("guest").is_empty(), "a share is the person's own");
        // an import: the source is held to the host home, the destination is the person's Uploads folder named by the core
        assert!(hfc.copy_start("admin", &["/etc/passwd".into()], HfOnExists::Fail, None).unwrap_err().contains("outside"));
        assert!(hfc.plan("admin", &[s(&host.join(".ssh/id_rsa"))]).refused[0].contains("hidden"));
        hfc.copy_start("admin", &[s(&host.join("Documents/a.csv"))], HfOnExists::Fail, Some("Album".into())).unwrap();
        assert!(hfc.copy_start("admin", &[s(&host.join("Documents/a.csv"))], HfOnExists::Fail, None).is_err(), "one copy at a time");
        let t = std::time::Instant::now();
        let done = loop {
            match hfc.copy_poll("admin") {
                HfCopy::Done(r) => break r,
                _ if t.elapsed().as_secs() > 30 => panic!("still running"),
                _ => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        };
        assert_eq!(done.unwrap(), (1, Some("Album".to_string())));
        let up = crate::scope::home_root_for_writes("admin", svc.dir()).join("Uploads/a.csv");
        assert_eq!(std::fs::read_to_string(&up).unwrap(), "id\n1\n");
        assert!(hfc.mounts("admin").is_empty(), "the share was converted to a copy");
        // a save never replaces, goes only inside the host home, and takes only a file the person's rules let them read
        let out = hfc.export("admin", &s(&host.join("Documents")), "copy.csv", &s(&up)).unwrap();
        assert!(out.ends_with("Documents/copy.csv") && std::fs::read_to_string(&out).unwrap() == "id\n1\n");
        assert!(hfc.export("admin", &s(&host.join("Documents")), "copy.csv", &s(&up)).unwrap_err().contains("nothing was replaced"));
        assert!(hfc.export("admin", &s(&host.join("Documents")), "../x", &s(&up)).unwrap_err().contains("plain file name"));
        assert!(hfc.export("admin", "/etc", "x", &s(&up)).is_err());
        assert!(hfc.export("admin", &s(&host.join("Documents")), "pw.txt", "/etc/shadow").is_err(), "a file the person may not read is not saved to the host");
        assert!(!host.join("Documents/pw.txt").exists());
        // staging keeps only a plain name in the person's own folder
        let staged = hfc.stage_bytes("admin", "../../evil.txt", b"hi").unwrap();
        assert!(staged.ends_with("host-out/admin/evil.txt") && std::fs::read(&staged).unwrap() == b"hi");
        assert!(hfc.stage_bytes("nobody", "x", b"x").is_err());
        let log = lines.lock().unwrap().join("\n");
        for want in ["admin host.consent", "admin host.mount.add host:Album", "admin host.import 1 files", "admin host.mount.remove host:Album (converted", "admin host.export", "admin host.stage evil.txt 2 bytes"] {
            assert!(log.contains(want), "{want}: {log}");
        }
        assert!(!log.contains("secret") && !log.contains("id\n1"), "what is in a file is never in the audit: {log}");
        hf::set_host_home(None);
        hf::set_enabled(false);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn host_files_can_be_copied_into_a_folder_of_the_persons_own_files_and_nowhere_else() {
        use iyakki_core_api::hostfacet::{HfCopy, HfOnExists};
        use iyakki_shared::hostfiles as hf;
        let _g = hf::test_guard();
        let (core, svc, d) = core_in("hostfiles-into");
        let core = core.with_policies(Arc::new(Everyone));
        let host = d.join("host");
        std::fs::create_dir_all(host.join("Documents")).unwrap();
        std::fs::write(host.join("Documents/a.csv"), "id\n1\n").unwrap();
        let host = std::fs::canonicalize(host).unwrap();
        hf::set_enabled(true);
        hf::set_host_home(Some(host.clone()));
        let hfc = core.host_files();
        let src = host.join("Documents/a.csv").display().to_string();
        let home = crate::scope::home_root_for_writes("admin", svc.dir());
        std::fs::create_dir_all(home.join("Music/Album")).unwrap();
        std::os::unix::fs::symlink("/etc", home.join("leak")).unwrap();
        let wait = || {
            let t = std::time::Instant::now();
            loop {
                match hfc.copy_poll("admin") {
                    HfCopy::Done(r) => break r,
                    _ if t.elapsed().as_secs() > 30 => panic!("still running"),
                    _ => std::thread::sleep(std::time::Duration::from_millis(2)),
                }
            }
        };
        // the plan names the folder it would copy into and refuses what could climb out of the person's files
        assert_eq!(hfc.plan_into("admin", &[src.clone()], "Music/Album").files, 1);
        for bad in ["../x", "/etc", "Music/../..", "leak", "Music/missing", ".hidden"] {
            assert!(!hfc.plan_into("admin", &[src.clone()], bad).refused.is_empty(), "{bad}");
            assert!(hfc.copy_start_into("admin", &[src.clone()], bad, HfOnExists::Fail, None).is_err(), "{bad}");
        }
        assert!(hfc.copy_start_into("nobody", &[src.clone()], "Music", HfOnExists::Fail, None).is_err(), "a person the core does not know gets nothing");
        hfc.copy_start_into("admin", &[src.clone()], "Music/Album", HfOnExists::Fail, None).unwrap();
        assert_eq!(wait().unwrap().0, 1);
        assert_eq!(std::fs::read_to_string(home.join("Music/Album/a.csv")).unwrap(), "id\n1\n");
        assert!(!home.join("Uploads/a.csv").exists(), "it went where it was told, not to Uploads");
        // an empty folder is the Uploads folder, as the older call
        hfc.copy_start_into("admin", &[src.clone()], "", HfOnExists::Fail, None).unwrap();
        assert_eq!(wait().unwrap().0, 1);
        assert!(home.join("Uploads/a.csv").exists());
        hf::set_host_home(None);
        hf::set_enabled(false);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_embedded_terminal_belongs_to_one_person_is_limited_in_number_checked_by_policy_and_audited_by_command_word_only() {
        use iyakki_core_api::terminal::{MAX_SESSIONS};
        let (core, svc, d) = core_in("terminal");
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        svc.browser.set_audit(Arc::new(move |u: &str, e: &str, d: &str| l2.lock().unwrap().push(format!("{u} {e} {d}"))));
        let core = core.with_policies(Arc::new(Everyone));
        let t = core.terminal();
        // no account, or a terminal switched off for the account: no session
        assert!(t.open("nobody", "app").unwrap_err().contains("no terminal"));
        assert!(t.open("guest", "app").unwrap_err().contains("disabled"));
        let a = t.open("admin", "app").unwrap();
        // another person cannot use or answer this session
        assert!(t.run("guest", &a.id, "ls").is_err());
        assert!(t.run("admin", "t999", "ls").is_err());
        // limits on lines and sessions
        assert!(t.run("admin", &a.id, "").is_err() && t.run("admin", &a.id, "ls\nrm x").is_err());
        let mut ids = vec![a.id.clone()];
        for _ in 1..MAX_SESSIONS {
            ids.push(t.open("admin", "app").unwrap().id);
        }
        assert!(t.open("admin", "app").unwrap_err().contains("at most"));
        t.close("admin", &ids[1]);
        assert!(t.open("admin", "app").is_ok(), "a closed session frees a place");
        // a change waits; the audit names the command word and never the arguments
        let r = t.run("admin", &a.id, "mkdir secret-folder-name").unwrap();
        assert!(r.approval.is_some());
        assert!(t.decide("guest", &a.id, &r.approval.as_ref().unwrap().call, true).is_err(), "another person cannot answer");
        t.decide("admin", &a.id, &r.approval.unwrap().call, false).unwrap();
        t.run("admin", &a.id, "echo private words").unwrap();
        let log = lines.lock().unwrap().join("\n");
        assert!(log.contains("admin terminal.embedded.asked mkdir") && log.contains("terminal.embedded.denied mkdir") && log.contains("terminal.embedded.run echo"), "{log}");
        assert!(!log.contains("secret-folder-name") && !log.contains("private words"), "no arguments in the audit: {log}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_full_terminal_waits_for_the_yes_needs_the_full_level_and_is_audited_without_what_was_typed() {
        use iyakki_core_api::terminal::{PtyKey, PtyMods};
        let (core, svc, d) = core_in("terminalpty");
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        svc.browser.set_audit(Arc::new(move |u: &str, e: &str, d: &str| l2.lock().unwrap().push(format!("{u} {e} {d}"))));
        let core = core.with_policies(Arc::new(Everyone));
        let t = core.terminal();
        assert!(t.pty_open("nobody", "app", 80, 24).unwrap_err().contains("no terminal"));
        assert!(t.pty_open("guest", "app", 80, 24).unwrap_err().contains("disabled"));
        assert!(t.pty_open("admin", "app", 0, 24).is_err());
        let pod = iyakki_core_api::terminal::PtyExec { namespace: "shop".into(), pod: "web-1".into(), ..Default::default() };
        assert!(t.pty_open_exec("nobody", "app", 80, 24, &pod).unwrap_err().contains("no terminal"));
        assert!(t.pty_open_exec("guest", "app", 80, 24, &pod).unwrap_err().contains("disabled"));
        assert!(t.pty_open_exec("admin", "app", 80, 24, &iyakki_core_api::terminal::PtyExec { pod: "A b".into(), ..pod.clone() }).is_err());
        let e = t.pty_open_exec("admin", "app", 80, 24, &pod).unwrap();
        assert!(e.approval.summary.contains("pod web-1"), "the question names the pod");
        t.pty_decide("admin", &e.id, &e.approval.call, false).unwrap();
        let o = t.pty_open("admin", "app", 80, 24).unwrap();
        assert!(t.pty_key("admin", &o.id, PtyKey::Enter, PtyMods::default()).is_err(), "nothing before the yes");
        assert!(t.pty_decide("guest", &o.id, &o.approval.call, true).is_err());
        t.pty_decide("admin", &o.id, &o.approval.call, false).unwrap();
        assert!(t.pty_frame("admin", &o.id).is_err());
        t.pty_close("admin", &o.id);
        let log = lines.lock().unwrap().join("\n");
        assert!(log.contains("admin terminal.embedded.pty.asked app exec shop/web-1") && log.contains("admin terminal.embedded.pty.asked app") && log.contains("terminal.embedded.pty.denied app"), "{log}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_browser_tile_reads_the_home_folder_through_the_real_facet_and_never_leaves_it() {
        use crate::webservice::tilehome::{plan, run};
        let (core, _svc, d) = core_in("tilehome");
        let home = crate::scope::home_root_for_writes("alice", core.services.dir());
        std::fs::create_dir_all(home.join("Docs")).unwrap();
        std::fs::write(home.join("Docs/a.txt"), "hello tile").unwrap();
        std::fs::write(home.join(".secret"), "no").unwrap();
        let outside = d.join("outside.txt");
        std::fs::write(&outside, "secret").unwrap();
        let _ = std::os::unix::fs::symlink(&outside, home.join("link.txt"));
        let ask = |m: &str, a: &str| plan(m, a).and_then(|r| run(&core, "alice", &r));
        let l: serde_json::Value = serde_json::from_str(&ask("list", "{}").unwrap()).unwrap();
        let names: Vec<&str> = l["entries"].as_array().unwrap().iter().filter_map(|e| e["name"].as_str()).collect();
        assert!(names.contains(&"Docs") && !names.contains(&".secret") && !names.contains(&"link.txt"), "{names:?}");
        let t: serde_json::Value = serde_json::from_str(&ask("read", r#"{"path":"Docs/a.txt"}"#).unwrap()).unwrap();
        assert_eq!(t["text"], "hello tile");
        for (m, a) in [("read", r#"{"path":"link.txt"}"#), ("read", r#"{"path":".secret"}"#), ("list", r#"{"dir":"nope"}"#), ("list", r#"{"dir":".."}"#), ("change", "{}")] {
            assert!(ask(m, a).is_err(), "{m} {a}");
        }
        // another person has another home
        let other = plan("list", "{}").and_then(|r| run(&core, "bob", &r)).unwrap();
        assert!(!other.contains("Docs"), "{other}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_tile_change_to_the_home_folder_is_planned_asked_in_the_page_and_made_by_the_real_core_only_after_the_yes() {
        use crate::webservice::tilehome::{change_words, plan, run, run_change, Req};
        let (core, _svc, d) = core_in("tilehome-change");
        let home = crate::scope::home_root_for_writes("alice", core.services.dir());
        std::fs::create_dir_all(home.join("Docs")).unwrap();
        std::fs::write(home.join("Docs/a.txt"), "old").unwrap();
        let files: &dyn iyakki_core_api::Files = &core;
        let req = |m: &str, a: &str| plan(m, a).unwrap();
        // `run` alone never changes anything
        let save = req("change", r#"{"kind":"save","path":"Docs/b.txt","text":"new words"}"#);
        assert!(run(files, "alice", &save).is_err() && !home.join("Docs/b.txt").exists());
        // the words of the page's question name the change and not the text
        let Req::Change(c) = &save else { panic!() };
        assert!(change_words(c).contains("Docs/b.txt") && !change_words(c).contains("new words"));
        // after the yes in the page the real core makes the change, once, for this person only
        let ok = |r: &Req| match r { Req::Change(c) => run_change(files, "alice", c), _ => unreachable!() };
        assert!(ok(&save).unwrap().contains("done"));
        assert_eq!(std::fs::read_to_string(home.join("Docs/b.txt")).unwrap(), "new words");
        ok(&req("change", r#"{"kind":"make_dir","dir":"Docs","name":"sub"}"#)).unwrap();
        assert!(home.join("Docs/sub").is_dir());
        ok(&req("change", r#"{"kind":"rename","path":"Docs/a.txt","new_name":"c.txt"}"#)).unwrap();
        assert!(!home.join("Docs/a.txt").exists() && home.join("Docs/c.txt").exists());
        ok(&req("change", r#"{"kind":"trash","path":"Docs/c.txt"}"#)).unwrap();
        assert!(!home.join("Docs/c.txt").exists());
        // a change outside the home or onto a hidden name is refused before anybody is asked
        for bad in [r#"{"kind":"trash","path":"../x"}"#, r#"{"kind":"save","path":".secret","text":"x"}"#, r#"{"kind":"rename","path":"Docs/b.txt","new_name":"../b"}"#] {
            assert!(plan("change", bad).is_err(), "{bad}");
        }
        // another person's home is another folder: nothing of alice's is touched
        assert!(run_change(files, "bob", &iyakki_core_api::FileChange::Trash { path: "Docs/b.txt".into() }).is_err());
        assert_eq!(std::fs::read_to_string(home.join("Docs/b.txt")).unwrap(), "new words");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_browser_tile_runs_a_page_through_the_real_sessions_for_its_own_id_only_and_the_known_bad_list_still_applies() {
        use crate::webservice::tilebrowser::{plan, run};
        let (core, _svc, d) = core_in("tile-browser");
        let port = page_server("<html><head><title>Tile page</title></head><body><h1>Hello from the loopback</h1></body></html>");
        let b = core.shared_browser();
        let call = |tile: &str, user: &str, m: &str, a: &str| plan(m, a).and_then(|r| run(&*b, user, tile, &r));
        let id: serde_json::Value = serde_json::from_str(&call("tile-a", "alice", "open", r#"{"width":320,"height":240}"#).unwrap()).unwrap();
        let n = id["id"].as_u64().unwrap();
        call("tile-a", "alice", "navigate", &format!(r#"{{"id":{n},"kind":"url","url":"http://127.0.0.1:{port}/"}}"#)).unwrap();
        let t = std::time::Instant::now();
        let st = loop {
            let st: serde_json::Value = serde_json::from_str(&call("tile-a", "alice", "state", &format!(r#"{{"id":{n}}}"#)).unwrap()).unwrap();
            if st["loading"] == false || t.elapsed().as_secs() > 15 {
                break st;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(st["title"], "Tile page");
        let fr: serde_json::Value = serde_json::from_str(&call("tile-a", "alice", "frame", &format!(r#"{{"id":{n},"since":0}}"#)).unwrap()).unwrap();
        assert!(fr["list"].as_str().unwrap().contains("Hello"), "{fr}");
        // another tile, or another person, does not reach this session
        assert!(call("tile-b", "alice", "state", &format!(r#"{{"id":{n}}}"#)).is_err());
        assert!(call("tile-a", "bob", "state", &format!(r#"{{"id":{n}}}"#)).is_err());
        // a page asks for nothing here: no prompts, and a yes for a prompt that is not there is refused by the core
        assert_eq!(call("tile-a", "alice", "prompts", &format!(r#"{{"id":{n}}}"#)).unwrap(), "[]");
        assert!(call("tile-a", "alice", "answer", &format!(r#"{{"id":{n},"prompt":99,"allow":false}}"#)).is_err());
        // the known-bad list is the core's, whoever asks
        let guard = iyakki_web::badsites::Guard::global();
        let mut list = iyakki_web::badsites::BadSites::default();
        list.read_text("tile-bad.example phishing\n");
        guard.set(list, true);
        let e = call("tile-a", "alice", "navigate", &format!(r#"{{"id":{n},"kind":"url","url":"https://tile-bad.example/"}}"#));
        guard.set(iyakki_web::badsites::BadSites::default(), true);
        assert!(e.unwrap_err().contains("known-bad"));
        call("tile-a", "alice", "close", &format!(r#"{{"id":{n}}}"#)).unwrap();
        assert!(call("tile-a", "alice", "state", &format!(r#"{{"id":{n}}}"#)).is_err(), "closed");
        let _ = std::fs::remove_dir_all(d);
    }
}
