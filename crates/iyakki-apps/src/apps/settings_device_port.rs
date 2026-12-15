//! What the Settings pages of lane ST-D (display, sound, devices, appearance, accessibility) ask of the rest of the system
//! (docs/development/SETTINGS-EXTRACTION-PLAN.md, section 3; the app standard is APP-DEVELOPMENT-PROCEDURE.md section 10).
//!
//! `settings_port.rs` is frozen and holds the two shared traits (`PagePort`, `SettingsDataPort`). This file adds, for this lane only:
//!
//! - [`UserPort`]: who is signed in (the name that names the person's own files), on top of `PagePort`;
//! - one small trait per page that needs more (`AccessPort`, ...), each naming exactly the calls its page makes.
//!
//! The real implementation of every trait is `impl ... for AppCx` here, the one place of this lane that reads the session, the services,
//! the core and the agent. The fake is [`FakeDevicePort`] under `#[cfg(test)]`: in-memory answers and a record of what was asked, a private
//! data folder per test, a manual clock; nothing sleeps and nothing reaches the hardware.

#[cfg(test)]
use std::path::PathBuf;

use super::settings_port::{PagePort, SettingsDataPort};
#[cfg(test)]
use super::settings_port::SettingsWriteError;
use super::AppCx;

/// Who is looking: the name of the signed-in person (it names their own files in the data folder).
pub(crate) trait UserPort: PagePort {
    fn user(&self) -> String;
}

impl UserPort for AppCx {
    fn user(&self) -> String {
        self.session.user.clone()
    }
}













// ---- Sound ---------------------------------------------------------------------------------------------------------------------------

/// A piece of work for a job thread: it answers with the sentence to show, or why not.
pub(crate) type SoundJob = Box<dyn FnOnce() -> Result<String, String> + Send>;

/// What the Sound page asks: the sound settings (read and change), the voice settings (the microphone choice), the sound server, the
/// plays that take time (test sound, patterns, the hardware volume check, the microphone test), the Bluetooth route and the T2 microphone.
pub(crate) trait SoundPort: UserPort {
    fn sound_settings(&self) -> iyakki_shared::audioout::SoundSettings;
    /// The sound card's line while it is still starting (`None` when it is ready, or there is no watcher).
    fn refresh_starting(&self) -> Option<String>;
    /// Change the sound settings and save them (the closure runs once); the new settings, or why not.
    fn update_sound(&self, f: &mut dyn FnMut(&mut iyakki_shared::audioout::SoundSettings)) -> Result<iyakki_shared::audioout::SoundSettings, String>;
    fn voice_settings(&self) -> iyakki_shared::voice::VoiceSettings;
    /// Choose the microphone (empty: automatic).
    fn set_voice_mic(&self, id: &str) -> Result<(), String>;
    /// A sound server runs (it chooses the output itself in automatic mode).
    fn sound_server_running(&self) -> bool;
    /// The work of a test chime on `device` (`None`: the default device).
    fn test_sound_job(&self, device: Option<String>) -> SoundJob;
    /// The work of the stereo test or the channel walk.
    fn test_pattern_job(&self, walk: bool) -> SoundJob;
    /// The work of the two tones that tell whether a card's hardware volume works.
    fn hw_volume_check_job(&self, card: u32, device: u32, control: String) -> SoundJob;
    /// The Bluetooth sound route: sending, and the paired headphones and speakers.
    fn bluetooth_sound_view(&self) -> iyakki_agent_api::BtSoundView;
    fn bluetooth_sound_start(&self, address: &str) -> Result<String, String>;
    fn bluetooth_sound_stop(&self) -> Result<String, String>;
    /// The T2 sound chip's built-in microphone: absent, hidden, allowed.
    fn t2_mic(&self) -> iyakki_shared::voicedesk::T2Mic;
    fn set_t2_capture(&self, on: bool) -> Result<(), String>;
    /// The sound inputs the machine has.
    fn list_mics(&self) -> Vec<iyakki_shared::voicedesk::Mic>;
    /// The record command aimed at `mic`.
    fn record_cmd_for(&self, base: &str, mic: Option<&iyakki_shared::voicedesk::Mic>) -> String;
    /// The work of listening for three seconds with `cmd` and saying how loud it was (`label` names the input).
    fn mic_test_job(&self, label: String, cmd: String) -> SoundJob;
}












//@TRAITS

// ---- the fake --------------------------------------------------------------------------------------------------------------------------

