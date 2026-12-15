//! The chat tools of the kubectl prompt of developer namespaces (F-K8S-33): every thing the K8S tile's prompt does is reachable by chat.
//!
//! * `k8s_read` (free, administrators): `get`, `logs` and `wait` in a developer namespace; a change is refused and points to `k8s_run`.
//! * `k8s_run` (asks every time, administrators): any command of the prompt; the card names the command and the namespace, and a yes
//!   runs it (the tile's switch and card are the person's answer there; here the chat card is).
//!
//! And the read-only shares of volume-claim folders (F-SHARE-15, [`crate::sharevol`]):
//!
//! * `kube_share_status` (free, administrators): the volume shares that run now, with their addresses.
//! * `kube_share_start` (asks every time, administrators): the card names the namespace, the claim and the folder; read-only, a secret
//!   link (or this machine only), one hour by default; it runs only while no pod writes the claim and ends with the namespace.
//! * `kube_share_stop` (free): switch one off by its id (it only closes access).
//!
//! The same rules as the tile's prompt apply ([`super::kubeprompt`]): developer namespaces of the record only, no other namespace, no
//! Secret values, every command audited. The tools sit in front of the chain like the other developer-mode tools.

use std::sync::Arc;

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};

use super::kube::SvcKube;
use super::kubeprompt::{self, Prompt, Step};
use super::kubereal::KubectlRunner;
use super::DevMode;
use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::services::Services;

pub const READ: &str = "k8s_read";
pub const RUN: &str = "k8s_run";
pub const SHARE_STATUS: &str = "kube_share_status";
pub const SHARE_START: &str = "kube_share_start";
pub const SHARE_STOP: &str = "kube_share_stop";

pub fn is_ours(n: &str) -> bool {
    matches!(n, READ | RUN | SHARE_STATUS | SHARE_START | SHARE_STOP)
}

/// What a tool call stands on: the cluster of this device, or a fake in tests.
pub trait Cluster: Send + Sync {
    fn with_runner(&self, f: &mut dyn FnMut(&dyn super::kubedev::KubeRunner));
    /// The data folder (where the volume shares of this device are kept).
    fn data_dir(&self) -> std::path::PathBuf;
}

/// The real cluster of the device's services.
pub struct SvcCluster(pub Arc<Services>);

impl Cluster for SvcCluster {
    fn with_runner(&self, f: &mut dyn FnMut(&dyn super::kubedev::KubeRunner)) {
        let kube = SvcKube(&self.0);
        let runner = KubectlRunner { k: &kube, tmp: DevMode::open(self.0.dir()).dir().join("kube-tmp") };
        f(&runner)
    }
    fn data_dir(&self) -> std::path::PathBuf {
        self.0.dir().to_path_buf()
    }
}

