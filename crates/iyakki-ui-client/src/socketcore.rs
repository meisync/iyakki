//! The UI's `Core` handle as a client of the core's UI socket (F-SPLIT-03, first slice): ONE domain is real end to end, the machine's
//! settings read as text (`settings_view`), carried by the typed contract over a unix socket with the scopes the listener grants. Every
//! The embedded assistant (with pushed events) and the camera views are carried too (`facets`, F-SDK-85, F-SDK-166). Every other facet answers in plain words that it is not served over the socket yet (sound, app statuses) or takes the trait's own default.
//!
//! The UI program that uses this does not exist yet (it needs its own `main`, see docs/development/UI-BOUNDARY.md); this is the part of
//! it that can be built and tested now.


use std::any::Any;

use iyakki_core_api::contract::{CallContext, SettingValue, Settings};
use iyakki_core_api::{AppStatus, AppStatuses, Core, Mixer, MixerStats, FlowsView, SettingsView, SoundKind, VaultView};

use crate::client::{Connection, Remote, RemoteFlows, RemoteSharedSettings, RemoteVault};

/// Sound is not served over the socket: nothing plays, and the mixer says so.
struct NoMixer;

impl Mixer for NoMixer {
    fn stats(&self) -> Option<MixerStats> {
        None
    }
    fn active_sources(&self) -> Vec<(String, u32)> {
        Vec::new()
    }
    fn play_wav(&self, _: SoundKind, _: &str, _: &[u8]) -> Result<Box<dyn Any + Send>, String> {
        Err("sound is not served over the UI socket yet".into())
    }
}

struct NoStatuses;

impl AppStatuses for NoStatuses {
    fn all(&self, _: &str) -> Vec<(String, AppStatus)> {
        Vec::new()
    }
}

/// The settings domain over the socket.
pub struct SocketSettings {
    remote: RemoteSharedSettings,
}

/// The flows domain over the socket (list only here).
pub struct SocketFlows {
    remote: RemoteFlows,
}

impl FlowsView for SocketFlows {
    fn list(&self, _user: &str, _may_use: bool) -> Result<Vec<(String, String)>, String> {
        self.remote.list().map(|v| v.into_iter().map(|f| (f.id, f.name)).collect()).map_err(|e| e.to_string())
    }
}

/// The vault domain over the socket (status only: the unlock needs the machine's own seat).
pub struct SocketVault {
    remote: RemoteVault,
}

impl VaultView for SocketVault {
    fn status(&self, _user: &str) -> Result<(bool, u32), String> {
        self.remote.status().map(|s| (s.locked, s.entries)).map_err(|e| e.to_string())
    }
}

impl SettingsView for SocketSettings {
    fn keys(&self) -> Vec<String> {
        let mut k: Vec<String> = self.remote.schema(&CallContext::local("", false)).map(|s| s.into_iter().map(|x| x.key).collect()).unwrap_or_default();
        k.sort();
        k
    }
    fn get(&self, key: &str) -> Result<String, String> {
        self.remote.get(&CallContext::local("", false), key).map(|v| match v {
            SettingValue::Bool(b) => b.to_string(),
            SettingValue::Int(i) => i.to_string(),
            SettingValue::Text(t) => t,
        }).map_err(|e| e.to_string())
    }
}

pub struct SocketCore {
    settings: SocketSettings,
    vault: SocketVault,
    flows: SocketFlows,
    mixer: NoMixer,
    statuses: NoStatuses,
    assistant: crate::facets::SocketAssistant,
    cameras: crate::facets::SocketCameras,
    stereo: crate::stereowire::SocketStereo,
    /// The file scope of the core, when the program was given one (it asks the core; without one every path is denied).
    file_scope: Option<std::sync::Arc<dyn iyakki_core_api::FileScope>>,
    /// The core's sound as remote objects, when the program was given them (without them the mixer is silent and the sound facets are the quiet defaults).
    sound: Option<SoundFacets>,
    /// What the apps say about themselves, from the core (without it every icon has only its own static line).
    app_statuses: Option<std::sync::Arc<dyn AppStatuses>>,
    /// The core's ticket of who to put back after the program restarted (F-SHELL-65), when the program was given it.
    resume: Option<std::sync::Arc<dyn iyakki_core_api::SessionResume>>,
    /// App data, desktop, screens, files, app actions and events, terminal (F-SDK-723), when the program was given them.
    ui: UiFacets,
}

