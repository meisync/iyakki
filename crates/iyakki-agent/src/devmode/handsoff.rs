//! Hands-off settings of a workspace (F-IDE-39, docs/development/HANDS-OFF-PLAN.md, slice 2).
//!
//! WHAT: per workspace, a person (an administrator) chooses beforehand which secrets by NAME the agent of that workspace may use without a card and which
//! cluster namespace is the workspace's own (teardown and delete are answered only there). [`scope_for_run`] turns that into the
//! [`HandsOffScope`] the external-agent bridge reads (`Gate::hands_off`); the run's timeline says what it covers ([`cover_note`]).
//!
//! WHY HERE, NOT IN THE WORKSPACE: the agent can write files inside its workspace (`.iyakki/project.json` included), so a list kept there could be widened by the
//! agent itself. The list lives in the device's developer-mode folder (`handsoff-workspaces.json`, mode 0600), keyed by the workspace's folder, outside
//! anything the agent may write. (The plan said "stored with the workspace settings"; this is the stricter reading.)
//!
//! WHEN: only on a trusted dev computer (`trusted_computer`, the whole-switch level; "patches without asking" is not enough). No scope when the switch is gone;
//! the choice stays on disk, unused, and works again when the switch comes back. Off by default. Setting needs an administrator.
//!
//! Never stored: secret values (names only). Every change is audited by name by the chat tools ([`super::handsofftools`]).
//!
//! TO REMOVE: delete this module and `handsofftools`, drop `RunRequest::hands_off` (the bridge then runs Hands-off as Auto, which is what slice 1 did).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iyakki_sec::policy::Policy;
use iyakki_shared::toolpolicy::HandsOffScope;
use serde::{Deserialize, Serialize};

use super::trusted::TrustLevel;
use super::DevMode;

/// The file in the developer-mode folder.
pub const FILE: &str = "handsoff-workspaces.json";
/// The chat tools (served by the restart tools wrapper, like the trusted-computer tools).
pub const STATUS: &str = "handsoff_status";
pub const SET: &str = "handsoff_set";

pub const SPEC: iyakki_schema::Spec = iyakki_schema::Spec { name: "hands-off workspaces", current: 1, migrations: &[iyakki_schema::Migration { to: 1, what: "stamp the first layout", run: |_| {} }] };

/// The most secret names one workspace may set aside, and the longest name.
pub const MAX_SECRETS: usize = 32;
pub const MAX_NAME: usize = 64;

/// What one workspace has set aside.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Settings {
    pub on: bool,
    /// Secret NAMES (never values) the agent may use without a card.
    #[serde(default)]
    pub secrets: Vec<String>,
    /// The workspace's own cluster namespace.
    #[serde(default)]
    pub namespace: String,
    pub by: String,
    pub since: i64,
}

/// A change asked for: off (nothing else may come with it) or on with the secrets and, optionally, a namespace (default `<folder>-dev`).
pub struct SetRequest {
    pub on: bool,
    pub secrets: Vec<String>,
    pub namespace: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct File {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    workspaces: BTreeMap<String, Settings>,
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}

/// The store of the device (one file); open it with the developer-mode folder.
pub struct HandsOffStore {
    path: PathBuf,
}

/// The key of a workspace: its real folder when it exists, else the path as given.
fn key_of(w: &Path) -> String {
    std::fs::canonicalize(w).unwrap_or_else(|_| w.to_path_buf()).to_string_lossy().into_owned()
}

/// The folder's own name, for audit lines and the default namespace (never the whole path: no home folders in logs).
pub fn short_name(w: &Path) -> String {
    w.file_name().and_then(|n| n.to_str()).unwrap_or("workspace").to_string()
}

/// Whether this computer is a trusted dev computer in the whole sense (the "Patches without asking" level does not count).
pub fn trusted_here(dm: &DevMode) -> bool {
    dm.trusted_list().iter().any(|t| t.level == TrustLevel::Everything)
}

/// `<folder>-dev` as a namespace name: lower case letters, digits and single dashes.
pub fn default_namespace(w: &Path) -> String {
    let mut s = String::new();
    for c in short_name(w).to_lowercase().chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if !(c == '-' && (s.is_empty() || s.ends_with('-'))) {
            s.push(c);
        }
    }
    format!("{}-dev", s.trim_end_matches('-'))
}