/// The fake port of this lane: every trait above answers from a field, and what a page asked is recorded. The data folder is the test's own.
#[cfg(test)]
pub(crate) struct FakeDevicePort {
    pub admin: std::sync::atomic::AtomicBool,
    pub user_name: String,
    pub dir: PathBuf,
    pub audit_lines: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    pub clock: iyakki_testkit::ManualClock,
    // Accessibility
    pub voice: std::sync::atomic::AtomicBool,
    pub speak_error: std::sync::Mutex<Option<String>>,
    pub spoken: std::sync::Mutex<Vec<String>>,
    pub braille: std::sync::Mutex<String>,
    // Displays
    pub monitors: std::sync::Mutex<Vec<iyakki_core_api::MonitorInfo>>,
    pub monitor_error: std::sync::Mutex<Option<String>>,
    pub mem: std::sync::Mutex<crate::memgate::MemFacts>,
    // System sounds
    pub sysnd: std::sync::Mutex<iyakki_shared::syssounds::SystemSounds>,
    pub sysnd_refuses: std::sync::Mutex<Option<String>>,
    pub muted: std::sync::atomic::AtomicBool,
    pub previewed: std::sync::Arc<std::sync::Mutex<Vec<iyakki_core_api::soundtypes::Cue>>>,
    // Home layout
    pub manage_users: std::sync::atomic::AtomicBool,
    pub tiles: std::sync::Mutex<Vec<iyakki_shared::store_tilehub::TileEntry>>,
    // the settings file
    pub settings: std::sync::Mutex<iyakki_shared::settings::Settings>,
    pub busy: std::sync::atomic::AtomicBool,
    // Screen saver
    pub guest: std::sync::atomic::AtomicBool,
    // Appearance
    pub pinnable_apps: std::sync::Mutex<Vec<(String, String)>>,
    pub sdk_data: std::sync::Mutex<Option<String>>,
    pub ide_board: std::sync::Mutex<Option<String>>,
    // Sound
    pub sound: std::sync::Mutex<iyakki_shared::audioout::SoundSettings>,
    pub sound_refuses: std::sync::Mutex<Option<String>>,
    pub voice_cfg: std::sync::Mutex<iyakki_shared::voice::VoiceSettings>,
    pub server_running: std::sync::atomic::AtomicBool,
    pub bt_view: std::sync::Mutex<iyakki_agent_api::BtSoundView>,
    pub bt_calls: std::sync::Mutex<Vec<String>>,
    pub t2: std::sync::Mutex<iyakki_shared::voicedesk::T2Mic>,
    pub mics: std::sync::Mutex<Vec<iyakki_shared::voicedesk::Mic>>,
    /// What the jobs the page starts did, in order (they run in the test, never on a thread of their own).
    pub sound_jobs: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    /// The loudness peak the microphone test hears.
    pub mic_peak: std::sync::atomic::AtomicI32,
    // Keyboard
    pub apple: std::sync::Mutex<iyakki_shared::keyboard::AppleState>,
    pub panels: std::sync::Mutex<Vec<String>>,
    pub touch_level: std::sync::atomic::AtomicU8,
    pub sound_out: std::sync::atomic::AtomicBool,
    // USB-C
    pub usb_env: std::sync::Mutex<Option<std::sync::Arc<iyakki_shared::directlink::fake::FakeEnv>>>,
    // Developer mode
    pub dev: std::sync::Arc<FakeDevMode>,
    pub ui_socket: std::sync::atomic::AtomicBool,
    pub resume_switch: std::sync::atomic::AtomicBool,
    pub addresses: std::sync::Mutex<Vec<(String, String)>>,
    // Dev cluster
    pub cluster: std::sync::Arc<FakeCluster>,
    pub programs: std::sync::Mutex<Vec<String>>,
    /// Downloads are possible (the fake hands out a transport) and the plan the setup lookup finds.
    pub net_on: std::sync::atomic::AtomicBool,
    pub lookup: std::sync::Mutex<Option<iyakki_shared::k3sdev::Plan>>,
    pub vault_names: std::sync::Arc<FakeVault>,
    // Git
    pub git_store: std::sync::Arc<iyakki_shared::gitkeys::MemStore>,
    pub git_session: std::sync::Arc<iyakki_shared::gitkeys::Session>,
    pub git_http: std::sync::Arc<iyakki_git_model::gitconn::FakeGitHttp>,
    pub gitea_install: std::sync::Mutex<Result<String, String>>,
    pub hosts_blocked: std::sync::atomic::AtomicBool,
    //@FIELDS
}