/// The facets of the core that SDK apps and some pages use, as the program holds them (F-SDK-723). A facet that is `None` keeps the trait's quiet
/// default (nothing stored, every path denied, no session).
#[derive(Clone, Default)]
pub struct UiFacets {
    pub app_data: Option<std::sync::Arc<dyn iyakki_core_api::AppData>>,
    pub desktop: Option<std::sync::Arc<dyn iyakki_core_api::Desktop>>,
    pub monitors: Option<std::sync::Arc<dyn iyakki_core_api::Monitors>>,
    pub files: Option<std::sync::Arc<dyn iyakki_core_api::Files>>,
    pub home_files: Option<std::sync::Arc<dyn iyakki_core_api::HomeFiles>>,
    pub port_files: Option<std::sync::Arc<dyn iyakki_core_api::PortFiles>>,
    pub host_files: Option<std::sync::Arc<dyn iyakki_core_api::HostFilesCore>>,
    pub app_actions: Option<std::sync::Arc<dyn iyakki_core_api::appactions::AppActions>>,
    /// Opening an address an app shows (F-SDK-3904): asked through the core, a card per use.
    pub open_address: Option<std::sync::Arc<dyn iyakki_core_api::openaddr::OpenAddress>>,
    /// The post-quantum key exchange status and switch (F-PQ-03): asked through the core.
    pub pq_security: Option<std::sync::Arc<dyn iyakki_core_api::pqsec::PqSecurity>>,
    pub app_events: Option<std::sync::Arc<dyn iyakki_core_api::appevents::AppEvents>>,
    pub app_tools: Option<std::sync::Arc<dyn iyakki_core_api::apptools::AppTools>>,
    pub terminal: Option<std::sync::Arc<dyn iyakki_core_api::Terminal>>,
    pub host: Option<std::sync::Arc<dyn iyakki_core_api::HostFacts>>,
    pub cloud: Option<std::sync::Arc<dyn iyakki_core_api::CloudModes>>,
    pub braille: Option<std::sync::Arc<dyn iyakki_core_api::BrailleLink>>,
    pub media: Option<std::sync::Arc<dyn iyakki_core_api::Media>>,
    pub browser: Option<std::sync::Arc<dyn iyakki_core_api::BrowserSessions>>,
    /// The core's UI socket switch: read, never switched from here (D-SPLIT-FACET-UISOCKET).
    pub ui_socket: Option<std::sync::Arc<dyn iyakki_core_api::UiSocket>>,
    /// The core's start-up state of the services (the program mirrors it into its own registry).
    pub startup: Option<std::sync::Arc<dyn iyakki_core_api::StartupFacts>>,
}

/// The four facets of the core's sound, served by one object of the core.
#[derive(Clone)]
pub struct SoundFacets {
    pub mixer: std::sync::Arc<dyn Mixer>,
    pub sound: std::sync::Arc<dyn iyakki_core_api::SoundControl>,
    pub cues: std::sync::Arc<dyn iyakki_core_api::CuePlayer>,
    pub route: std::sync::Arc<dyn iyakki_core_api::AudioRoute>,
}

impl SocketCore {
    pub fn new(conn: Connection) -> SocketCore {
        let r = Remote::new(conn);
        let shared = r.connection();
        SocketCore { settings: SocketSettings { remote: r.settings() }, vault: SocketVault { remote: r.vault() }, flows: SocketFlows { remote: r.flows() }, mixer: NoMixer, statuses: NoStatuses, assistant: crate::facets::SocketAssistant::new(shared.clone()), cameras: crate::facets::SocketCameras::new(shared.clone()), stereo: crate::stereowire::SocketStereo::new(shared), file_scope: None, sound: None, app_statuses: None, resume: None, ui: UiFacets::default() }
    }

