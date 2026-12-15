//! A workspace mapped to its toolbox container (D-TOOLBOX-MAP-1, docs/development/TOOLBOX.md).
//!
//! WHAT: per workspace, an administrator may map the AI IDE agent's shell, NodeJS and Python commands to the workspace's own toolbox container
//! (namespace `<folder>-dev`; only the workspace folder is carried in, the patch comes back through the path-checked route of `dist/buildhost/toolbox.py`).
//! A line that runs INSIDE that container through the tool [`RUN`] and passes `toolpolicy::toolbox_answers` needs no card; every other tool and every
//! host-side `run_command` rule is as before. The setting is [`mapped_for_run`]: an explicit choice, else on exactly when Hands-off is on for the workspace.
//!
//! WHY the file is in the developer-mode folder: the agent writes inside its workspace, so a switch kept there could be flipped by the agent itself.
//!
//! Audit: `devmode.toolbox.map` / `.unmap` for the switch, `devmode.toolbox.run` for every command (folder name, line, exit code), card or no card.
//!
//! The runner (what really reaches the container) is a trait: this crate holds the rules, the policy and the audit; the real runner is not wired yet
//! (row F-SDK-8001a: which side runs the toolbox is the owner's design decision), so [`NoRunner`] says so in words.
//!
//! TO REMOVE: delete this module, its tests, the lines in `restarttools.rs`, `Gate::toolbox_map` and `RunRequest::toolbox_map`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iyakki_sec::policy::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::handsoff::{default_namespace, short_name, HandsOffStore};
use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const FILE: &str = "toolbox-workspaces.json";
pub const STATUS: &str = "toolbox_map_status";
pub const SET: &str = "toolbox_map_set";
pub const BOXES: &str = "handsoff_boxes_set";
pub const RUN: &str = iyakki_shared::toolpolicy::TOOLBOX_RUN;
pub const BLOCKER: &str = "letting a workspace's agent run commands in its toolbox container without a card is the person's security choice, so it asks every time";

pub const SPEC: iyakki_schema::Spec = iyakki_schema::Spec { name: "toolbox workspaces", current: 1, migrations: &[iyakki_schema::Migration { to: 1, what: "stamp the first layout", run: |_| {} }] };

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Choice {
    pub on: bool,
    pub by: String,
    pub since: i64,
    /// D-HANDSOFF-2: what the person ticked on the Hands-off page (names and CIDRs only, never a secret value).
    #[serde(default)]
    pub ssh_hosts: Vec<String>,
    #[serde(default)]
    pub git_remotes: Vec<String>,
    #[serde(default)]
    pub destructive: bool,
    #[serde(default)]
    pub package_mirrors: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct File {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    workspaces: BTreeMap<String, Choice>,
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}

pub struct ToolboxStore {
    path: PathBuf,
}

fn key_of(w: &Path) -> String {
    std::fs::canonicalize(w).unwrap_or_else(|_| w.to_path_buf()).to_string_lossy().into_owned()
}

impl ToolboxStore {
    pub fn open(dir: &Path) -> ToolboxStore {
        ToolboxStore { path: dir.join(FILE) }
    }

    fn load(&self) -> File {
        iyakki_schema::load_typed::<File>(&SPEC, &self.path, iyakki_schema::now_secs()).1
    }

    /// The explicit choice of the workspace (`None`: none made).
    pub fn get(&self, workspace: &Path) -> Option<Choice> {
        self.load().workspaces.get(&key_of(workspace)).cloned()
    }

    /// Set the choice. Administrators only; the folder must exist. Taking the mapping away needs nothing more.
    pub fn set(&self, policy: &Policy, user: &str, workspace: &Path, on: bool, now: i64) -> Result<Choice, String> {
        if !policy.manage_settings {
            return Err("Only an administrator may map a workspace to its toolbox container.".into());
        }
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err("Name the workspace by its whole folder path; it must exist.".into());
        }
        let old = self.get(workspace).unwrap_or_default();
        let c = Choice { on, by: user.to_string(), since: now, ..old };
        let mut file = self.load();
        file.schema = SPEC.current;
        file.workspaces.insert(key_of(workspace), c.clone());
        iyakki_schema::save_typed(&SPEC, &self.path, &file, 0o600)?;
        Ok(c)
    }
}

