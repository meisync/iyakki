//! The chat tools of the Strategy picker (D-IDE-STRATEGY-1): `strategy_status` (a read) and `strategy_set` (asks).
//!
//! WHAT: choose how the agent of one workspace is answered: Manual, Accept edits, Plan, Auto or Hands-off, kept per workspace in the developer-mode
//! folder (`iyakki_shared::strategy_store`). Switching to Auto or Hands-off is a hard ask that Auto never approves. Switching to Hands-off turns Hands-off
//! on for the workspace with nothing ticked (the boxes are `handsoff_boxes_set`, each behind its own card); leaving Hands-off turns it off and clears every
//! box at once, the same as the panel's "Stop hands-off". Administrators only; Hands-off only on a trusted dev computer.
//! The never list (licences, trust switches, passwords, users, vault unlock, disks, anything outside the workspace) is not touched by any strategy.
//! TO REMOVE: delete this module, its tests and the lines in `restarttools.rs`.

use std::path::PathBuf;

use iyakki_sec::policy::Policy;
use iyakki_shared::strategy::Strategy;
use iyakki_shared::strategy_store::{short_name, StrategyStore};
use serde_json::{json, Value};

use super::handsoff::{trusted_here, HandsOffStore, SetRequest};
use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const STATUS: &str = "strategy_status";
pub const SET: &str = "strategy_set";
pub const BLOCKER: &str = "choosing Auto or Hands-off for a workspace decides what its agent may do without a card, so it asks every time";

pub fn is_ours(n: &str) -> bool {
    matches!(n, STATUS | SET)
}

