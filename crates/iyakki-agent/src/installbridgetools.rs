//! The assistant's tools for the install and startup bridge (F-INST-35, F-INST-36; plan docs/development/INSTALL-BRIDGE-PLAN.md):
//! `install_status` and `install_tree` are free; `install_start` (queue an install or a start-up job, with the jobs it needs) and
//! `install_cancel` ask every time, also through the external-agent bridge (KI-36400). The bridge itself lives in the core
//! (`iyakki_core::installbridge_svc::InstallBridge`); the core connects it with [`connect`]. No real installer runs on it yet.

use std::sync::{Arc, OnceLock, RwLock};

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;

pub const STATUS_TOOL: &str = "install_status";
pub const TREE_TOOL: &str = "install_tree";
pub const START_TOOL: &str = "install_start";
pub const CANCEL_TOOL: &str = "install_cancel";

pub fn is_install_tool(n: &str) -> bool {
    [STATUS_TOOL, TREE_TOOL, START_TOOL, CANCEL_TOOL].contains(&n)
}

/// The tools that change something: they ask every time, in every approval mode and through an external agent.
pub fn is_ask_always_install_tool(n: &str) -> bool {
    n == START_TOOL || n == CANCEL_TOOL
}

/// One job a person (or the assistant on their behalf) asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartRequest {
    pub id: String,
    pub title: String,
    pub start: bool,
    pub steps: Vec<String>,
    pub needs: Vec<String>,
}

pub trait Backend: Send + Sync {
    fn status(&self) -> String;
    fn tree(&self) -> String;
    fn start(&self, who: &str, req: &StartRequest) -> Result<String, String>;
    fn cancel(&self, who: &str, id: &str) -> Result<String, String>;
}

fn slot() -> &'static RwLock<Option<Arc<dyn Backend>>> {
    static SLOT: OnceLock<RwLock<Option<Arc<dyn Backend>>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(None))
}

/// The core hands over its bridge once, at start.
pub fn connect(b: Arc<dyn Backend>) {
    *slot().write().unwrap_or_else(|e| e.into_inner()) = Some(b);
}

/// The backend that reaches the connected bridge; before the core connects one it says so in words.
pub struct SlotBackend;

const NOT_RUNNING: &str = "The install bridge is not running in this core.";

fn connected() -> Result<Arc<dyn Backend>, String> {
    slot().read().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| NOT_RUNNING.to_string())
}

impl Backend for SlotBackend {
    fn status(&self) -> String {
        connected().map_or_else(|e| e, |b| b.status())
    }
    fn tree(&self) -> String {
        connected().map_or_else(|e| e, |b| b.tree())
    }
    fn start(&self, who: &str, r: &StartRequest) -> Result<String, String> {
        connected()?.start(who, r)
    }
    fn cancel(&self, who: &str, id: &str) -> Result<String, String> {
        connected()?.cancel(who, id)
    }
}

pub struct InstallTools {
    inner: Arc<dyn Tools>,
    backend: Arc<dyn Backend>,
    user: String,
}

const MAX_STEPS: usize = 20;

fn job_id(args: &Value) -> Result<String, String> {
    let id = args.get("id").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).ok_or("say which job: id")?;
    if id.len() > 64 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-') {
        return Err(format!("`{id}` is not a job id: use lower-case letters, digits, '.', '_' or '-', at most 64"));
    }
    Ok(id.to_string())
}

fn words(args: &Value, key: &str, max: usize, required: bool) -> Result<Vec<String>, String> {
    let Some(v) = args.get(key) else {
        return if required { Err(format!("`{key}` is needed: a list of words")) } else { Ok(vec![]) };
    };
    let list = v.as_array().ok_or_else(|| format!("`{key}` must be a list"))?;
    if list.len() > max {
        return Err(format!("`{key}` has {} entries, at most {max}", list.len()));
    }
    let out = list.iter().map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 80).map(String::from).ok_or_else(|| format!("each entry of `{key}` must be a short text"))).collect::<Result<Vec<_>, _>>()?;
    if required && out.is_empty() {
        return Err(format!("`{key}` must name at least one"));
    }
    Ok(out)
}