pub struct KubePromptTools {
    inner: Arc<dyn Tools>,
    dm: DevMode,
    cluster: Arc<dyn Cluster>,
    policy: Policy,
    user: String,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl KubePromptTools {
    pub fn new(inner: Arc<dyn Tools>, dm: DevMode, cluster: Arc<dyn Cluster>, policy: Policy, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> KubePromptTools {
        KubePromptTools { inner, dm, cluster, policy, user: user.into(), audit }
    }

    fn args(args: &Value) -> Result<(String, String, String), String> {
        let cmd = args.get("command").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if cmd.is_empty() {
            return Err("say the command, like: get pods".into());
        }
        let ns = args.get("namespace").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let manifest = args.get("manifest").and_then(Value::as_str).unwrap_or("").to_string();
        Ok((cmd, ns, manifest))
    }
}

fn text_of(s: Step) -> Result<String, String> {
    match s {
        Step::Done { text, truncated } => Ok(if truncated { format!("{text}\n(the answer was cut)") } else { text }),
        Step::Refused(e) => Err(e),
        Step::Ask { .. } => Err("the command waits for a card".into()),
    }
}

/// The share request of a tool call's arguments.
fn share_req(args: &Value, only: &[String]) -> Result<crate::sharevol::Req, String> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let mut namespace = text("namespace");
    if namespace.is_empty() {
        match only {
            [one] => namespace = one.clone(),
            [] => return Err("no developer namespace exists yet".into()),
            many => return Err(format!("name the namespace: {}", many.join(", "))),
        }
    }
    let (claim, folder) = (text("claim"), text("folder"));
    if claim.is_empty() || folder.is_empty() {
        return Err("say the claim and the folder to share, like claim src and folder out".into());
    }
    let hours = args.get("hours").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32;
    Ok(crate::sharevol::Req { namespace, claim, folder, name: text("name"), local_only: args.get("this_machine_only").and_then(Value::as_bool).unwrap_or(false), hours })
}

impl KubePromptTools {
    fn share_call(&self, name: &str, args: &Value) -> Result<String, String> {
        let data = self.cluster.data_dir();
        let shares = crate::sharevol::for_data(&data, Arc::new(|_, _| {}));
        match name {
            SHARE_STATUS => {
                let l = shares.list();
                if l.is_empty() {
                    return Ok("No volume folder is shared.".into());
                }
                Ok(l.iter().map(|i| format!("{}: {}/{}/{} read-only ({}), {} client(s), {} request(s); {} {}", i.id, i.namespace, i.claim, i.folder, i.access, i.clients, i.requests, if i.access == "link" { "open it at" } else { "open it on this computer at" }, i.urls.join(" or "))).collect::<Vec<_>>().join("\n"))
            }
            SHARE_STOP => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("").trim().to_string();
                if !self.policy.manage_settings {
                    return Err("Only an administrator stops a volume share.".into());
                }
                if shares.stop(&id) {
                    self.dm.log(&self.user, &self.user, "devmode.kube.share", &format!("stopped by the person: {id}"), true);
                    (self.audit)("devmode.kube.share", &format!("{} stopped {id} (chat)", self.user));
                    Ok("Switched off.".into())
                } else {
                    Err("no such share is running (see kube_share_status)".into())
                }
            }
            _ => {
                let req = share_req(args, &kubeprompt::namespaces(&self.dm))?;
                let mut out = Err("no cluster".to_string());
                self.cluster.with_runner(&mut |runner| out = shares.start(&self.dm, runner, &self.policy, &self.user, &req));
                let i = out?;
                (self.audit)("devmode.kube.share", &format!("{} started {}/{}/{} read-only ({}) (chat)", self.user, i.namespace, i.claim, i.folder, i.access));
                Ok(format!("Sharing {}/{}/{} read-only until {} ({}). Open it at {}. It switches itself off when a pod can write the claim, when the claim or its namespace is deleted, and when the time is up.", i.namespace, i.claim, i.folder, super::stamp(i.until), i.access, i.urls.join(" or ")))
            }
        }
    }
}