impl ToolboxStore {
    /// Tick or untick the boxes of the Hands-off page for a workspace (an empty set revokes all). Administrators only; names and CIDRs are checked.
    pub fn set_boxes(&self, policy: &Policy, user: &str, workspace: &Path, b: &iyakki_shared::toolpolicy::HandsOffBoxes, now: i64) -> Result<Choice, String> {
        if !policy.manage_settings {
            return Err("Only an administrator may change what Hands-off pre-approves for a workspace.".into());
        }
        if !workspace.is_absolute() || !workspace.is_dir() {
            return Err("Name the workspace by its whole folder path; it must exist.".into());
        }
        validate_boxes(b)?;
        let mut c = self.get(workspace).unwrap_or_default();
        let (on, toolbox_set) = (c.on, self.get(workspace).is_some());
        c.ssh_hosts = b.ssh_hosts.clone();
        c.git_remotes = b.git_remotes.clone();
        c.destructive = b.destructive;
        c.package_mirrors = b.package_mirrors.clone();
        c.by = user.to_string();
        c.since = now;
        // the toolbox box is the explicit mapping choice; unset stays "follows Hands-off"
        if b.toolbox || toolbox_set {
            c.on = b.toolbox;
        } else {
            c.on = on;
        }
        let mut file = self.load();
        file.schema = SPEC.current;
        file.workspaces.insert(key_of(workspace), c.clone());
        iyakki_schema::save_typed(&SPEC, &self.path, &file, 0o600)?;
        Ok(c)
    }
}

/// The checks of the boxes the person ticked: names of machines and remotes, address blocks of the mirrors. Writes nothing.
pub fn validate_boxes(b: &iyakki_shared::toolpolicy::HandsOffBoxes) -> Result<(), String> {
        for n in b.ssh_hosts.iter().chain(&b.git_remotes) {
            if n.is_empty() || n.len() > 64 || n.starts_with('-') || !n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
                return Err(format!("{n:?} is not a machine or remote name (letters, digits, . _ -, at most 64)"));
            }
        }
        for m in &b.package_mirrors {
            let ok = m.split_once('/').is_some_and(|(ip, len)| match (ip.parse::<std::net::IpAddr>(), len.parse::<u8>()) {
                (Ok(std::net::IpAddr::V4(_)), Ok(l)) => l >= 16,
                (Ok(std::net::IpAddr::V6(_)), Ok(l)) => l >= 48,
                _ => false,
            });
            if !ok {
                return Err(format!("{m:?} is not a package mirror address block (like 10.43.0.20/32; nothing wider than /16)"));
            }
        }
    Ok(())
}

/// What a run of `workspace` may do without a card: the boxes the person ticked, and only while Hands-off is on for the workspace; else nothing.
pub fn boxes_for_run(dm: &DevMode, workspace: &Path) -> iyakki_shared::toolpolicy::HandsOffBoxes {
    if !HandsOffStore::open(dm.dir()).get(workspace).is_some_and(|s| s.on) {
        return Default::default();
    }
    let c = ToolboxStore::open(dm.dir()).get(workspace).unwrap_or_default();
    iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: mapped_for_run(dm, workspace), ssh_hosts: c.ssh_hosts, git_remotes: c.git_remotes, destructive: c.destructive, package_mirrors: c.package_mirrors }
}

/// Whether a run of `workspace` gets the mapping: the explicit choice, else on exactly when Hands-off is on for the workspace.
pub fn mapped_for_run(dm: &DevMode, workspace: &Path) -> bool {
    match ToolboxStore::open(dm.dir()).get(workspace) {
        Some(c) => c.on,
        None => HandsOffStore::open(dm.dir()).get(workspace).is_some_and(|s| s.on),
    }
}

/// What a command line produced in the container.
pub struct RunOut {
    pub output: String,
    pub exit: i32,
}

/// Whatever really reaches the container of `workspace` in `namespace` and runs one line there (the shell of the container, never the host).
pub trait Runner: Send + Sync {
    fn run(&self, workspace: &Path, namespace: &str, line: &str) -> Result<RunOut, String>;
}

/// No container is connected yet.
pub struct NoRunner;
impl Runner for NoRunner {
    fn run(&self, _: &Path, _: &str, _: &str) -> Result<RunOut, String> {
        Err("no toolbox container is connected for this workspace yet, so nothing was run".into())
    }
}

pub fn is_ours(n: &str) -> bool {
    matches!(n, STATUS | SET | RUN | BOXES)
}