/// A namespace Hands-off may be told about: a DNS label that is a developer namespace (`<name>-dev` or `dev-<computer>`) and not a protected one.
pub fn valid_namespace(ns: &str) -> Result<(), String> {
    let ok_chars = ns.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let edges = !ns.starts_with('-') && !ns.ends_with('-');
    if ns.is_empty() || ns.len() > 63 || !ok_chars || !edges {
        return Err(format!("{ns:?} is not a namespace name (lower case letters, digits and dashes, at most 63)"));
    }
    if ns == "default" || ns.starts_with("kube-") || ns.starts_with("iyakki") {
        return Err(format!("{ns} is a protected namespace: Hands-off never answers cards there"));
    }
    if !(ns.ends_with("-dev") || ns.starts_with("dev-")) {
        return Err(format!("{ns} is not a developer namespace: it must be <name>-dev or dev-<computer>"));
    }
    Ok(())
}

fn valid_secret(n: &str) -> Result<(), String> {
    if n.is_empty() || n.len() > MAX_NAME || !n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return Err(format!("{n:?} is not a secret name (letters, digits, . _ -, at most {MAX_NAME})"));
    }
    Ok(())
}

impl HandsOffStore {
    /// `dir` is the developer-mode folder ([`DevMode::dir`]).
    pub fn open(dir: &Path) -> HandsOffStore {
        HandsOffStore { path: dir.join(FILE) }
    }

    fn load(&self) -> File {
        iyakki_schema::load_typed::<File>(&SPEC, &self.path, iyakki_schema::now_secs()).1
    }

    /// What the workspace has set aside (`None`: nothing, so off).
    pub fn get(&self, workspace: &Path) -> Option<Settings> {
        self.load().workspaces.get(&key_of(workspace)).cloned()
    }

    /// Change the settings of a workspace. Refused unless the person is an administrator, the folder is an existing absolute folder, and (to switch ON or change)
    /// this computer is a trusted dev computer. Off needs no switch: taking authority away is always allowed. Off forgets the secrets.
    pub fn set(&self, dm: &DevMode, policy: &Policy, user: &str, workspace: &Path, req: &SetRequest, now: i64) -> Result<Settings, String> {
        let (key, entry) = self.validate(dm, policy, user, workspace, req, now)?;
        let mut file = self.load();
        file.schema = SPEC.current;
        file.workspaces.insert(key, entry.clone());
        iyakki_schema::save_typed(&SPEC, &self.path, &file, 0o600)?;
        Ok(entry)
    }

    /// Every check of [`HandsOffStore::set`] and what it would write, but writes nothing (F-IDE-73: the screen asks the question with the
    /// words of the real answer, and `set` calls this too, so the two can never disagree). Returns the workspace key and the entry.
    pub fn validate(&self, dm: &DevMode, policy: &Policy, user: &str, workspace: &Path, req: &SetRequest, now: i64) -> Result<(String, Settings), String> {
        if !policy.manage_settings {
            return Err("Only an administrator may change what Hands-off answers for a workspace.".into());
        }
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err("Name the workspace by its whole folder path; it must exist.".into());
        }
        let key = key_of(workspace);
        let file = self.load();
        let entry = if req.on {
            if !trusted_here(dm) {
                return Err("Hands-off needs this computer to be a trusted dev computer (Settings, Developer mode, or the trusted_computer tool); it is not.".into());
            }
            if req.secrets.len() > MAX_SECRETS {
                return Err(format!("At most {MAX_SECRETS} secrets may be set aside for one workspace."));
            }
            let mut secrets: Vec<String> = Vec::new();
            for s in &req.secrets {
                valid_secret(s)?;
                if !secrets.contains(s) {
                    secrets.push(s.clone());
                }
            }
            let namespace = match &req.namespace {
                Some(n) => n.clone(),
                None => default_namespace(workspace),
            };
            valid_namespace(&namespace)?;
            Settings { on: true, secrets, namespace, by: user.to_string(), since: now }
        } else {
            if !req.secrets.is_empty() || req.namespace.is_some() {
                return Err("Switching Hands-off off takes no secrets or namespace: say only that it is off.".into());
            }
            let old = file.workspaces.get(&key).cloned().unwrap_or_default();
            Settings { on: false, secrets: Vec::new(), namespace: old.namespace, by: user.to_string(), since: now }
        };
        Ok((key, entry))
    }
}

