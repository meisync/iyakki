//! `iyakki dev setup`: the Store's Setup items (F-DEVMODE-47), run and repaired through the core.
//!
//! The verbs `list`, `status ITEM`, `install ITEM`, `log ITEM`, `stop ITEM` and `repair ITEM` use the very jobs a person's click in the Store
//! starts ([`crate::quickinstall::start`], workspace `iyakki-install`), so the jobs list, the progress beside the clock and the log are the
//! same ones. The jobs belong to the account of the paired computer. Reading (`list`, `status`, `log`) needs the `debug` scope, changing
//! (`install`, `stop`, `repair`) the `config` scope, an administrator account, and the person's approval on the device's own screen (the
//! `setup` card of [`super::grants`]) for `install` and `repair`. The dev shell stays unprivileged: everything privileged is done by the
//! installer job the core starts (for the NVIDIA GPU driver, its own privileged route to the cluster's containerd).
//!
//! The chat tools `setup_status` (free), `setup_install` and `setup_repair` (ask) are in [`super::setuptools`] and use the same functions.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::jobs::Jobs;
use crate::quickinstall::{self as qi, Item};

/// Items that cannot be started from here: the restricted firmware packs and the hardware firmware (the person accepts a vendor licence in
/// the Store's form first) and the Mac pieces that read the person's own files.
pub fn refusal(item: Item) -> Option<String> {
    if !item.runs_as_job() || item == Item::MacFirmware {
        return Some(format!("{} needs the person's own choices in the Store (a vendor licence or a source), so it cannot be started from here; open it in the Store on the device", item.title()));
    }
    None
}

/// An item by its id (`gpu-nvidia`, `k3s`, ...).
pub fn parse_item(s: &str) -> Result<Item, String> {
    Item::parse(s).ok_or_else(|| format!("{s:?} is not a Setup item: see `iyakki dev setup list`"))
}

fn jobs(data: &Path) -> Jobs {
    Jobs::new(&data.join("jobs"))
}

fn newest_job(data: &Path, owner: &str, item: Item) -> Option<crate::jobs::Job> {
    let mut v: Vec<_> = jobs(data).visible(owner, qi::WORKSPACE).into_iter().filter(|j| qi::item_of(j) == Some(item)).collect();
    v.sort_by_key(|j| std::cmp::Reverse(j.started_ms));
    v.into_iter().next()
}

fn state_word(j: &crate::jobs::Job) -> String {
    use crate::jobs::State;
    match &j.state {
        State::Running => "running".into(),
        State::Succeeded => "finished".into(),
        State::Failed(c) => format!("failed (exit {c})"),
        State::Stopped => "stopped".into(),
        State::Lost => "lost".into(),
    }
}

/// One item's state: installed (the marker), the newest job (the same one the Store shows) and the last failure.
pub fn status(data: &Path, owner: &str, item: Item) -> Value {
    let job = newest_job(data, owner, item);
    json!({
        "item": item.id(),
        "title": item.title(),
        "installed": qi::marked(data, item),
        "can_start": refusal(item).is_none(),
        "job": job.as_ref().map(|j| json!({"id": j.id, "label": j.label, "state": state_word(j), "progress": j.progress, "last_line": j.last_line})),
        "last_failure": qi::last_failure(data, item).map(|(_, why)| why),
        // the card's firmware the kernel still cannot load, with the click that gets it (KI-45501); null when it has what it asked for
        "firmware": if item == Item::GpuNvidia { crate::gpu_steps::nvidia_firmware_note(Path::new("/"), data, &iyakki_core_local::starters::dmesg()) } else { None },
    })
}

/// Every item that can be set up from here, with its state.
pub fn list(data: &Path, owner: &str) -> Value {
    Value::Array(Item::ALL.into_iter().filter(|i| refusal(*i).is_none()).map(|i| status(data, owner, i)).collect())
}

/// A line per item for the person and for the chat.
pub fn list_text(v: &Value) -> String {
    v.as_array().map(|a| a.iter().map(status_line).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

pub fn status_line(v: &Value) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let now = match v["job"]["state"].as_str() {
        Some("running") => format!("running: {}", v["job"]["last_line"].as_str().unwrap_or("")),
        Some(st) if v["installed"].is_null() => format!("last job {st}"),
        _ => String::new(),
    };
    let base = if v["installed"].is_null() { "not installed".to_string() } else { format!("installed ({})", s("installed")) };
    let fail = v["last_failure"].as_str().map(|f| format!("; last attempt failed: {f}")).unwrap_or_default();
    let firmware = v["firmware"].as_str().map(|f| format!("; {f}")).unwrap_or_default();
    format!("{} ({}): {}{}{}{}", s("item"), s("title"), base, if now.is_empty() { String::new() } else { format!("; {now}") }, fail, firmware)
}

/// This program on this data folder: the program every installer job runs (`iyakki quick-install ...`).
pub fn this_launch(data: &Path) -> Result<qi::Launch, String> {
    qi::Launch::this_program(data)
}

/// Start the jobs a click on Install starts (the item and what it needs first). The job ids.
pub fn install(data: &Path, owner: &str, item: Item, launch: &qi::Launch) -> Result<Value, String> {
    if let Some(r) = refusal(item) {
        return Err(r);
    }
    let started = qi::start(&jobs(data), owner, item, &|i| qi::marked(data, i).is_some(), launch)?;
    Ok(json!({"item": item.id(), "started": started.iter().map(|j| json!({"id": j.id, "label": j.label})).collect::<Vec<_>>(),
        "message": if started.is_empty() { format!("{} needs nothing more", item.title()) } else { format!("started {}; follow it with `iyakki dev setup log {}`", started.iter().map(|j| j.label.clone()).collect::<Vec<_>>().join(", then "), item.id()) }}))
}

/// Repair: the NVIDIA GPU driver reads the device plugin pod and runs the recovery (a job, `--repair`); another item runs its install steps
/// again (they are safe to repeat).
pub fn repair(data: &Path, owner: &str, item: Item, launch: &qi::Launch) -> Result<Value, String> {
    if item != Item::GpuNvidia {
        return install(data, owner, item, launch);
    }
    let j = qi::start_repair(&jobs(data), owner, item, launch)?;
    Ok(json!({"item": item.id(), "started": [{"id": j.id, "label": j.label}], "message": format!("started {}; follow it with `iyakki dev setup log {}`", j.label, item.id())}))
}

/// The tail of the newest job's log (the log the Store shows).
pub fn log(data: &Path, owner: &str, item: Item, lines: usize) -> Result<String, String> {
    let j = newest_job(data, owner, item).ok_or_else(|| format!("no job of {} yet", item.title()))?;
    jobs(data).tail(owner, &j.id, lines)
}

/// Stop the running job of an item.
pub fn stop(data: &Path, owner: &str, item: Item) -> Result<Value, String> {
    let j = newest_job(data, owner, item).filter(|j| j.running()).ok_or_else(|| format!("{} is not being set up now", item.title()))?;
    jobs(data).stop(owner, &j.id, Duration::from_secs(5))?;
    Ok(json!({"item": item.id(), "stopped": j.id, "message": format!("stopped {}", j.label)}))
}
