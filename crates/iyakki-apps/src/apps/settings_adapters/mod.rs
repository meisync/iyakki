//! The real ports of the Settings areas on the UI SDK (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 to 2.5): one file per area,
//! each implementing the area crate's port traits over the core's handles, the person's own files and the process-wide hubs the old pages already use
//! (`display::outputs::hub`, `touchmap`, the theme and size files), so the SDK panels can run in the shell as the `settings` app.
//!
//! Rules kept here: no adapter names the shell context (`Env` is cut once from it in `env.rs`, the one file that does); every change goes through the
//! same function the old page called (so the policy, the settings store and the audit log are the old page's own); a call the old pages made through
//! a part that has not moved (the shared devices pane) is made through an own instance of that part; what an adapter cannot do truthfully it
//! refuses with a sentence that names the classic Settings, it never answers with a made-up success.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use iyakki_agent_api::{AuditApi, SettingsRef};
use iyakki_core_api::{Core, Os};

use crate::apps::settings::network_port::NetworkSettingsPort;
use crate::apps::settings::account_port as ap;
use crate::apps::settings_device_port as dp;
use crate::apps::settings::system_port as sp;

pub(crate) mod account;
pub(crate) mod agents;
pub(crate) mod bluetooth;
pub(crate) mod browser;
pub(crate) mod cluster;
pub(crate) mod data;
pub(crate) mod developer;
pub(crate) mod devices;
mod env;
pub(crate) mod firewall_shares;
pub(crate) mod jobs;
pub(crate) mod look;
pub(crate) mod models;
pub(crate) mod netservices;
pub(crate) mod network;
pub(crate) mod overview;
pub(crate) mod people;
pub(crate) mod screen;
pub(crate) mod sound_keys;
pub(crate) mod system;
pub(crate) mod voice;

/// What every adapter knows about the person and the machine, cut once from the shell context when the host is made.
#[derive(Clone)]
pub(crate) struct Env {
    pub(crate) user: String,
    /// The person's policy lets them manage the machine's settings.
    pub(crate) admin: bool,
    pub(crate) guest: bool,
    pub(crate) dir: PathBuf,
    pub(crate) audit_log: Arc<dyn AuditApi>,
    pub(crate) core: Arc<dyn Core>,
    pub(crate) os: Arc<dyn Os>,
    pub(crate) settings: SettingsRef,
    /// The old pages' port objects over the same shell context: what the SDK panels' adapters call, so a change goes through the very function the classic
    /// page used. A test hands the old fake (`FakeDevicePort`) here instead.
    pub(crate) dev: Rc<dyn dp::DeveloperPort>,
    pub(crate) git: Rc<dyn dp::GitPort>,
    pub(crate) usbc: Rc<dyn dp::UsbcPort>,
    pub(crate) sound: Rc<dyn dp::SoundPort>,
    pub(crate) syssounds: Rc<dyn dp::SystemSoundsPort>,
    pub(crate) kbd: Rc<dyn dp::KeyboardPort>,
    pub(crate) access: Rc<dyn dp::AccessPort>,
    #[cfg_attr(not(test), allow(dead_code))] // read by the adapter tests; the Displays panel takes the same handle through `screen::ports`
    pub(crate) displays: Rc<dyn dp::DisplaysPort>,
    pub(crate) appearance: Rc<dyn dp::AppearancePort>,
    /// The one Devices pane the Display and Sound areas read the machine through (F-SDK-642).
    pub(crate) devices: devices::SharedDevices,
    pub(crate) layout: Rc<dyn dp::HomeLayoutPort>,
    pub(crate) net: Rc<dyn NetworkSettingsPort>,
    /// What the second batch of areas (data, account, netservices, cluster) call, cut once like the rest: the person's policy and account store, the
    /// vault, the store facets, the services handle and the machine's host (to restart it). Plain handles; no adapter reads the shell context.
    pub(crate) policy: iyakki_sec::policy::Policy,
    pub(crate) session: crate::accounts::Session,
    pub(crate) users: crate::accounts::UsersRef,
    pub(crate) svc: Arc<dyn iyakki_agent_api::ServicesHandle>,
    pub(crate) host: Arc<dyn iyakki_core_api::HostApi>,
    pub(crate) vault: Arc<dyn iyakki_agent_api::VaultRead>,
    pub(crate) store_api: Arc<dyn iyakki_agent_api::StoreFacets>,
    /// The old page ports of those areas.
    pub(crate) backup: Rc<dyn ap::BackupPort>,
    pub(crate) storage: Rc<dyn sp::StoragePort>,
    pub(crate) updates: Rc<dyn sp::UpdatesPort>,
    pub(crate) account: Rc<dyn ap::AccountPort>,
    pub(crate) vault_p: Rc<dyn ap::VaultPort>,
    pub(crate) providers: Rc<dyn ap::SecretProvidersPort>,
    pub(crate) enchome: Rc<dyn ap::EncHomePort>,
    pub(crate) cluster: Rc<dyn dp::DevClusterPort>,
    /// The old page ports of the agents and browser areas (the Agents, Assistant, Apps access and Browser pages).
    pub(crate) agents: Rc<dyn crate::apps::settings::apps_port::AgentsPort>,
    pub(crate) assistant: Rc<dyn crate::apps::settings::apps_port::AssistantPort>,
    pub(crate) appaccess: Rc<dyn crate::apps::settings::apps_port::AppAccessPort>,
    pub(crate) browser: Rc<dyn crate::apps::settings::browser_port::BrowserSettingsPort>,
    /// The old page ports of the `system` and `people` areas (time, power, This computer, startup, the crash log, cloud mode, the inbox levels and the
    /// Matrix connector), as one handle: the shell context, or in a test the old fake `FakeSys`.
    pub(crate) sys: Rc<dyn system::SysPorts>,
    /// The old Overview page's port: what needs attention (the model choice, the update state, where the data is kept) and whether DOCTOR may be opened.
    pub(crate) overview: Rc<dyn sp::OverviewPort>,
    /// The old page ports of the Apps and AI areas (models, voice): the Models pages' services, settings and vault, the Documents page's knowledge base and
    /// the Voice page's speech services. A test hands the old fake (`FakeB`) here instead.
    pub(crate) models: Rc<dyn crate::apps::settings::apps_port::ModelsPort>,
    pub(crate) rag: Rc<dyn crate::apps::settings::apps_port::RagPort>,
    pub(crate) voice: Rc<dyn crate::apps::settings::apps_port::VoicePort>,
}