/// F-IDE-73: the real [`iyakki_ui_sdk::handsoff::HandsOffPort`] over the core's [`HandsOffStore`], for one workspace and one signed-in person.
///
/// WHAT: `state` reads the store, the trusted-computer switch and the person's role; `propose` runs every check of the store without writing
/// and returns the question (the same words as the chat tool `handsoff_set`'s card); `decide` writes only after a yes, through
/// [`HandsOffStore::set`] (which checks everything again), and audits by name (`devmode.handsoff.set` / `.off`, the folder's own name and the
/// secret NAMES, never a value or a whole path). Secret names must come from the vault's own list. Only one question waits at a time.
///
/// WHY a struct of its own and not the chat tool: the screen and the chat must reach the same hard rules; the rules stay in the store.
///
/// TO REMOVE: delete this struct, `handsoff_port_tests.rs` and the `mod` line; the chat tools and the store do not depend on it.
pub struct RealHandsOff {
    dm: std::sync::Arc<DevMode>,
    policy: Policy,
    user: String,
    workspace: PathBuf,
    vault_names: Vec<String>,
    audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>,
    waiting: Option<(String, SetRequest)>,
    n: u32,
}

impl RealHandsOff {
    pub fn new(dm: std::sync::Arc<DevMode>, policy: Policy, user: String, workspace: PathBuf, vault_names: Vec<String>, audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>) -> RealHandsOff {
        RealHandsOff { dm, policy, user, workspace, vault_names, audit, waiting: None, n: 0 }
    }
}

impl RealHandsOff {
    /// The person's policy as it is now (the facet that holds a question between two calls gives the current one before the answer is applied).
    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
    }
}

impl iyakki_ui_sdk::handsoff::HandsOffPort for RealHandsOff {
    fn state(&mut self) -> Result<iyakki_ui_sdk::handsoff::HandsOffState, iyakki_ui_sdk::handsoff::HandsOffError> {
        let s = HandsOffStore::open(self.dm.dir()).get(&self.workspace).unwrap_or_default();
        Ok(iyakki_ui_sdk::handsoff::HandsOffState {
            on: s.on,
            secrets: s.secrets,
            namespace: s.namespace,
            default_namespace: default_namespace(&self.workspace),
            trusted: trusted_here(&self.dm),
            admin: self.policy.manage_settings,
            vault_names: self.vault_names.clone(),
        })
    }