    /// Hand the handle the core's file scope (every question is asked of the core; the default denies every path).
    pub fn with_file_scope(mut self, f: std::sync::Arc<dyn iyakki_core_api::FileScope>) -> SocketCore {
        self.file_scope = Some(f);
        self
    }

    /// Hand the handle the core's sound (mixer, output selector, cue player, sound route): every question and every sound goes to the core.
    pub fn with_sound(mut self, f: SoundFacets) -> SocketCore {
        self.sound = Some(f);
        self
    }

    /// Hand the handle the core's app statuses (the icon lines, chips and Attention list; the waiting approvals).
    pub fn with_statuses(mut self, s: std::sync::Arc<dyn AppStatuses>) -> SocketCore {
        self.app_statuses = Some(s);
        self
    }

    /// Hand the handle the core's session ticket (who is signed in, which apps are open): the ticket is the core's, the handle only asks.
    pub fn with_resume(mut self, r: std::sync::Arc<dyn iyakki_core_api::SessionResume>) -> SocketCore {
        self.resume = Some(r);
        self
    }

    /// Hand the handle the facets the core serves for SDK apps (app data, desktop, screens, files, app actions and events, terminal).
    pub fn with_ui_facets(mut self, f: UiFacets) -> SocketCore {
        self.ui = f;
        self
    }

    /// The assistant of this connection with its push calls (`subscribe`, `wait_events`), which the `Core` trait's pull-only facet does not have.
    pub fn socket_assistant(&self) -> &crate::facets::SocketAssistant {
        &self.assistant
    }
}