pub fn defs() -> Vec<ToolDef> {
    let workspace = json!({"type": "string", "description": "the workspace's whole folder path"});
    vec![
        ToolDef { spec: ToolSpec { name: STATUS.into(), description: "Show whether one workspace is mapped to its toolbox container (its NodeJS, Python and shell commands run there without a card). Administrators only.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace.clone()}, "required": ["workspace"]}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: SET.into(), description: "Map one workspace to its toolbox container or take the mapping away. On: NodeJS (node, npm, npx), Python (python3, pip) and shell commands that run INSIDE the container need no card; the container sees only the workspace folder; ssh, sudo, disk tools, secrets and everything on the host still ask. The person approves a card first.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace.clone(), "on": {"type": "boolean"}}, "required": ["workspace", "on"]}) }, risk: Risk::Ask, untrusted: false },
        ToolDef { spec: ToolSpec { name: BOXES.into(), description: "Set what Hands-off pre-approves for one workspace (the boxes on the Hands-off page): machines ssh/scp/sftp may reach, git remotes a push may go to, destructive file commands on whole paths inside the workspace folder, package mirrors the toolbox network may reach. All empty by default; giving none revokes everything. Never pre-approvable: licences, trust switches, passwords, sign-in and users, vault unlock, disk erase, format, partition and unlock, anything outside the workspace. The person approves a card naming each grant.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace.clone(), "ssh_hosts": {"type": "array", "items": {"type": "string"}}, "git_remotes": {"type": "array", "items": {"type": "string"}}, "destructive": {"type": "boolean"}, "package_mirrors": {"type": "array", "items": {"type": "string"}, "description": "address blocks like 10.43.0.20/32"}}, "required": ["workspace"]}) }, risk: Risk::Ask, untrusted: false },
        ToolDef { spec: ToolSpec { name: RUN.into(), description: "Run one command line (NodeJS, Python or shell) inside the workspace's toolbox container. Changes to files come back as a checked patch. With the mapping on and a line of NodeJS, Python or the usual shell tools it needs no card; otherwise it asks.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace, "command": {"type": "string", "description": "the shell line to run in the container"}}, "required": ["workspace", "command"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn folder(args: &Value) -> Result<PathBuf, String> {
    let w = args.get("workspace").and_then(Value::as_str).unwrap_or("").trim();
    if w.is_empty() {
        return Err("say which workspace, by its whole folder path".into());
    }
    Ok(PathBuf::from(w))
}

fn line(args: &Value) -> Result<String, String> {
    let c = args.get("command").and_then(Value::as_str).unwrap_or("").trim();
    if c.is_empty() {
        return Err("say the command line to run".into());
    }
    Ok(c.to_string())
}

fn boxes_of(args: &Value) -> Result<iyakki_shared::toolpolicy::HandsOffBoxes, String> {
    let list = |k: &str| -> Result<Vec<String>, String> {
        match args.get(k) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(a)) => a.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(|| format!("{k} is a list of names"))).collect(),
            Some(_) => Err(format!("{k} is a list of names")),
        }
    };
    Ok(iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: false, ssh_hosts: list("ssh_hosts")?, git_remotes: list("git_remotes")?, destructive: args.get("destructive").and_then(Value::as_bool).unwrap_or(false), package_mirrors: list("package_mirrors")? })
}

pub fn refusal(_dm: &DevMode, policy: &Policy, name: &str, args: &Value) -> Option<String> {
    match name {
        SET if !policy.manage_settings => Some("Only an administrator may map a workspace to its toolbox container.".into()),
        SET | STATUS => folder(args).err().or_else(|| (name == SET && args.get("on").and_then(Value::as_bool).is_none()).then(|| "say on: true or on: false".into())),
        BOXES if !policy.manage_settings => Some("Only an administrator may change what Hands-off pre-approves for a workspace.".into()),
        BOXES => folder(args).err().or_else(|| boxes_of(args).err()),
        RUN => folder(args).err().or_else(|| line(args).err()),
        _ => None,
    }
}