pub fn defs() -> Vec<ToolDef> {
    let workspace = json!({"type": "string", "description": "the workspace's whole folder path"});
    let words = Strategy::ALL.map(Strategy::name).join(", ");
    vec![
        ToolDef { spec: ToolSpec { name: STATUS.into(), description: "Show the strategy of one workspace's agent (Manual, Accept edits, Plan, Auto or Hands-off) and what each one does. Administrators only.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace.clone()}, "required": ["workspace"]}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: SET.into(), description: format!("Choose the strategy of one workspace's agent: {words}. Manual asks before edits and most commands; Accept edits runs edits inside the workspace without asking; Plan is read-only until the person accepts a plan; Auto runs what the agent judges low risk; Hands-off runs what the person pre-approved. Switching to Auto or Hands-off asks on the device and Auto mode never approves it. Leaving Hands-off clears everything it pre-approved."), schema: json!({"type": "object", "properties": {"workspace": workspace, "strategy": {"type": "string", "description": words}}, "required": ["workspace", "strategy"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn folder(args: &Value) -> Result<PathBuf, String> {
    let w = args.get("workspace").and_then(Value::as_str).unwrap_or("").trim();
    if w.is_empty() {
        return Err("say which workspace, by its whole folder path".into());
    }
    Ok(PathBuf::from(w))
}

fn strategy_of(args: &Value) -> Result<Strategy, String> {
    let w = args.get("strategy").and_then(Value::as_str).unwrap_or("");
    Strategy::from_saved(w).ok_or_else(|| format!("say one of: {}", Strategy::ALL.map(Strategy::name).join(", ")))
}

pub fn refusal(dm: &DevMode, policy: &Policy, name: &str, args: &Value) -> Option<String> {
    if name == SET && !policy.manage_settings {
        return Some("Only an administrator may choose the strategy of a workspace's agent.".into());
    }
    if let Err(e) = folder(args) {
        return Some(e);
    }
    if name != SET {
        return None;
    }
    match strategy_of(args) {
        Err(e) => Some(e),
        Ok(Strategy::HandsOff) if !trusted_here(dm) => Some("Hands-off needs this computer to be a trusted dev computer (the trusted_computer tool); it is not.".into()),
        Ok(_) => None,
    }
}

pub fn describe(name: &str, args: &Value) -> String {
    let short = folder(args).map(|w| short_name(&w)).unwrap_or_else(|_| "a workspace".into());
    match (name, strategy_of(args)) {
        (STATUS, _) => format!("Show the strategy of {short}"),
        (_, Ok(s)) => format!("Choose {} for {short}", s.label()),
        _ => "Choose the strategy of a workspace".into(),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    if name != SET {
        return None;
    }
    let short = folder(args).map(|w| short_name(&w)).unwrap_or_else(|_| "the workspace".into());
    Some(match strategy_of(args) {
        Ok(Strategy::HandsOff) => format!("Hands-off for {short}: its agent is answered without a card for the secrets and namespace the workspace set aside; nothing else is pre-approved until you tick boxes (each behind a card of its own). Licences, trust switches, passwords, users, vault unlock, disks and anything outside the workspace always ask you."),
        Ok(Strategy::Auto) => format!("Auto for {short}: what the agent judges low risk runs without a card; deleting, secrets, the screen and anything outside the workspace still ask."),
        Ok(Strategy::AcceptEdits) => format!("Accept edits for {short}: edits inside the workspace folder run without a card; commands still ask. Leaving Hands-off clears what it pre-approved."),
        Ok(Strategy::Plan) => format!("Plan for {short}: the agent can only read until you accept its plan. Leaving Hands-off clears what it pre-approved."),
        Ok(Strategy::Manual) => format!("Manual for {short}: edits and most commands ask. Leaving Hands-off clears what it pre-approved."),
        Err(e) => format!("Cannot change it: {e}"),
    })
}

/// Leaving Hands-off: turn it off for the workspace and take every ticked box away. Nothing stays pre-approved.
pub fn stop_hands_off(dm: &DevMode, policy: &Policy, user: &str, w: &std::path::Path) -> Result<(), String> {
    let hs = HandsOffStore::open(dm.dir());
    if hs.get(w).is_some_and(|s| s.on) {
        hs.set(dm, policy, user, w, &SetRequest { on: false, secrets: vec![], namespace: None }, dm.now())?;
    }
    let tb = super::toolboxmap::ToolboxStore::open(dm.dir());
    if let Some(c) = tb.get(w) {
        tb.set_boxes(policy, user, w, &iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: c.on, ..Default::default() }, dm.now())?;
    }
    Ok(())
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), name: &str, args: &Value) -> Result<String, String> {
    let w = folder(args)?;
    let short = short_name(&w);
    let store = StrategyStore::open(dm.dir());
    let have = iyakki_shared::strategy_store::migrated(store.get(&w), false);
    if name == STATUS {
        if !policy.manage_settings {
            return Ok("Only an administrator sees the strategy of a workspace's agent.".into());
        }
        let hands = HandsOffStore::open(dm.dir()).get(&w).is_some_and(|s| s.on);
        return Ok(format!("{short}: the agent's strategy is {} ({}).{}", have.label(), have.blurb(), if hands { " Hands-off is on." } else { "" }));
    }
    if let Some(why) = refusal(dm, policy, name, args) {
        return Err(why);
    }
    let want = strategy_of(args)?;
    if have == Strategy::HandsOff && want != Strategy::HandsOff {
        stop_hands_off(dm, policy, user, &w)?;
    }
    if want == Strategy::HandsOff {
        let hs = HandsOffStore::open(dm.dir());
        if !hs.get(&w).is_some_and(|s| s.on) {
            let keep = hs.get(&w).map(|s| s.secrets).unwrap_or_default();
            hs.set(dm, policy, user, &w, &SetRequest { on: true, secrets: keep, namespace: None }, dm.now())?;
        }
    }
    if want == Strategy::HandsOff {
        // the toolbox box is unticked too: with no choice of its own the mapping would follow Hands-off, so the choice is made explicit (off)
        let tb = super::toolboxmap::ToolboxStore::open(dm.dir());
        if tb.get(&w).is_none() {
            tb.set(policy, user, &w, false, dm.now())?;
        }
    }
    store.set(user, &w, want, dm.now())?;
    audit("devmode.strategy.set", &format!("{short} (chat) {} -> {}", have.name(), want.name()));
    Ok(format!("{short}: the agent's strategy is now {}.", want.label()))
}

// ---- the Strategy picker of the chat panel (the facet `HandsOffFacet::strategy_*` calls these) ----

use iyakki_agent_api::{StrategyBoxes, StrategyInfo};

/// The names of the workspace's git remotes (`[remote "name"]` lines of its `.git/config`); empty when there is no repository.
pub fn git_remotes(w: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(w.join(".git/config")).unwrap_or_default();
    text.lines().filter_map(|l| l.trim().strip_prefix("[remote \"").and_then(|r| r.strip_suffix("\"]")).map(str::to_string)).collect()
}

/// What the picker shows: the kept strategy and what the checklist may offer.
pub fn info(dm: &DevMode, policy: &Policy, w: &std::path::Path, vault_names: Vec<String>) -> StrategyInfo {
    let hs = HandsOffStore::open(dm.dir()).get(w);
    StrategyInfo {
        strategy: iyakki_shared::strategy_store::migrated(StrategyStore::open(dm.dir()).get(w), false).name().to_string(),
        hands_off_on: hs.as_ref().is_some_and(|s| s.on),
        trusted: trusted_here(dm),
        admin: policy.manage_settings,
        machines: dm.pairings().into_iter().map(|p| p.name).collect(),
        remotes: git_remotes(w),
        vault_names,
        namespace: super::handsoff::default_namespace(w),
    }
}

fn boxes_of(b: &StrategyBoxes) -> iyakki_shared::toolpolicy::HandsOffBoxes {
    iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: false, ssh_hosts: b.ssh_hosts.clone(), git_remotes: b.git_remotes.clone(), destructive: b.destructive, package_mirrors: b.package_mirrors.clone() }
}

/// The words of exactly what is granted (empty: nothing).
pub fn grants_text(b: &StrategyBoxes, namespace: &str) -> Vec<String> {
    let mut g = Vec::new();
    if !b.secrets.is_empty() {
        g.push(format!("the secrets {} (names; the values stay in the vault)", b.secrets.join(", ")));
    }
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
    if b.teardown {
        g.push(format!("teardown and delete in the namespace {namespace}"));
    }
    g
}

/// The question for choosing `s` (with `b` for Hands-off): every check of the real change, nothing written. The words name exactly what is granted.
pub fn question(dm: &DevMode, policy: &Policy, w: &std::path::Path, s: Strategy, b: &StrategyBoxes, vault_names: &[String]) -> Result<String, String> {
    if !policy.manage_settings {
        return Err("Only an administrator may choose the strategy of a workspace's agent.".into());
    }
    let short = short_name(w);
    if s != Strategy::HandsOff {
        if *b != StrategyBoxes::default() {
            return Err("Only Hands-off has boxes: choose Hands-off to tick them.".into());
        }
        return Ok(format!("Choose {} for {short}: {}{}", s.label(), s.blurb(), if HandsOffStore::open(dm.dir()).get(w).is_some_and(|x| x.on) { " Everything Hands-off pre-approved is taken away." } else { "" }));
    }
    if !trusted_here(dm) {
        return Err("Hands-off needs this computer to be a trusted dev computer (the trusted_computer tool); it is not.".into());
    }
    if let Some(bad) = b.secrets.iter().find(|n| !vault_names.contains(n)) {
        return Err(format!("{bad} is not a secret in the vault: pick names from the list"));
    }
    let machines: Vec<String> = dm.pairings().into_iter().map(|p| p.name).collect();
    if let Some(bad) = b.ssh_hosts.iter().find(|n| !machines.contains(n)) {
        return Err(format!("{bad} is not a paired computer: pick names from the list"));
    }
    let remotes = git_remotes(w);
    if let Some(bad) = b.git_remotes.iter().find(|n| !remotes.contains(n)) {
        return Err(format!("{bad} is not a git remote of this workspace: pick names from the list"));
    }
    // the same checks as the tool (names, address blocks) without writing
    let probe = iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: false, ..boxes_of(b) };
    super::toolboxmap::validate_boxes(&probe)?;
    let ns = super::handsoff::default_namespace(w);
    let grants = grants_text(b, &ns);
    Ok(if grants.is_empty() {
        format!("Hands-off for {short}, with nothing pre-approved: every card asks as in Auto mode. Licences, trust switches, passwords, users, vault unlock, disks and anything outside the workspace always ask you.")
    } else {
        format!("Hands-off for {short}: its agent is answered without a card for {}. Licences, trust switches, passwords, users, vault unlock, disks and anything outside the workspace always ask you. Every use is audited.", grants.join("; "))
    })
}