impl Env {
    /// One line in the audit log for the signed-in person.
    pub(crate) fn audit(&self, action: &str, detail: &str) {
        self.audit_log.record(&self.user, action, detail);
    }

    /// A copy of the machine's settings now (the defaults when they cannot be read).
    pub(crate) fn settings_get(&self) -> iyakki_shared::settings::Settings {
        self.settings.lock().map(|s| s.get().clone()).unwrap_or_default()
    }

    /// Change the machine's settings with `f`; the sentence of the refusal when it did not go through.
    pub(crate) fn settings_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::Settings)) -> Result<(), String> {
        match self.settings.lock().map(|mut s| s.update(|s| f(s))) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err("The settings are busy; try again.".to_string()),
        }
    }

    /// The refusal for a change only an administrator may make.
    pub(crate) fn need_admin(&self) -> Result<(), String> {
        if self.admin {
            Ok(())
        } else {
            Err("Only administrators change this.".to_string())
        }
    }
}

/// Give the panels' Browse buttons the person's files (F-SDK-486, 501, 503, 582): a chooser over the core's files facet, bound to the person; what it
/// returns is the full path of the home folder plus the path in it, which is what the typed path fields hold. F-SDK-9965: the panels hold a chooser port (lists and makes a folder on a card),
/// not the whole home port. Called when the Settings host is made.
pub(crate) fn offer_file_chooser(env: &Env) {
    let (core, user) = (env.core.clone(), env.user.clone());
    let home = core.file_scope().home_root(&user, &env.dir).to_string_lossy().into_owned();
    iyakki_settings_panel::pick::set_files_source(Some(Rc::new(move || {
        Some(iyakki_settings_panel::pick::FilesSource { port: Box::new(crate::apps::pick_port::ChooserFiles::new(core.clone(), &user)), home: home.clone() })
    })));
}

/// The sentence every adapter gives for what only the classic Settings does.
pub(crate) const CLASSIC: &str = "That is done in the classic Settings.";