pub fn describe(name: &str, args: &Value) -> String {
    let short = folder(args).map(|w| short_name(&w)).unwrap_or_else(|_| "a workspace".into());
    match name {
        BOXES => format!("Change what Hands-off pre-approves for {short}"),
        STATUS => format!("Show whether {short} is mapped to its toolbox container"),
        SET if args.get("on").and_then(Value::as_bool) == Some(false) => format!("Take the toolbox mapping away from {short}"),
        SET => format!("Map {short} to its toolbox container"),
        _ => format!("Run in the toolbox container of {short}: {}", line(args).unwrap_or_default()),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    let short = folder(args).map(|w| short_name(&w)).unwrap_or_else(|_| "the workspace".into());
    match name {
        SET if args.get("on").and_then(Value::as_bool) != Some(false) => Some(format!("While this is on, NodeJS (node, npm, npx), Python (python3, pip) and shell commands that the agent of {short} runs INSIDE its toolbox container need no card. The container sees only the workspace folder: no other host path, no vault, no secret. Files it changes come back as a checked patch. ssh, sudo, disk tools, passwords, users, licences and everything on the host still ask. Every command is written to the audit log with its exit code.")),
        BOXES => Some(match boxes_of(args) {
            Ok(b) => {
                let mut g = Vec::new();
                if !b.ssh_hosts.is_empty() {
                    g.push(format!("ssh, scp and sftp to {}", b.ssh_hosts.join(", ")));
                }
                if !b.git_remotes.is_empty() {
                    g.push(format!("git push to {}", b.git_remotes.join(", ")));
                }
                if b.destructive {
                    g.push("rm, rmdir, mv and chmod on whole paths inside the workspace folder".to_string());
                }
                if !b.package_mirrors.is_empty() {
                    g.push(format!("package installs through {}", b.package_mirrors.join(", ")));
                }
                if g.is_empty() { format!("Everything Hands-off pre-approved for {short} is taken away: every card asks as in Auto mode.") } else { format!("While Hands-off is on, the agent of {short} is answered without a card for: {}. Licences, trust switches, passwords, users, vault unlock, disk erase, format and unlock, and anything outside the workspace still ask. Every use is audited with the command and its exit code.", g.join("; ")) }
            }
            Err(e) => format!("Cannot change it: {e}"),
        }),
        SET => Some(format!("The toolbox mapping of {short} is taken away: its commands ask a card again.")),
        RUN => Some(format!("Runs in the container of {short}, not on this computer: {}", line(args).unwrap_or_default())),
        _ => None,
    }
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), runner: &dyn Runner, name: &str, args: &Value) -> Result<String, String> {
    let w = folder(args)?;
    let short = short_name(&w);
    let store = ToolboxStore::open(dm.dir());
    match name {
        STATUS => {
            if !policy.manage_settings {
                return Ok("Only an administrator sees whether a workspace is mapped to its toolbox container.".into());
            }
            let how = match store.get(&w) {
                Some(c) => format!("set {} by {}", if c.on { "on" } else { "off" }, c.by),
                None => "no explicit choice (it follows Hands-off)".into(),
            };
            Ok(format!("{short}: the toolbox mapping is {} ({how}).", if mapped_for_run(dm, &w) { "on" } else { "off" }))
        }
        BOXES => {
            if !policy.manage_settings {
                return Err("Only an administrator may change what Hands-off pre-approves for a workspace.".into());
            }
            let b = boxes_of(args)?;
            let prev = store.get(&w).unwrap_or_default();
            store.set_boxes(policy, user, &w, &iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: prev.on, ..b.clone() }, dm.now())?;
            let what = format!("ssh {}; git push {}; destructive {}; mirrors {}", b.ssh_hosts.join(","), b.git_remotes.join(","), b.destructive, b.package_mirrors.join(","));
            audit("devmode.handsoff.boxes", &format!("{short} (chat) {what}"));
            Ok(format!("{short}: Hands-off pre-approves {what}."))
        }
        SET => {
            let on = args.get("on").and_then(Value::as_bool).ok_or_else(|| "say on: true or on: false".to_string())?;
            store.set(policy, user, &w, on, dm.now())?;
            audit(if on { "devmode.toolbox.map" } else { "devmode.toolbox.unmap" }, &format!("{short} (chat)"));
            Ok(if on { format!("{short} is mapped to its toolbox container: NodeJS, Python and shell commands run there without a card.") } else { format!("The toolbox mapping of {short} is off.") })
        }
        _ => {
            let cmd = line(args)?;
            match runner.run(&w, &default_namespace(&w), &cmd) {
                Ok(o) => {
                    audit("devmode.toolbox.run", &format!("{short}: {cmd} exit {}", o.exit));
                    Ok(format!("{}\n[exit {}]", o.output.trim_end(), o.exit))
                }
                Err(e) => {
                    audit("devmode.toolbox.run", &format!("{short}: {cmd} not run: {e}"));
                    Err(e)
                }
            }
        }
    }
}