fn parse_start(args: &Value) -> Result<StartRequest, String> {
    let id = job_id(args)?;
    let title = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&id).chars().take(80).collect();
    let start = match args.get("kind").and_then(Value::as_str) {
        None | Some("install") => false,
        Some("start") => true,
        Some(k) => return Err(format!("kind `{k}` is not install or start")),
    };
    let steps = words(args, "steps", MAX_STEPS, true)?;
    let needs = words(args, "needs", 20, false)?;
    for n in &needs {
        job_id(&json!({"id": n}))?;
    }
    Ok(StartRequest { id, title, start, steps, needs })
}

impl InstallTools {
    pub fn new(inner: Arc<dyn Tools>, backend: Arc<dyn Backend>, user: &str) -> InstallTools {
        InstallTools { inner, backend, user: user.into() }
    }

    fn card(&self, name: &str, args: &Value) -> Result<String, String> {
        if name == START_TOOL {
            let r = parse_start(args)?;
            let after = if r.needs.is_empty() { String::new() } else { format!(", after {}", r.needs.join(", ")) };
            Ok(format!("Queue the {} of {} ({}) in {} step{}{}.", if r.start { "start-up" } else { "install" }, r.title, r.id, r.steps.len(), if r.steps.len() == 1 { "" } else { "s" }, after))
        } else {
            Ok(format!("Cancel the install or start-up job {}. Jobs that need it are stopped too.", job_id(args)?))
        }
    }
}

impl Tools for InstallTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }

    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_install_tool(&d.spec.name));
        let def = |name: &str, d: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: d.into(), schema }, risk, untrusted: false };
        v.push(def(STATUS_TOOL, "List the install and start-up jobs: state, step n of m and percent.", json!({"type": "object", "properties": {}}), Risk::Safe));
        v.push(def(TREE_TOOL, "Show the install and start-up jobs as a tree: each job with the jobs it needs below it.", json!({"type": "object", "properties": {}}), Risk::Safe));
        v.push(def(START_TOOL, "Queue an install or start-up job with its steps and the job ids it needs (they must be queued first). Asks first.", json!({"type": "object", "properties": {"id": {"type": "string"}, "title": {"type": "string"}, "kind": {"type": "string", "enum": ["install", "start"]}, "steps": {"type": "array", "items": {"type": "string"}}, "needs": {"type": "array", "items": {"type": "string"}}}, "required": ["id", "steps"]}), Risk::Ask));
        v.push(def(CANCEL_TOOL, "Cancel a queued or running install or start-up job; the jobs that need it are stopped. Asks first.", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Ask));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            STATUS_TOOL => Ok(self.backend.status()),
            TREE_TOOL => Ok(self.backend.tree()),
            START_TOOL => self.backend.start(&self.user, &parse_start(args)?),
            CANCEL_TOOL => self.backend.cancel(&self.user, &job_id(args)?),
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match name {
            STATUS_TOOL => "Look at the install and start-up jobs".into(),
            TREE_TOOL => "Look at the tree of install and start-up jobs".into(),
            START_TOOL | CANCEL_TOOL => self.card(name, args).unwrap_or_else(|e| format!("{name} (invalid: {e})")),
            _ => self.inner.describe(name, args),
        }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            START_TOOL | CANCEL_TOOL => self.card(name, args).err(),
            STATUS_TOOL | TREE_TOOL => None,
            _ => self.inner.refusal(name, args),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            START_TOOL | CANCEL_TOOL => self.card(name, args).ok(),
            STATUS_TOOL | TREE_TOOL => None,
            _ => self.inner.preview(name, args),
        }
    }

    fn pre_approved(&self, name: &str) -> bool {
        self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        self.inner.approved_always(name)
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        self.inner.grant_blocker(name, args)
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
