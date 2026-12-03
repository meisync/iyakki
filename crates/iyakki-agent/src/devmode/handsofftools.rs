//! The chat tools of a workspace's Hands-off settings (F-IDE-39; every switch is reachable by chat); served by [`super::restarttools::RestartTools`] like the
//! trusted-computer tools, so the tool chain needs no new entry.
//!
//! * `handsoff_status` (free, administrators): what one workspace has set aside (on or off, the secret NAMES, the namespace) and whether this computer is a
//!   trusted dev computer (without that a run gets no scope).
//! * `handsoff_set` (hard ask, administrators): switch Hands-off on for a workspace with the secrets the agent may use without a card and (optionally) its own
//!   namespace, or off. The card names the secrets and the namespace. Switching on always asks, in Auto mode too, and no session grant covers it
//!   (`toolpolicy::hard_ask`, `grant_blocker`); Hands-off itself never answers it (a test pins that).
//!
//! Audit: `devmode.handsoff.set` and `devmode.handsoff.off` with the folder's own name and the secret NAMES, never a value or a whole path.

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};
use std::path::PathBuf;

use super::handsoff::{self, HandsOffStore, SetRequest, SET, STATUS};
use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const BLOCKER: &str = "what Hands-off may answer without a card (the workspace's secrets and namespace) is the person's security choice, so it asks every time";

pub fn is_ours(n: &str) -> bool {
    matches!(n, STATUS | SET)
}

pub fn defs() -> Vec<ToolDef> {
    let workspace = json!({"type": "string", "description": "the workspace's whole folder path"});
    vec![
        ToolDef { spec: ToolSpec { name: STATUS.into(), description: "Show what one workspace has set aside for Hands-off (the fully automatic approval mode): on or off, the NAMES of the secrets its agent may use without a card, its own cluster namespace, and whether this computer is a trusted dev computer (without that Hands-off acts as Auto). Administrators only.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace.clone()}, "required": ["workspace"]}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: SET.into(), description: "Switch Hands-off on or off for one workspace. On: the agent of that workspace is answered without a card for the secrets named here (names only), teardown and delete in the workspace's own namespace, and rm, rmdir, mv and chmod on paths inside the workspace; everything else still asks. Only on a trusted dev computer. The person approves a card that names them.".into(), schema: json!({"type": "object", "properties": {
            "workspace": workspace,
            "on": {"type": "boolean"},
            "secrets": {"type": "array", "items": {"type": "string"}, "description": "with on: true, the names of the secrets the agent may use without a card (at most 32)"},
            "namespace": {"type": "string", "description": "with on: true, the workspace's own cluster namespace; default <folder>-dev. Must be <name>-dev or dev-<computer>"}
        }, "required": ["workspace", "on"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn folder(args: &Value) -> Result<PathBuf, String> {
    let w = args.get("workspace").and_then(Value::as_str).unwrap_or("").trim();
    if w.is_empty() {
        return Err("say which workspace, by its whole folder path".into());
    }
    Ok(PathBuf::from(w))
}

fn parse(args: &Value) -> Result<(PathBuf, SetRequest), String> {
    let w = folder(args)?;
    let on = args.get("on").and_then(Value::as_bool).ok_or_else(|| "say on: true or on: false".to_string())?;
    let secrets = match args.get("secrets") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(|v| v.as_str().map(str::to_string).ok_or_else(|| "secrets is a list of names".to_string())).collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err("secrets is a list of names".into()),
    };
    let namespace = args.get("namespace").and_then(Value::as_str).map(str::to_string);
    Ok((w, SetRequest { on, secrets, namespace }))
}

pub fn refusal(dm: &DevMode, policy: &Policy, name: &str, args: &Value) -> Option<String> {
    if name == SET && !policy.manage_settings {
        return Some("Only an administrator may change what Hands-off answers for a workspace.".into());
    }
    if name == STATUS {
        return folder(args).err();
    }
    if name != SET {
        return None;
    }
    match parse(args) {
        Err(e) => Some(e),
        Ok((_, r)) if r.on && !handsoff::trusted_here(dm) => Some("Hands-off needs this computer to be a trusted dev computer (the trusted_computer tool); it is not.".into()),
        Ok(_) => None,
    }
}

pub fn describe(name: &str, args: &Value) -> String {
    match (name, parse(args)) {
        (STATUS, _) => "Show what a workspace has set aside for Hands-off".into(),
        (_, Ok((w, r))) if r.on => format!("Switch Hands-off on for {}", handsoff::short_name(&w)),
        (_, Ok((w, _))) => format!("Switch Hands-off off for {}", handsoff::short_name(&w)),
        _ => "Change a workspace's Hands-off settings".into(),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    if name != SET {
        return None;
    }
    Some(match parse(args) {
        Ok((w, r)) if r.on => {
            let ns = r.namespace.clone().unwrap_or_else(|| handsoff::default_namespace(&w));
            let secrets = if r.secrets.is_empty() { "no secret".to_string() } else { r.secrets.join(", ") };
            format!("FOR DEV AND TEST MACHINES. While Hands-off is the chosen mode, the agent of {} is answered without a card for: the secrets {secrets} (names; their values stay in the vault), teardown and delete in the namespace {ns}, and rm, rmdir, mv and chmod on paths inside the workspace; everything else still asks: other secrets, other namespaces, anything outside the workspace, sudo, ssh, publishing. Every answer is written to the audit log by name.", handsoff::short_name(&w))
        }
        Ok((w, _)) => format!("Hands-off is switched off for {}; its secrets are forgotten and every card asks as in Auto mode.", handsoff::short_name(&w)),
        Err(e) => format!("Cannot change it: {e}"),
    })
}

fn state_text(w: &std::path::Path, s: Option<handsoff::Settings>) -> String {
    match s {
        Some(s) if s.on => format!("{}: Hands-off is on. Secrets (names): {}. Namespace: {}. Set by {}.", handsoff::short_name(w), if s.secrets.is_empty() { "none".into() } else { s.secrets.join(", ") }, s.namespace, s.by),
        _ => format!("{}: Hands-off is off (the cards ask as in Auto mode).", handsoff::short_name(w)),
    }
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), name: &str, args: &Value) -> Result<String, String> {
    let store = HandsOffStore::open(dm.dir());
    if name == STATUS {
        if !policy.manage_settings {
            return Ok("Only an administrator sees what Hands-off may answer for a workspace.".into());
        }
        let w = folder(args)?;
        let mut t = state_text(&w, store.get(&w));
        t.push_str(if handsoff::trusted_here(dm) { " This computer is a trusted dev computer." } else { " This computer is not a trusted dev computer, so a run gets no Hands-off scope." });
        return Ok(t);
    }
    let (w, r) = parse(args)?;
    let on = r.on;
    let s = store.set(dm, policy, user, &w, &r, dm.now())?;
    let short = handsoff::short_name(&w);
    if on {
        audit("devmode.handsoff.set", &format!("{short} (chat) secrets: {}; namespace {}", if s.secrets.is_empty() { "none".into() } else { s.secrets.join(", ") }, s.namespace));
        Ok(format!("Hands-off is set for {short}: secrets {}; teardown and delete in {}; file verbs inside the workspace. Everything else still asks.", if s.secrets.is_empty() { "none".into() } else { s.secrets.join(", ") }, s.namespace))
    } else {
        audit("devmode.handsoff.off", &format!("{short} (chat)"));
        Ok(format!("Hands-off is off for {short}."))
    }
}
