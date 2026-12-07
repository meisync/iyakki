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
