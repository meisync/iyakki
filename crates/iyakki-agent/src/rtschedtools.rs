//! The lead assistant's tools for the core's real-time tasks (`iyakki_core_local::rtsched`): `core_pin_status` is free and says which
//! tasks run on which core; `core_pin_set` moves a task to another core, asks the person every time, and is refused for anyone who is not an
//! administrator. The audit line of a move names the action only (no task name, no core).

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use iyakki_core_local::rtsched::{run_tool, tool_specs, RealSched, RtTasks, SchedSys};

pub const STATUS_TOOL: &str = "core_pin_status";
pub const SET_TOOL: &str = "core_pin_set";

pub fn is_rt_tool(n: &str) -> bool {
    n == STATUS_TOOL || n == SET_TOOL
}

/// The core's real-time tasks, one set for the whole core (the kernel calls are the real ones).
pub fn shared_tasks() -> Arc<Mutex<RtTasks<RealSched>>> {
    static TASKS: OnceLock<Arc<Mutex<RtTasks<RealSched>>>> = OnceLock::new();
    TASKS.get_or_init(|| Arc::new(Mutex::new(RtTasks::new(Arc::new(RealSched))))).clone()
}

pub struct RtTools<S: SchedSys> {
    inner: Arc<dyn Tools>,
    tasks: Arc<Mutex<RtTasks<S>>>,
    is_admin: bool,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl<S: SchedSys> RtTools<S> {
    pub fn new(inner: Arc<dyn Tools>, tasks: Arc<Mutex<RtTasks<S>>>, is_admin: bool, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> RtTools<S> {
        RtTools { inner, tasks, is_admin, audit }
    }
}

impl<S: SchedSys> Tools for RtTools<S> {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }

    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_rt_tool(&d.spec.name));
        for (name, desc, schema, ask) in tool_specs() {
            let schema: Value = serde_json::from_str(schema).expect("the core's tool schema is JSON");
            v.push(ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk: if ask { Risk::Ask } else { Risk::Safe }, untrusted: false });
        }
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if !is_rt_tool(name) {
            return self.inner.call(name, args);
        }
        if name == SET_TOOL {
            // the audit line names the action only
            (self.audit)(SET_TOOL, "");
        }
        let mut tasks = self.tasks.lock().map_err(|_| "the core's real-time tasks are unavailable".to_string())?;
        run_tool(&mut tasks, name, &args.to_string(), self.is_admin)
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if name != SET_TOOL {
            return self.inner.describe(name, args);
        }
        let task = args.get("task").and_then(Value::as_str).unwrap_or("?");
        let cpu = args.get("cpu").and_then(Value::as_u64).map(|c| c.to_string()).unwrap_or_else(|| "?".into());
        format!("Move real-time task {task} to core {cpu}.")
    }
}
