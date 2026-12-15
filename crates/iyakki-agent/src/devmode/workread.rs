//! What `iyakki dev work` reads (F-DEV-20, the read half): the fleet's work as the master sees it, as plain JSON. A computer that is not the work master has
//! nothing to read and says so in words. The real reader asks this computer's fleet hub; the tests give the routes a fake.

use std::path::PathBuf;

use serde_json::Value;

use crate::fleet_hub::Hub;

/// The words a computer that is not the work master answers with.
pub const NOT_MASTER: &str = "This computer is not the fleet's work master: ask the master.";

/// The reads of the fleet's work. Each answer is JSON the command line writes in plain lines; none holds a secret (names, numbers and words).
pub trait WorkRead: Send + Sync {
    /// One item by id.
    fn status(&self, id: &str) -> Result<Value, String>;
    /// The counts by state, what waits for a person, what is blocked, the hosts, the plans and the limits.
    fn digest(&self) -> Result<Value, String>;
    /// The changes since a cursor (at most `max` events) and the cursor to ask for next.
    fn watch(&self, since: u64, max: usize) -> Result<Value, String>;
}

/// The reader over this computer's fleet hub. A computer in no fleet has no hub on disk and stays as it was: asking makes nothing.
pub struct HubWorkRead {
    dir: PathBuf,
}

impl HubWorkRead {
    pub fn new(dir: PathBuf) -> HubWorkRead {
        HubWorkRead { dir }
    }

    fn hub(&self) -> Result<std::sync::Arc<Hub>, String> {
        let h = Hub::open_if_present(&self.dir).ok_or_else(|| NOT_MASTER.to_string())?;
        if h.is_work_master() {
            Ok(h)
        } else {
            Err(NOT_MASTER.to_string())
        }
    }
}

fn json<T: serde::Serialize>(v: &T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

impl WorkRead for HubWorkRead {
    fn status(&self, id: &str) -> Result<Value, String> {
        json(&self.hub()?.work_status(id)?)
    }
    fn digest(&self) -> Result<Value, String> {
        json(&self.hub()?.work_digest(None)?)
    }
    fn watch(&self, since: u64, max: usize) -> Result<Value, String> {
        json(&self.hub()?.work_watch(since, max)?)
    }
}

/// The changes of the fleet's work (F-DEV-21): what `iyakki dev work assign|cancel|pause|resume|plan|kill` asks for, under the `work` scope. Each answer is the
/// words the person reads (or, for `assign` and `plan_propose`, the id that was made); none holds a secret.
pub trait WorkAct: Send + Sync {
    /// Give the master a work item from a spec (the JSON of the file); returns the item's id.
    fn assign(&self, spec: &Value) -> Result<String, String>;
    fn cancel(&self, id: &str) -> Result<String, String>;
    /// Hold an item back (`on`) or let it go again.
    fn pause(&self, id: &str, on: bool) -> Result<String, String>;
    /// Draw a plan from a file's JSON (title, steps); returns the plan's id.
    fn plan_propose(&self, plan: &Value) -> Result<String, String>;
    fn plan_accept(&self, id: &str) -> Result<String, String>;
    fn plan_reject(&self, id: &str) -> Result<String, String>;
    /// The kill switch: on stops everything, off hands work out again.
    fn kill(&self, on: bool) -> Result<String, String>;
}

/// The changer over this computer's fleet hub. The `work` scope an administrator granted on the device is the standing approval for what a paired
/// computer asks here, so nothing is asked again; each change is audited by the hub itself (item ids and counts, never words of the spec).
pub struct HubWorkAct {
    dir: PathBuf,
}

impl HubWorkAct {
    pub fn new(dir: PathBuf) -> HubWorkAct {
        HubWorkAct { dir }
    }

    fn hub(&self) -> Result<std::sync::Arc<Hub>, String> {
        let h = Hub::open_if_present(&self.dir).ok_or_else(|| NOT_MASTER.to_string())?;
        if h.is_work_master() {
            Ok(h)
        } else {
            Err(NOT_MASTER.to_string())
        }
    }
}

impl WorkAct for HubWorkAct {
    fn assign(&self, spec: &Value) -> Result<String, String> {
        let hub = self.hub()?;
        let s = crate::fleettools::spec_from_json(spec)?;
        let text = |k: &str| spec.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
        let to = text("to");
        let fid = hub.fleet_id(&text("fleet"))?;
        let member = if to.is_empty() { None } else { Some(hub.work_member(&fid, &to)?) };
        hub.work_assign_to(&fid, s, member)
    }
    fn cancel(&self, id: &str) -> Result<String, String> {
        self.hub()?.work_cancel(id)?;
        Ok(format!("Cancelled {id}; the computer running it is told to stop."))
    }
    fn pause(&self, id: &str, on: bool) -> Result<String, String> {
        self.hub()?.work_pause(id, on)?;
        Ok(if on { format!("{id} is held back.") } else { format!("{id} may go again.") })
    }
    fn plan_propose(&self, plan: &Value) -> Result<String, String> {
        let hub = self.hub()?;
        let steps = crate::fleettools::parse_plan_steps(plan)?;
        let id = plan.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let id = match id {
            Some(i) => i,
            None => format!("plan-{}", crate::cloudkeys::hex(&crate::cloudkeys::random::<4>()?)),
        };
        hub.work_plan_propose(&id, plan.get("title").and_then(Value::as_str).unwrap_or(""), &steps)?;
        Ok(id)
    }
    fn plan_accept(&self, id: &str) -> Result<String, String> {
        self.hub()?.work_plan_accept(id)
    }
    fn plan_reject(&self, id: &str) -> Result<String, String> {
        self.hub()?.work_plan_reject(id)
    }
    fn kill(&self, on: bool) -> Result<String, String> {
        self.hub()?.work_kill(on)
    }
}