impl Tools for KubePromptTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_ours(&d.spec.name));
        let schema = json!({"type": "object", "properties": {
            "command": {"type": "string", "description": "one kubectl line: get pods, logs job/NAME --tail 50, wait job NAME --for=condition=Complete, delete job NAME, run NAME --image IMG -- cmd, apply -f x.yaml (give the text in manifest)"},
            "namespace": {"type": "string", "description": "the developer namespace (dev-<computer>); optional when only one exists"},
            "manifest": {"type": "string", "description": "the manifest text for apply, create or delete -f"}
        }, "required": ["command"]});
        v.push(ToolDef { spec: ToolSpec { name: READ.into(), description: "Read a developer namespace of this device's cluster (dev-<paired computer>): get, logs, wait. Secrets show names and sizes only. Administrators only.".into(), schema: schema.clone() }, risk: Risk::Safe, untrusted: false });
        let share = json!({"type": "object", "properties": {
            "namespace": {"type": "string", "description": "the developer namespace (dev-<computer>); optional when only one exists"},
            "claim": {"type": "string", "description": "the volume claim (PVC) name"},
            "folder": {"type": "string", "description": "the folder inside the claim, like out or out/tiles"},
            "name": {"type": "string", "description": "a name for the share (optional)"},
            "this_machine_only": {"type": "boolean", "description": "serve on 127.0.0.1 only instead of a secret link on the network (default false)"},
            "hours": {"type": "integer", "description": "how long it runs: 1 to 168, default 1"}
        }, "required": ["claim", "folder"]});
        v.push(ToolDef { spec: ToolSpec { name: SHARE_STATUS.into(), description: "Show the read-only shares of volume-claim folders of developer namespaces that run now, with their addresses. Administrators only.".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: SHARE_START.into(), description: "Share a folder of a volume claim of a developer namespace read-only (a built WASM tile, a binary, a log) on a secret link, for other computers to open in a browser. It runs only while no pod writes the claim and ends when the namespace is deleted. The person approves a card that names the namespace, the claim and the folder.".into(), schema: share }, risk: Risk::Ask, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: SHARE_STOP.into(), description: "Switch one volume share off (its id from kube_share_status).".into(), schema: json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}) }, risk: Risk::Safe, untrusted: false });
        v.push(ToolDef { spec: ToolSpec { name: RUN.into(), description: "Run a kubectl command in a developer namespace of this device's cluster (apply, create, delete, run change things; get, logs, wait read). The person approves a card that names the command. No other namespace, no Secret values.".into(), schema }, risk: Risk::Ask, untrusted: false });
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if !is_ours(name) {
            return self.inner.call(name, args);
        }
        if matches!(name, SHARE_STATUS | SHARE_START | SHARE_STOP) {
            return self.share_call(name, args);
        }
        let (cmd, ns, manifest) = Self::args(args)?;
        let audit = self.audit.clone();
        let mut out = Err("no cluster".to_string());
        self.cluster.with_runner(&mut |runner| {
            let p = Prompt { dm: &self.dm, runner, policy: &self.policy, user: &self.user, audit: &*audit };
            out = text_of(if name == READ { p.run_read_only(&ns, &cmd, &manifest) } else { p.run_confirmed(&ns, &cmd, &manifest) });
        });
        out
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if !is_ours(name) {
            return self.inner.describe(name, args);
        }
        if name == SHARE_STATUS {
            return "Show the shared volume folders".into();
        }
        if name == SHARE_STOP {
            return "Switch a shared volume folder off".into();
        }
        if name == SHARE_START {
            return match share_req(args, &kubeprompt::namespaces(&self.dm)) {
                Ok(r) => format!("Share {}/{}/{} read-only", r.namespace, r.claim, r.folder),
                Err(_) => "Share a folder of a developer volume read-only".into(),
            };
        }
        match Self::args(args) {
            Ok((c, _, _)) if name == READ => format!("Read the developer namespace: kubectl {c}"),
            Ok((c, _, _)) => format!("Run in the developer namespace: kubectl {c}"),
            Err(_) => "Use kubectl in a developer namespace".into(),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if name == SHARE_START {
            return Some(match share_req(args, &kubeprompt::namespaces(&self.dm)) {
                Ok(r) => format!(
                    "The folder {} of the volume claim {} in {} will be served READ-ONLY by this device's shared-folder server {} for {} hour(s). Nobody can write, rename or delete through it. It is switched off by itself when a pod can write the claim, when the claim or the namespace is deleted, or when the time is up. Every start is written to the audit log (never the secret address).",
                    r.folder, r.claim, r.namespace, if r.local_only { "on this machine only (127.0.0.1)" } else { "behind a secret link on this network" }, if r.hours == 0 { crate::sharevol::DEFAULT_HOURS } else { r.hours }
                ),
                Err(e) => format!("Cannot share it: {e}"),
            });
        }
        if matches!(name, SHARE_STATUS | SHARE_STOP) {
            return None;
        }
        if name == RUN {
            return Some(match Self::args(args) {
                Ok((c, ns, m)) => {
                    let known = kubeprompt::namespaces(&self.dm);
                    let where_ = if !ns.is_empty() { ns } else if known.len() == 1 { known[0].clone() } else { "a developer namespace (name it with namespace)".into() };
                    format!("kubectl {c} will run in {where_}{}. Only developer namespaces of paired computers are reachable; no Secret values are shown; the command is written to the audit log.", if m.is_empty() { String::new() } else { format!(" with a manifest of {} bytes", m.len()) })
                }
                Err(e) => format!("Cannot run it: {e}"),
            });
        }
        if name == READ { None } else { self.inner.preview(name, args) }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if !is_ours(name) {
            return self.inner.refusal(name, args);
        }
        if !self.policy.manage_settings {
            return Some("Only an administrator uses kubectl in a developer namespace and shares its volumes.".into());
        }
        match name {
            SHARE_STATUS => None,
            SHARE_STOP => args.get("id").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).is_none().then(|| "say which share (its id from kube_share_status)".to_string()),
            SHARE_START => share_req(args, &kubeprompt::namespaces(&self.dm)).err(),
            _ => Self::args(args).err(),
        }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_ours(name) && self.inner.pre_approved(name)
    }
    fn approved_always(&self, name: &str) -> bool {
        !is_ours(name) && self.inner.approved_always(name)
    }
    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        if name == RUN { Some("a command that changes the cluster asks every time, whatever was allowed before".into()) } else if name == SHARE_START { Some("opening a folder of a volume to other computers is the person's choice, so it asks every time".into()) } else { self.inner.grant_blocker(name, args) }
    }
    fn grant_scope(&self, name: &str, args: &Value) -> String {
        self.inner.grant_scope(name, args)
    }
    fn unresolved_work(&self) -> Vec<String> {
        self.inner.unresolved_work()
    }
    fn begin_step(&self) {
        self.inner.begin_step()
    }
    fn should_end_run(&self) -> Option<String> {
        self.inner.should_end_run()
    }
    fn take_diagnosis(&self) -> Option<(String, String)> {
        self.inner.take_diagnosis()
    }
    fn note_external(&self, name: &str, args: &Value, ok: bool) {
        self.inner.note_external(name, args, ok)
    }
    fn take_notes(&self) -> Vec<String> {
        self.inner.take_notes()
    }
    fn jobs_running(&self) -> Vec<String> {
        self.inner.jobs_running()
    }
}
