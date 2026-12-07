//! The core-backed FIREWALL port of the WASM tile (row F-SDK-262): the app's [`FirewallPort`] over the tile's one door, `call("firewall", method, json)`. The
//! host checks the manifest's capability (`firewall`) before a call reaches the core; the core reads its own firewall engine, writes the audit lines
//! (`firewall.tile.read`, `firewall.tile.open_settings`) inside the call and changes nothing. A host that does not know the domain refuses each call and the port
//! says so in words ("The firewall state is not available now.").
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}`):
//!
//! * `facts` → `{"status": {"kind": "on" | "pending" | "off" | "off_this_boot" | "not_protected" | "unavailable", "secs_left": n, "why": "..."}, "open_rules": n,
//!   "outgoing": null | {"block_by_default", "rules", "forwards", "port_forwards"}, "last_error": null | "...", "warnings": ["..."], "blocked_recent": n}`;
//! * `open_rules` → `{}` (the audit line is written; the host that has a Settings page to show opens it, the rules change there).

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::OpenRequests;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::firewall::{FirewallPort, FwError, FwFacts, FwOutgoing, FwStatus};
use serde_json::{json, Value};

pub struct CoreFirewall<S: Source> {
    door: Shared<S>,
    /// F-SDK-3800: where a successful `open_rules` leaves its request to open Settings (the tile sends it as `Op::Open` in the next frame); none in a test that does not look.
    opens: Option<OpenRequests>,
}

impl<S: Source> CoreFirewall<S> {
    pub fn new(door: Shared<S>) -> CoreFirewall<S> {
        CoreFirewall { door, opens: None }
    }

    /// As [`CoreFirewall::new`], and a call to `open_rules` that the core accepted also queues the request to open Settings at the Firewall tab (the page decides whether the person
    /// may). A refused call queues nothing. To remove: this method and the field.
    pub fn with_open_requests(mut self, q: OpenRequests) -> CoreFirewall<S> {
        self.opens = Some(q);
        self
    }

    fn call(&mut self, method: &str) -> Result<Value, FwError> {
        let v = self.door.call("firewall", method, &json!({})).map_err(|_| FwError::Unavailable)?;
        if v.get("error").is_some() {
            return Err(FwError::Unavailable);
        }
        Ok(v)
    }
}

fn num(v: &Value, k: &str) -> usize {
    v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize
}

fn status_of(v: &Value) -> FwStatus {
    let why = v.get("why").and_then(Value::as_str).unwrap_or("").to_string();
    match v.get("kind").and_then(Value::as_str).unwrap_or("") {
        "on" => FwStatus::On,
        "pending" => FwStatus::Pending { secs_left: v.get("secs_left").and_then(Value::as_i64).unwrap_or(0) },
        "off" => FwStatus::Off,
        "off_this_boot" => FwStatus::OffThisBoot,
        "not_protected" => FwStatus::NotProtected(why),
        _ => FwStatus::Unavailable(why),
    }
}

impl<S: Source> FirewallPort for CoreFirewall<S> {
    fn facts(&mut self) -> Result<FwFacts, FwError> {
        let v = self.call("facts")?;
        let outgoing = v.get("outgoing").filter(|o| o.is_object()).map(|o| FwOutgoing {
            block_by_default: o.get("block_by_default").and_then(Value::as_bool).unwrap_or(false),
            rules: num(o, "rules"),
            forwards: num(o, "forwards"),
            port_forwards: num(o, "port_forwards"),
        });
        Ok(FwFacts {
            status: status_of(v.get("status").unwrap_or(&Value::Null)),
            open_rules: num(&v, "open_rules"),
            outgoing,
            last_error: v.get("last_error").and_then(Value::as_str).map(str::to_string),
            warnings: v.get("warnings").and_then(Value::as_array).map(|a| a.iter().filter_map(|w| w.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            blocked_recent: num(&v, "blocked_recent"),
        })
    }

    fn open_rules(&mut self) -> Result<(), FwError> {
        self.call("open_rules")?;
        if let Some(q) = &self.opens {
            q.push("settings", "tab:firewall");
        }
        Ok(())
    }
}
