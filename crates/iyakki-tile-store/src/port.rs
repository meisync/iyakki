//! What the STORE tile asks of the rest of the system (the app standard, docs/development/APP-DEVELOPMENT-PROCEDURE.md section 10).
//!
//! The port answers in plain types (the tile's own, the store model's and the policy's): the signed-in person, their rights, the audit line, the
//! data folder, the store engine, the quick-install mirror, the facts, the drivers and the few helpers the shell owns (the cluster switcher, the
//! coding agents' sign-in state). The real port is `apps/store_port.rs` in the shell (the only place that reads the session and calls the
//! services); the tests' fake hands the tile in-memory answers.

use std::path::Path;
use std::sync::Arc;

pub trait StorePort {
    /// The signed-in person.
    fn user(&self) -> String;
    /// The name of the person's role (for the lines that say why a change is refused).
    fn role_name(&self) -> String;
    /// The person manages the system settings (administrators).
    fn manage_settings(&self) -> bool;
    /// The person may restart the machine.
    fn can_power(&self) -> bool;
    /// A line in the audit log for the signed-in person.
    fn record(&self, action: &str, detail: &str);
    /// The person's policy (what the catalog, the lifecycle and the removal check).
    fn policy(&self) -> iyakki_sec::policy::Policy;
    /// The audit log, for a worker thread that records when it is done.
    fn recorder(&self) -> Arc<dyn crate::engine::AuditSink>;
    /// The data folder of this install.
    fn data_dir(&self) -> &Path;
    /// The person may read this path (the core's file scope).
    fn check_read(&self, path: &Path) -> Result<(), String>;

    /// The machine as the core reads it, for the Drivers chip.
    fn drivers_read(&self) -> Arc<dyn crate::drivers::DriversView>;
    /// The AI hardware profile of this machine (the Setup tab reads what the AI tools are shown, recommended or hidden by).
    fn ai_profile(&self) -> Arc<dyn crate::ai::AiProfilePort>;
    /// The hardware facts the Setup tab reads (graphics, camera, Mac firmware outcomes, voice pack helpers).
    fn setup_hw(&self) -> Arc<dyn crate::setup_hw::SetupHwPort>;
    /// The services and add-on side of the Setup tab (the managed k3s node, the add-on's build route, the firmware card).
    fn setup_svc(&self) -> Arc<dyn crate::setup_svc::SetupSvcPort>;
    /// The host facts the Setup tab reads (memory, product name, the sysfs root, the uptime) and whether cloud mode is on.
    fn machine_facts(&self) -> crate::shell::HostFacts;
    fn cloud_on(&self) -> bool;
    /// A speech engine is set in Settings, Voice (listening or reading).
    fn voice_engines_set(&self) -> bool;
    /// The Setup tab's background work (the package card read, the voice pack removal).
    fn shell_jobs(&self) -> Arc<dyn crate::shell::ShellJobs>;
    /// What the store screen reads from the rest of the system (the System update, the private store, the sticks, the update check,
    /// the pending licence).
    fn facts(&self) -> Arc<dyn crate::facts::StoreFacts>;
    /// The drivers' install side (the packs for a folder or a stick, the camera firmware).
    fn drivers_install(&self) -> Arc<dyn crate::facts::DriversInstall>;
    /// The shell's test switch (the tests run the screen at once, without threads).
    fn testing(&self) -> bool;
    /// The same services in mirror types (what the Setup page calls).
    fn qi(&self) -> Arc<dyn iyakki_tile_api::store_qi::QuickInstall>;
    /// Restart the machine (the Setup card "Reboot to finish").
    fn reboot_machine(&self);
    /// Whether all AI tools are shown, and the switch.
    fn show_all_ai(&self) -> bool;
    fn set_show_all_ai(&self, on: bool) -> Result<(), String>;

    /// The store engine of this person (the catalog, the installed list, the lifecycle, the publish flow).
    fn engine(&self) -> Arc<dyn crate::engine::StoreEngine>;
    /// The network reader the catalog fetches use (tests give an offline one).
    fn fetch(&self) -> Arc<dyn iyakki_store_model::store_catalog::Fetch>;
    /// The mode of the daily update check (Settings, Store).
    fn update_check_mode(&self) -> iyakki_store_model::store_updatecheck::Mode;

    /// The publisher keys the person trusts (key, label).
    fn trusted_keys(&self) -> Vec<(String, String)>;

    /// The cluster switcher of this person on this screen (event codes `base..base + 10 + rows`).
    fn cluster_host(&self, base: usize, workspace: &str) -> Box<dyn crate::switch::ClusterSwitchView>;
    /// The request the switcher's "Manage clusters..." makes (the shell opens Settings, Clusters).
    fn manage_request(&self) -> (String, String);
    /// Whether the coding agent is signed in (from the remembered status; no program runs).
    fn agent_login_state(&self, agent: &str, installed: bool) -> crate::shell::LoginState;
    /// The coding agent of a CLI id (the shell's sign-in table), `None` for a tool that is not one.
    fn agent_of_cli(&self, cli: &str) -> Option<&'static str>;
    /// Ask the shell to start (or end) the sign-in of this coding agent.
    fn login_request(&self, agent: &'static str, logout: bool);
}