/// Write the change after the person's yes (every check runs again).
pub fn apply(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), w: &std::path::Path, s: Strategy, b: &StrategyBoxes, vault_names: &[String]) -> Result<String, String> {
    question(dm, policy, w, s, b, vault_names)?;
    let short = short_name(w);
    let store = StrategyStore::open(dm.dir());
    let have = iyakki_shared::strategy_store::migrated(store.get(w), false);
    if s != Strategy::HandsOff {
        if have == Strategy::HandsOff || HandsOffStore::open(dm.dir()).get(w).is_some_and(|x| x.on) {
            stop_hands_off(dm, policy, user, w)?;
        }
        store.set(user, w, s, dm.now())?;
        audit("devmode.strategy.set", &format!("{short} (panel) {} -> {}", have.name(), s.name()));
        return Ok(format!("{short}: the agent's strategy is now {}.", s.label()));
    }
    let hs = HandsOffStore::open(dm.dir());
    hs.set(dm, policy, user, w, &SetRequest { on: true, secrets: b.secrets.clone(), namespace: None }, dm.now())?;
    let tb = super::toolboxmap::ToolboxStore::open(dm.dir());
    let toolbox_on = tb.get(w).is_some_and(|c| c.on);
    tb.set_boxes(policy, user, w, &iyakki_shared::toolpolicy::HandsOffBoxes { toolbox: toolbox_on, ..boxes_of(b) }, dm.now())?;
    store.set_with(user, w, Strategy::HandsOff, Some(b.teardown), dm.now())?;
    let what = grants_text(b, &super::handsoff::default_namespace(w)).join("; ");
    audit("devmode.strategy.set", &format!("{short} (panel) {} -> hands-off: {}", have.name(), if what.is_empty() { "nothing pre-approved".to_string() } else { what }));
    Ok(format!("{short}: Hands-off is on."))
}