    fn propose(&mut self, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<iyakki_ui_sdk::handsoff::HandsOffAsk, iyakki_ui_sdk::handsoff::HandsOffError> {
        use iyakki_ui_sdk::handsoff::{HandsOffAsk, HandsOffError};
        let req = SetRequest { on, secrets: secrets.to_vec(), namespace: namespace.map(str::to_string) };
        // a name the vault does not list is refused before anything else: the screen picks from the list, so this is a stale or forged name
        if on {
            if let Some(bad) = secrets.iter().find(|s| !self.vault_names.contains(s)) {
                return Err(HandsOffError::Refused(format!("{bad} is not a secret in the vault: pick names from the list")));
            }
        }
        let store = HandsOffStore::open(self.dm.dir());
        let (_, entry) = store.validate(&self.dm, &self.policy, &self.user, &self.workspace, &req, self.dm.now()).map_err(HandsOffError::Refused)?;
        self.n += 1;
        let call = format!("h{}", self.n);
        let short = short_name(&self.workspace);
        let summary = if on {
            let names = if entry.secrets.is_empty() { "no secrets".to_string() } else { entry.secrets.join(", ") };
            format!("Let the agent of {short} use {names} without asking, and answer teardown and delete cards in namespace {}", entry.namespace)
        } else {
            format!("Switch Hands-off off for {short}")
        };
        self.waiting = Some((call.clone(), req));
        Ok(HandsOffAsk { call, summary })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, iyakki_ui_sdk::handsoff::HandsOffError> {
        use iyakki_ui_sdk::handsoff::HandsOffError;
        let Some((id, req)) = self.waiting.take() else { return Err(HandsOffError::Refused("there is no such question waiting".into())) };
        if id != call {
            self.waiting = Some((id, req));
            return Err(HandsOffError::Refused("there is no such question waiting".into()));
        }
        if !approve {
            return Ok("Not changed: you said no.".into());
        }
        let s = HandsOffStore::open(self.dm.dir()).set(&self.dm, &self.policy, &self.user, &self.workspace, &req, self.dm.now()).map_err(HandsOffError::Refused)?;
        let short = short_name(&self.workspace);
        if req.on {
            (self.audit)("devmode.handsoff.set", &format!("{short} (screen) secrets: {}; namespace {}", if s.secrets.is_empty() { "none".into() } else { s.secrets.join(", ") }, s.namespace));
            Ok("Hands-off is on for this workspace.".into())
        } else {
            (self.audit)("devmode.handsoff.off", &format!("{short} (screen)"));
            Ok("Hands-off is off for this workspace.".into())
        }
    }
}

/// The scope a run of `workspace` hands to the bridge: set, on, and this computer a trusted dev computer; else `None` (Hands-off then acts as Auto and
/// every card the policy asks still asks). Secret NAMES and the namespace only.
pub fn scope_for_run(dm: &DevMode, workspace: &Path) -> Option<HandsOffScope> {
    if !trusted_here(dm) {
        return None;
    }
    let s = HandsOffStore::open(dm.dir()).get(workspace)?;
    if !s.on {
        return None;
    }
    Some(HandsOffScope { secrets: s.secrets, namespace: s.namespace })
}

/// The line on the run's timeline saying what Hands-off covers (names only; no values exist here).
pub fn cover_note(scope: &HandsOffScope) -> String {
    let secrets = if scope.secrets.is_empty() { "no secrets".to_string() } else { format!("the secrets {}", scope.secrets.join(", ")) };
    let ns = if scope.namespace.is_empty() { "no namespace".to_string() } else { format!("teardown and delete in the namespace {}", scope.namespace) };
    format!("Hands-off is on for this workspace: it answers without a card {secrets}, {ns}, and rm, rmdir, mv and chmod on paths inside this workspace; everything else still asks.")
}

/// The second line of the timeline: what the person ticked on the Hands-off page, in plain words (names only).
pub fn boxes_note(b: &iyakki_shared::toolpolicy::HandsOffBoxes) -> String {
    let mut g: Vec<String> = Vec::new();
    if b.toolbox {
        g.push("NodeJS, Python and shell commands inside the workspace's toolbox container".into());
    }
    if !b.ssh_hosts.is_empty() {
        g.push(format!("ssh, scp and sftp to {}", b.ssh_hosts.join(", ")));
    }
    if !b.git_remotes.is_empty() {
        g.push(format!("git push to {}", b.git_remotes.join(", ")));
    }
    if b.destructive {
        g.push("rm, mv and chmod on paths inside the workspace folder".into());
    }
    if g.is_empty() {
        "Hands-off is on: nothing else is ticked, so every other card still asks. Licences, trust switches, passwords, users, vault unlock and disks always ask.".into()
    } else {
        format!("Hands-off is on, and ticked for this workspace: {}. Every command is audited. Licences, trust switches, passwords, users, vault unlock and disks always ask.", g.join("; "))
    }
}