impl Core for SocketCore {
    fn mixer(&self) -> &dyn Mixer {
        match &self.sound {
            Some(s) => s.mixer.as_ref(),
            None => &self.mixer,
        }
    }
    fn sound(&self) -> &dyn iyakki_core_api::SoundControl {
        match &self.sound {
            Some(s) => s.sound.as_ref(),
            None => &iyakki_core_api::soundctl::NoSound,
        }
    }
    fn cues(&self) -> &dyn iyakki_core_api::CuePlayer {
        match &self.sound {
            Some(s) => s.cues.as_ref(),
            None => &iyakki_core_api::soundctl::NoCues,
        }
    }
    fn audio_route(&self) -> std::sync::Arc<dyn iyakki_core_api::AudioRoute> {
        match &self.sound {
            Some(s) => s.route.clone(),
            None => std::sync::Arc::new(iyakki_core_api::audioroute::NoAudioRoute),
        }
    }
    fn app_status(&self) -> &dyn AppStatuses {
        match &self.app_statuses {
            Some(s) => s.as_ref(),
            None => &self.statuses,
        }
    }
    fn settings_view(&self) -> &dyn SettingsView {
        &self.settings
    }
    fn session_resume(&self) -> &dyn iyakki_core_api::SessionResume {
        match &self.resume {
            Some(r) => r.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn vault_view(&self) -> &dyn VaultView {
        &self.vault
    }
    fn app_data(&self) -> &dyn iyakki_core_api::AppData {
        match &self.ui.app_data {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn desktop(&self) -> &dyn iyakki_core_api::Desktop {
        match &self.ui.desktop {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn startup(&self) -> &dyn iyakki_core_api::StartupFacts {
        match &self.ui.startup {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoStartup,
        }
    }
    fn monitors(&self) -> &dyn iyakki_core_api::Monitors {
        match &self.ui.monitors {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoMonitors,
        }
    }
    fn files(&self) -> &dyn iyakki_core_api::Files {
        match &self.ui.files {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::files::NoFiles,
        }
    }
    fn home_files(&self) -> &dyn iyakki_core_api::HomeFiles {
        match &self.ui.home_files {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn host_files(&self) -> &dyn iyakki_core_api::HostFilesCore {
        match &self.ui.host_files {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoHostFiles,
        }
    }
    fn port_files(&self) -> &dyn iyakki_core_api::PortFiles {
        match &self.ui.port_files {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoPortFiles,
        }
    }
    fn pq_security(&self) -> &dyn iyakki_core_api::pqsec::PqSecurity {
        match &self.ui.pq_security {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::pqsec::NoPq,
        }
    }
    fn open_address(&self) -> &dyn iyakki_core_api::openaddr::OpenAddress {
        match &self.ui.open_address {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::openaddr::NoOpenAddress,
        }
    }
    fn app_actions(&self) -> &dyn iyakki_core_api::appactions::AppActions {
        match &self.ui.app_actions {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::appactions::NoAppActions,
        }
    }
    fn app_events(&self) -> &dyn iyakki_core_api::appevents::AppEvents {
        match &self.ui.app_events {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::appevents::NoAppEvents,
        }
    }
    fn app_tools(&self) -> &dyn iyakki_core_api::apptools::AppTools {
        match &self.ui.app_tools {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::apptools::NoAppTools,
        }
    }
    fn terminal(&self) -> &dyn iyakki_core_api::Terminal {
        match &self.ui.terminal {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::terminal::NoTerminal,
        }
    }
    fn host(&self) -> &dyn iyakki_core_api::HostFacts {
        match &self.ui.host {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoHostFacts,
        }
    }
    fn cloud(&self) -> &dyn iyakki_core_api::CloudModes {
        match &self.ui.cloud {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::DesktopOnly,
        }
    }
    fn braille(&self) -> &dyn iyakki_core_api::BrailleLink {
        match &self.ui.braille {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn ui_socket(&self) -> &dyn iyakki_core_api::UiSocket {
        match &self.ui.ui_socket {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoUiState,
        }
    }
    fn media(&self) -> &dyn iyakki_core_api::Media {
        match &self.ui.media {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::media::NoMedia,
        }
    }
    fn browser(&self) -> &dyn iyakki_core_api::BrowserSessions {
        match &self.ui.browser {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::browsersession::NoBrowser,
        }
    }
    /// The route over the roots a page names is never read here: the program has no sound roots of its own to make the core read, so the answer is
    /// the core's own route (`audio_route`, served), whatever roots the page passes (a made-up tree is a test seam of the fake core).
    fn audio_route_at(&self, _proc_root: &std::path::Path, _sys_root: &std::path::Path) -> std::sync::Arc<dyn iyakki_core_api::AudioRoute> {
        self.audio_route()
    }
    fn flows_view(&self) -> &dyn FlowsView {
        &self.flows
    }
    fn assistant(&self) -> &dyn iyakki_core_api::Assistant {
        &self.assistant
    }
    fn cameras(&self) -> &dyn iyakki_core_api::Cameras {
        &self.cameras
    }
    /// F-CAM-34: the stereo depth of the person's allowed camera views, over the same connection (`stereo.*`).
    fn stereo(&self) -> &dyn iyakki_core_api::Stereo {
        &self.stereo
    }
    fn file_scope(&self) -> &dyn iyakki_core_api::FileScope {
        match &self.file_scope {
            Some(f) => f.as_ref(),
            None => &iyakki_core_api::NoFileScope,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::soundctl::SoundState;
    use iyakki_core_fake::FakeCore;
    use std::sync::Arc;

    fn dead() -> Connection {
        Connection::new(Box::new(std::io::Cursor::new(Vec::new())), Box::new(std::io::sink()))
    }

    #[test]
    fn without_sound_objects_the_core_handle_is_silent_and_with_them_every_sound_facet_goes_to_them() {
        let silent = SocketCore::new(dead());
        assert_eq!(silent.mixer().stats(), None);
        assert!(silent.mixer().play_wav(SoundKind::Media, "x", &[1]).is_err());
        assert_eq!(silent.sound().state(), SoundState::default());
        assert_eq!(silent.audio_route().card_count(), 0);

        // the same handle given the sound of a core: each of the four facets is the one it was given
        let fake = Arc::new(FakeCore::new());
        fake.mixer_fake().set_sources(vec![("Radio".into(), 50)]);
        fake.sound_fake().set_state(SoundState { active: true, reason: "chosen".into(), ..Default::default() });
        fake.audio_route_fake().put("cards", " 0 [PCH ]: HDA-Intel\n");
        struct Facet(Arc<FakeCore>);
        impl Mixer for Facet {
            fn stats(&self) -> Option<MixerStats> {
                self.0.mixer().stats()
            }
            fn active_sources(&self) -> Vec<(String, u32)> {
                self.0.mixer().active_sources()
            }
            fn play_wav(&self, k: SoundKind, l: &str, w: &[u8]) -> Result<Box<dyn Any + Send>, String> {
                self.0.mixer().play_wav(k, l, w)
            }
        }
        struct Sound(Arc<FakeCore>);
        impl iyakki_core_api::SoundControl for Sound {
            fn state(&self) -> SoundState {
                self.0.sound().state()
            }
        }
        struct Cues(Arc<FakeCore>);
        impl iyakki_core_api::CuePlayer for Cues {
            fn out(&self) -> Arc<dyn iyakki_core_api::soundtypes::CueOut> {
                self.0.cues().out()
            }
            fn play(&self, c: iyakki_core_api::soundtypes::Cue, o: Arc<dyn iyakki_core_api::soundtypes::CueOut>) -> iyakki_core_api::soundtypes::CueHandle {
                self.0.cues().play(c, o)
            }
        }
        let with = SocketCore::new(dead()).with_sound(SoundFacets { mixer: Arc::new(Facet(fake.clone())), sound: Arc::new(Sound(fake.clone())), cues: Arc::new(Cues(fake.clone())), route: fake.audio_route() });
        assert_eq!(with.mixer().active_sources(), [("Radio".to_string(), 50)]);
        assert_eq!(with.sound().state().reason, "chosen");
        assert_eq!(with.audio_route().card_count(), 1);
        let h = with.cues().play(iyakki_core_api::soundtypes::Cue::Login, with.cues().out());
        assert_eq!(h.wait(std::time::Duration::from_secs(5)), Some(iyakki_core_api::soundtypes::Outcome::Played));
        assert_eq!(fake.cues_fake().played().len(), 1);
    }

    #[test]
    fn the_session_ticket_is_asked_of_the_facet_the_handle_was_given_and_without_one_nobody_is_put_back() {
        let quiet = SocketCore::new(dead());
        quiet.session_resume().remember("amy");
        assert_eq!((quiet.session_resume().who(), quiet.session_resume().allowed()), (None, false));

        struct Facet(Arc<FakeCore>);
        impl iyakki_core_api::SessionResume for Facet {
            fn allowed(&self) -> bool {
                self.0.session_resume().allowed()
            }
            fn switch_on(&self) -> bool {
                self.0.session_resume().switch_on()
            }
            fn set_switch(&self, on: bool) -> Result<(), String> {
                self.0.session_resume().set_switch(on)
            }
            fn remember(&self, user: &str) {
                self.0.session_resume().remember(user)
            }
            fn who(&self) -> Option<String> {
                self.0.session_resume().who()
            }
            fn forget(&self) {
                self.0.session_resume().forget()
            }
        }
        let fake = Arc::new(FakeCore::new());
        fake.resume_fake().dev.store(true, std::sync::atomic::Ordering::SeqCst);
        let with = SocketCore::new(dead()).with_resume(Arc::new(Facet(fake.clone())));
        with.session_resume().set_switch(true).unwrap();
        with.session_resume().remember("amy");
        assert_eq!(with.session_resume().who().as_deref(), Some("amy"));
        assert_eq!(fake.session_resume_who().as_deref(), Some("amy"), "the ticket is the facet's, not the handle's");
    }
}
