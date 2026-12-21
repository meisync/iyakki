//! The chat tools of the Store's Setup items (F-DEVMODE-47; everything reachable by chat); served by [`super::restarttools::RestartTools`] like the
//! other developer-mode tools, so the tool chain needs no new entry. They use [`super::setup`], the same jobs a click in the Store starts.
//!
//! * `setup_status` (free): every Setup item with whether it is installed and what its newest job says, or one item (`item`).
//! * `setup_install` (asks, administrators): start the install of one item (and what it needs first), as the Store's Install button does.
//! * `setup_repair` (asks, administrators): repair one item; for the NVIDIA GPU driver it reads the device plugin pod and, on `exec format error`,
//!   removes the cached image from the cluster's containerd once and pulls it again.
//!
//! Audit: `devmode.setup.install` and `devmode.setup.repair` with the item's id, never anything else.

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};

use super::setup;
use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const STATUS: &str = "setup_status";
pub const INSTALL: &str = "setup_install";
pub const REPAIR: &str = "setup_repair";

pub fn is_ours(n: &str) -> bool {
    matches!(n, STATUS | INSTALL | REPAIR)
}

pub fn defs() -> Vec<ToolDef> {
    let item = json!({"type": "string", "description": "the Setup item's id, for example gpu-nvidia, k3s, lemonade (see setup_status)"});
    vec![
        ToolDef { spec: ToolSpec { name: STATUS.into(), description: "Show the Store's Setup items: installed or not, what the newest install job says, the last failure. Give item for one item.".into(), schema: json!({"type": "object", "properties": {"item": item}}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: INSTALL.into(), description: "Start the install of one Setup item (and what it needs first), exactly as the Store's Install button does. Its progress and log are the Store's. Administrators only.".into(), schema: json!({"type": "object", "properties": {"item": item}, "required": ["item"]}) }, risk: Risk::Ask, untrusted: false },
        ToolDef { spec: ToolSpec { name: REPAIR.into(), description: "Repair one Setup item. For gpu-nvidia: read the NVIDIA device plugin pod, and on `exec format error` remove the cached image from the cluster's containerd once and pull it again. Other items run their install steps again. Administrators only.".into(), schema: json!({"type": "object", "properties": {"item": item}, "required": ["item"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn item(args: &Value) -> Result<crate::quickinstall::Item, String> {
    let s = args.get("item").and_then(Value::as_str).unwrap_or("").trim();
    if s.is_empty() {
        return Err("say which Setup item (its id from setup_status)".into());
    }
    setup::parse_item(s)
}

pub fn refusal(policy: &Policy, name: &str, args: &Value) -> Option<String> {
    if name == STATUS {
        return match args.get("item").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => setup::parse_item(s.trim()).err(),
            _ => None,
        };
    }
    if !policy.manage_settings {
        return Some("Only an administrator may install or repair software for the whole machine.".into());
    }
    match item(args) {
        Err(e) => Some(e),
        Ok(i) => setup::refusal(i),
    }
}

pub fn describe(name: &str, args: &Value) -> String {
    let who = item(args).map(|i| i.title().to_string()).unwrap_or_else(|_| "a Setup item".into());
    match name {
        STATUS => "Show the Store's Setup items".into(),
        INSTALL => format!("Install {who} (Store Setup)"),
        _ => format!("Repair {who} (Store Setup)"),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    match name {
        STATUS => None,
        INSTALL => Some(match item(args) {
            Ok(i) => format!("Start the install of {} (and what it needs first). Vendor downloads are fetched from the vendor now; the Store shows the progress and the log.", i.title()),
            Err(e) => format!("Cannot install: {e}"),
        }),
        _ => Some(match item(args) {
            Ok(i) if i == crate::quickinstall::Item::GpuNvidia => "Read the NVIDIA device plugin pod; if its image is damaged (`exec format error`) remove the cached copy from the cluster's containerd once and pull it again, then wait for the node to report the GPU.".to_string(),
            Ok(i) => format!("Run the install steps of {} again.", i.title()),
            Err(e) => format!("Cannot repair: {e}"),
        }),
    }
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &(dyn Fn(&str, &str) + Send + Sync), name: &str, args: &Value) -> Result<String, String> {
    if let Some(why) = refusal(policy, name, args) {
        return Err(why);
    }
    let data = dm.data_dir();
    match name {
        STATUS => match args.get("item").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            Some(s) => Ok(setup::status_line(&setup::status(data, user, setup::parse_item(s.trim())?))),
            None => Ok(setup::list_text(&setup::list(data, user))),
        },
        INSTALL => {
            let i = item(args)?;
            let v = setup::install(data, user, i, &setup::this_launch(data)?)?;
            audit("devmode.setup.install", &format!("{} (chat)", i.id()));
            Ok(v["message"].as_str().unwrap_or("started").to_string())
        }
        _ => {
            let i = item(args)?;
            let v = setup::repair(data, user, i, &setup::this_launch(data)?)?;
            audit("devmode.setup.repair", &format!("{} (chat)", i.id()));
            Ok(v["message"].as_str().unwrap_or("started").to_string())
        }
    }
}