#[cfg(test)]
impl FakeDevicePort {
    pub(crate) fn new(admin: bool, tag: &str) -> FakeDevicePort {
        FakeDevicePort {
            admin: admin.into(),
            user_name: "amy".into(),
            dir: super::tests::temp_dir(&format!("fdp-{tag}")),
            audit_lines: Default::default(),
            clock: iyakki_testkit::ManualClock::new(1_000_000),
            voice: true.into(),
            speak_error: Default::default(),
            spoken: Default::default(),
            braille: std::sync::Mutex::new("No braille display found.".into()),
            monitors: Default::default(),
            monitor_error: Default::default(),
            mem: Default::default(),
            sysnd: Default::default(),
            sysnd_refuses: Default::default(),
            muted: false.into(),
            previewed: Default::default(),
            manage_users: false.into(),
            tiles: Default::default(),
            settings: Default::default(),
            busy: false.into(),
            guest: false.into(),
            pinnable_apps: std::sync::Mutex::new(vec![("chat".into(), "CHAT".into()), ("browser".into(), "BROWSER".into()), ("radio".into(), "RADIO".into()), ("calendar".into(), "CALENDAR".into())]),
            sdk_data: Default::default(),
            ide_board: Default::default(),
            sound: Default::default(),
            sound_refuses: Default::default(),
            voice_cfg: Default::default(),
            server_running: false.into(),
            bt_view: Default::default(),
            bt_calls: Default::default(),
            t2: std::sync::Mutex::new(iyakki_shared::voicedesk::T2Mic::Absent),
            mics: Default::default(),
            sound_jobs: Default::default(),
            mic_peak: 2000.into(),
            apple: Default::default(),
            panels: Default::default(),
            touch_level: 1.into(),
            sound_out: true.into(),
            usb_env: Default::default(),
            dev: std::sync::Arc::new(FakeDevMode::default()),
            ui_socket: false.into(),
            resume_switch: false.into(),
            addresses: Default::default(),
            cluster: std::sync::Arc::new(FakeCluster::new(&std::env::temp_dir().join(format!("iyakki-fdp-cluster-{tag}-{}", std::process::id())))),
            programs: Default::default(),
            net_on: Default::default(),
            lookup: Default::default(),
            vault_names: Default::default(),
            git_store: Default::default(),
            git_session: Default::default(),
            git_http: Default::default(),
            gitea_install: std::sync::Mutex::new(Ok("Started the Quick install for Gitea.".into())),
            hosts_blocked: false.into(),
            //@INIT
        }
    }
    pub(crate) fn audited(&self) -> Vec<(String, String)> {
        self.audit_lines.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl PagePort for FakeDevicePort {
    fn is_admin(&self) -> bool {
        self.admin.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit_lines.lock().unwrap().push((action.to_string(), subject.to_string()));
    }
    fn data_dir(&self) -> PathBuf {
        self.dir.clone()
    }
    fn now_secs(&self) -> u64 {
        self.clock.now_secs()
    }
}

#[cfg(test)]
impl UserPort for FakeDevicePort {
    fn user(&self) -> String {
        self.user_name.clone()
    }
}


#[cfg(test)]
impl SettingsDataPort for FakeDevicePort {
    fn settings_get(&self) -> iyakki_shared::settings::Settings {
        self.settings.lock().unwrap().clone()
    }
    fn settings_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::Settings)) -> Result<(), SettingsWriteError> {
        if self.busy.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(SettingsWriteError::Busy);
        }
        let mut cur = self.settings.lock().unwrap();
        let mut next = cur.clone();
        f(&mut next);
        next.validate().map_err(|e| SettingsWriteError::Refused(e.to_string()))?;
        *cur = next;
        Ok(())
    }
}













//@FAKEIMPLS

// ---- the areas' parts (one file each; the old paths still work through these re-exports)
#[path = "settings_device_port/screen.rs"]
mod screen;
pub(crate) use screen::*;
#[path = "settings_device_port/sound_keys.rs"]
mod sound_keys;
pub(crate) use sound_keys::*;
#[path = "settings_device_port/look.rs"]
mod look;
pub(crate) use look::*;
#[path = "settings_device_port/developer.rs"]
mod developer;
pub(crate) use developer::*;
#[path = "settings_device_port/cluster.rs"]
mod cluster;
pub(crate) use cluster::*;
