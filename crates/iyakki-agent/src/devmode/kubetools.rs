//! The chat tools of developer namespaces (F-K8S-32; every switch is reachable by chat); served by
//! [`super::restarttools::RestartTools`] like the trusted-computer tools, so the tool chain needs no new entry.
//!
//! * `kube_dev_status` (free, administrators): which paired computers hold `kube:write`, which namespaces exist (or wait for their
//!   deletion) and which requests wait for an answer, with their numbers.
//! * `kube_dev_scope` (asks, administrators): grant or take away `kube:write` for one paired computer.
//! * `kube_dev_decide` (hard ask, administrators): say yes or no to a waiting request (make a namespace, reveal a Secret, delete the
//!   namespace of an unpaired computer). Who may touch the cluster is the person's security choice, so it asks every time.

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};

use super::scopes::Scope;
use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const STATUS: &str = "kube_dev_status";
pub const SCOPE: &str = "kube_dev_scope";
pub const DECIDE: &str = "kube_dev_decide";

pub fn is_ours(n: &str) -> bool {
    matches!(n, STATUS | SCOPE | DECIDE)
}

pub fn defs() -> Vec<ToolDef> {
    let tool = |name: &str, what: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: what.into(), schema }, risk, untrusted: false };
    vec![
        tool(STATUS, "Show which paired computers may change things in a namespace of their own on the dev cluster (scope kube:write), the namespaces made for them, and the requests waiting for an answer (with their numbers). Administrators only.", json!({"type": "object", "properties": {}}), Risk::Safe),
        tool(
            SCOPE,
            "Allow or stop allowing one paired computer to create, apply, delete and run Jobs, Deployments, Pods, ConfigMaps, volume claims and Secrets in its own namespace dev-<computer> (scope kube:write). It cannot touch any other namespace.",
            json!({"type": "object", "properties": {"computer": {"type": "string", "description": "the paired computer's name"}, "on": {"type": "boolean"}}, "required": ["computer", "on"]}),
            Risk::Ask,
        ),
        tool(
            DECIDE,
            "Answer a request that waits on the device for a developer namespace: make the namespace of a computer, reveal the values of one of its Secrets, or delete the namespace of an unpaired computer. Use kube_dev_status for the numbers.",
            json!({"type": "object", "properties": {"id": {"type": "integer", "description": "the request's number from kube_dev_status"}, "allow": {"type": "boolean"}}, "required": ["id", "allow"]}),
            Risk::Ask,
        ),
    ]
}

fn scope_args(args: &Value) -> Result<(String, bool), String> {
    let c = args.get("computer").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if c.is_empty() {
        return Err("say which paired computer (its name from devmode_pairings)".into());
    }
    let on = args.get("on").and_then(Value::as_bool).ok_or_else(|| "say on: true or on: false".to_string())?;
    Ok((c, on))
}

fn decide_args(args: &Value) -> Result<(u64, bool), String> {
    let id = args.get("id").and_then(Value::as_u64).ok_or("say the request's number (kube_dev_status lists them)")?;
    let allow = args.get("allow").and_then(Value::as_bool).ok_or("say allow: true or allow: false")?;
    Ok((id, allow))
}

pub fn refusal(policy: &Policy, name: &str, args: &Value) -> Option<String> {
    if !is_ours(name) || name == STATUS {
        return None;
    }
    if !policy.manage_settings {
        return Some("Only an administrator may change what a paired computer may do on the cluster.".into());
    }
    if name == SCOPE { scope_args(args).err() } else { decide_args(args).err() }
}

pub fn describe(name: &str, args: &Value) -> String {
    match name {
        STATUS => "Show the developer namespaces and waiting requests".into(),
        SCOPE => match scope_args(args) {
            Ok((c, true)) => format!("Let {c} work in its own cluster namespace (kube:write)"),
            Ok((c, false)) => format!("Take the cluster namespace permission (kube:write) away from {c}"),
            Err(_) => "Change the kube:write permission of a paired computer".into(),
        },
        _ => match decide_args(args) {
            Ok((id, true)) => format!("Approve developer-namespace request {id}"),
            Ok((id, false)) => format!("Refuse developer-namespace request {id}"),
            Err(_) => "Answer a developer-namespace request".into(),
        },
    }
}

pub fn preview(dm: &DevMode, name: &str, args: &Value) -> String {
    match name {
        SCOPE => match scope_args(args) {
            Ok((c, true)) => format!("{c} will be able to create, change, delete and run Jobs, Deployments, Pods, ConfigMaps, volume claims and Secrets in the namespace dev-{c} of this device's cluster, after one approval on this screen for the namespace. It cannot reach any other namespace, cluster-wide objects, the nodes or this device's files; Secrets are write-only for it; its pods run with the restricted profile and a quota. Every call is written to the audit log."),
            Ok((c, false)) => format!("{c} loses the right to change anything on the cluster. Its namespace stays until the computer is unpaired."),
            Err(e) => format!("Cannot change it: {e}"),
        },
        DECIDE => match decide_args(args) {
            Ok((id, allow)) => match dm.kube_pending().into_iter().find(|a| a.id == id) {
                Some(a) => format!("{} the request: {}", if allow { "Approve" } else { "Refuse" }, a.text),
                None => format!("No request number {id} is waiting."),
            },
            Err(e) => format!("Cannot answer it: {e}"),
        },
        _ => String::new(),
    }
}

pub fn status(dm: &DevMode, policy: &Policy) -> String {
    if !policy.manage_settings {
        return "Only an administrator sees the developer namespaces.".into();
    }
    let mut out = String::new();
    let recs = dm.kube_namespaces();
    for k in dm.keys() {
        let ns = recs.iter().find(|r| r.computer == k.name);
        out.push_str(&format!(
            "{}: kube:write {}; namespace {}\n",
            k.name,
            if k.has(Scope::KubeWrite) { "ON" } else { "off" },
            match ns {
                Some(r) if r.retiring => format!("{} (waiting to be deleted)", r.ns),
                Some(r) => r.ns.clone(),
                None => "none yet (made on first use, after one approval)".into(),
            }
        ));
    }
    for r in recs.iter().filter(|r| r.retiring && !dm.keys().iter().any(|k| k.name == r.computer)) {
        out.push_str(&format!("(unpaired {}): namespace {} waits to be deleted\n", r.computer, r.ns));
    }
    let waiting = dm.kube_pending();
    for a in &waiting {
        out.push_str(&format!("request {}: {}\n", a.id, a.text));
    }
    if waiting.is_empty() {
        out.push_str("No request is waiting.\n");
    }
    out
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), name: &str, args: &Value) -> Result<String, String> {
    match name {
        STATUS => Ok(status(dm, policy)),
        SCOPE => {
            let (c, on) = scope_args(args)?;
            dm.set_scope(policy, user, &c, Scope::KubeWrite, on)?;
            audit(if on { "devmode.scope.grant" } else { "devmode.scope.revoke" }, &format!("{c} kube:write (chat)"));
            Ok(if on { format!("{c} may now change things in its own namespace on the cluster (kube:write). The namespace is made on its first use, after one approval on this screen.") } else { format!("{c} may no longer change anything on the cluster.") })
        }
        _ => {
            let (id, allow) = decide_args(args)?;
            let a = dm.kube_decide(policy, user, id, allow)?;
            audit(if allow { "devmode.kube.approve" } else { "devmode.kube.deny" }, &format!("{} {} {} (chat)", a.computer, a.kind, a.subject));
            Ok(if allow { format!("Approved: {}. The computer's waiting command goes on by itself.", a.text) } else { format!("Refused: {}.", a.text) })
        }
    }
}