/// The registry of the Settings host with the real panels of the areas that have real ports; every other area keeps its declared pages and no panel,
/// so the host offers the classic Settings for them and never shows an area's in-memory fake data.
pub(crate) fn real_registry(env: &Env) -> iyakki_app_settings::Registry {
    let (dev, git, usbc) = developer::ports(env);
    let (fw, shares) = firewall_shares::ports(env);
    let (backup, storage, install, updates, wizard, kept) = data::ports(env);
    let (acct, vault, vault_state, providers, enc, gdrive, gdrive_keys) = account::ports(env);
    let (tunnels, vpn, domains, remote) = netservices::ports(env);
    let (net, link, share, bt) = network::ports(env);
    let (devcluster, fleet) = cluster::ports(env);
    let (agents, assistant, hostaccess, appaccess, appevents) = agents::ports(env);
    let browser = browser::ports(env);
    let (time, battery, power, computer, startup, crash, memory, radio) = system::ports(env);
    let (cloud, roles, notifs, matrix, announce) = people::ports(env);
    let (models, voice) = (models::ports(env), voice::ports(env));
    iyakki_app_settings::Registry::new()
        .keep_panels_of(&[
            iyakki_app_settings_screen::AREA,
            iyakki_app_settings_look::AREA,
            iyakki_app_settings_sound_keys::AREA,
            iyakki_app_settings_developer::AREA,
            iyakki_app_settings_firewall_shares::AREA,
            iyakki_app_settings_data::AREA,
            iyakki_app_settings_account::AREA,
            iyakki_app_settings_network::AREA,
            iyakki_app_settings_netservices::AREA,
            iyakki_app_settings_cluster::AREA,
            iyakki_app_settings_agents::AREA,
            iyakki_app_settings_browser::AREA,
            iyakki_app_settings_system::AREA,
            iyakki_app_settings_people::AREA,
            iyakki_app_settings_models::AREA,
            iyakki_app_settings_voice::AREA,
        ])
        .with_panels(iyakki_app_settings_screen::AREA, iyakki_app_settings_screen::panels_with(screen::ports(env)))
        .with_panels(iyakki_app_settings_look::AREA, iyakki_app_settings_look::panels_with(look::ports(env)))
        .with_panels(iyakki_app_settings_sound_keys::AREA, iyakki_app_settings_sound_keys::panels_with(sound_keys::ports(env)))
        .with_panels(iyakki_app_settings_developer::AREA, iyakki_app_settings_developer::panels_with(dev, git, usbc, developer::handsoff_port(env)))
        .with_panels(iyakki_app_settings_firewall_shares::AREA, iyakki_app_settings_firewall_shares::panels_with(fw, shares))
        .with_panels(iyakki_app_settings_data::AREA, iyakki_app_settings_data::panels_with(backup, storage, install, updates, wizard, kept))
        .with_panels(iyakki_app_settings_account::AREA, iyakki_app_settings_account::panels_with(acct, vault, vault_state, gdrive, gdrive_keys, providers, enc))
        .with_panels(iyakki_app_settings_network::AREA, iyakki_app_settings_network::panels_with_popup_phone(net, link, share, bt, Box::new(crate::apps::phone_port::CorePhonePort::new(env.core.clone()))))
        .with_panels(iyakki_app_settings_netservices::AREA, iyakki_app_settings_netservices::panels_with(tunnels, vpn, domains, remote))
        .with_panels(iyakki_app_settings_cluster::AREA, {
            // F-SDK-9200: the registry page (P and C links) is listed after the dev cluster and the fleet, over the real registry port
            let mut v = iyakki_app_settings_cluster::panels_with(devcluster, fleet);
            v.push(iyakki_app_settings_cluster::registry_panel(cluster::registry_port(env)));
            // F-SDK-3701: the Platform services page (list, details, start and stop; the deploy wizard stays on the old screen) over the core's platform facet
            v.push(iyakki_app_settings_cluster::platform_panel(cluster::platform_port(env)));
            v
        })
        .with_panels(iyakki_app_settings_agents::AREA, {
            let mut v = iyakki_app_settings_agents::panels_with(agents, assistant, hostaccess, appaccess, appevents);
            // D-CAM-CONSENT-ALL-1212: the Camera privacy page (the kept camera yes answers, a Revoke button on each row), after the five pages
            v.push(iyakki_app_settings_agents::camera_privacy_panel(agents::camera_privacy_port(env)));
            // D-CAM-WEBRTC-1216: the Cameras page (the camera for the Browser's calls, share as live stream), after Camera privacy
            v.push(iyakki_app_settings_agents::camera_webrtc_panel(agents::camera_webrtc_port(env)));
            v
        })
        .with_panels(iyakki_app_settings_browser::AREA, iyakki_app_settings_browser::panels_with(browser))
        .with_panels(iyakki_app_settings_system::AREA, {
            let mut v = iyakki_app_settings_system::panels_with(time, battery, power, computer, startup, crash, memory, radio, overview::port(env), Box::new(system::RealCheckups::new(env)), Box::new(system::RealHostName::new(env)));
            // F-PQ-03: the Security page, after the area's own pages, over the core's post-quantum facet
            v.push(iyakki_app_settings_system::security_panel(Box::new(system::RealSecurity::new(env))));
            v
        })
        .with_panels(iyakki_app_settings_people::AREA, iyakki_app_settings_people::panels_with(cloud, roles, notifs, matrix, announce))
        .with_panels(iyakki_app_settings_models::AREA, iyakki_app_settings_models::panels_with(models))
        .with_panels(iyakki_app_settings_voice::AREA, iyakki_app_settings_voice::panels_with(voice))
}

#[cfg(test)]
mod served_sound_tests;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_agents;
#[cfg(test)]
mod gitconn_tests;
#[cfg(test)]
mod tests_handsoff;
#[cfg(test)]
mod tests_u2;
#[cfg(test)]
mod tests_batch2;
#[cfg(test)]
mod system_people_tests;
#[cfg(test)]
mod tests_batch3;
#[cfg(test)]
mod tests_q2;
// Test 70 lane s70-0 (2026-12-16): real files and a real core behind the ports
#[cfg(test)]
#[path = "s70_0_tests.rs"] // named *_tests.rs so the UI ratchets read it as test code; the module path stays tests_s70_0
mod tests_s70_0;
// F-SDK-9200: the real registry port
#[cfg(test)]
mod tests_registry;
// F-SDK-3701: the real Platform services port
#[cfg(test)]
mod tests_platform;
