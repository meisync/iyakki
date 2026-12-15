//! Chat tools for Settings -> System -> Host name (F-NAME): `host_name_status` (free) says the name now, the name kept for the next starts and whether a
//! boot option fixes it; `host_name_set` (asks every time, administrators) changes it, the same way the page's Apply now does: the name is checked, kept in
//! `system.conf` and applied to the running system. A name fixed by `iyakki.hostname=` on the kernel command line is not changed.

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_shared::settingstools::{Entry};
use iyakki_shared::settingstools::{no_args};
use super::chat_settings::Env;
use serde_json::{json, Value};

pub const TOOLS: [&str; 2] = ["host_name_status", "host_name_set"];

pub const PROMPT_RULE: &str = "\nCOMPUTER NAME (Settings -> System -> Host name): host_name_status (free) says the name the computer has now, the name kept for the next starts and whether a boot option fixes it; host_name_set (administrators; asks every time) changes it: lower-case letters a-z, digits and '-', up to 63 characters, not starting or ending with '-'. It is kept for the next starts and used at once. A name fixed by the boot option iyakki.hostname cannot be changed here.";

/// Where the name lives and how it is applied: the real machine, or a fake in a test.
#[derive(Clone)]
pub struct Panel {
    pub conf: PathBuf,
    pub etc: PathBuf,
    pub cmdline: Arc<dyn Fn() -> String + Send + Sync>,
    pub current: Arc<dyn Fn() -> String + Send + Sync>,
    pub apply: Arc<dyn Fn(&str, &std::path::Path) -> Result<(), String> + Send + Sync>,
}

impl Panel {
    pub fn real() -> Panel {
        Panel {
            conf: crate::hostname::CONF_PATH.into(),
            etc: "/etc/hostname".into(),
            cmdline: Arc::new(String::new),
            current: Arc::new(|| crate::hostname::current("iyakki")),
            apply: Arc::new(|n, p| crate::hostname::apply(n, p)),
        }
    }
}

pub fn describe(p: &Panel) -> String {
    let now = (p.current)();
    let mut s = format!("The computer is called {now}.");
    match crate::hostname::saved(&p.conf) {
        Some(n) if n != now => s += &format!(" Kept for the next starts: {n}."),
        Some(_) => s += " It is kept for the next starts.",
        None => s += " No name is kept for the next starts (the installer's name or the default is used).",
    }
    if let Some(n) = crate::hostname::locked_by(&(p.cmdline)()) {
        s += &format!(" The boot option iyakki.hostname={n} fixes the name: it cannot be changed here.");
    }
    s
}

pub fn wanted(a: &Value) -> Result<String, String> {
    crate::hostname::check(a.get("name").and_then(Value::as_str).ok_or("say `name`, the new host name")?)
}

/// The tools over this machine: the kernel command line (a boot option may fix the name) is asked of the core's host facts.
pub fn entries(env: &Env, core: Arc<dyn iyakki_core_api::Core>) -> Vec<Entry> {
    let mut panel = Panel::real();
    panel.cmdline = Arc::new(move || core.host().cmdline());
    entries_with(env, panel)
}

pub fn entries_with(env: &Env, panel: Panel) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let p = panel.clone();
        v.push(Entry::read("HostName", "host_name_status", "Show the host name of this computer now, the name kept for the next starts, and whether a boot option fixes it.", no_args(), move |_| Ok(describe(&p))));
    }
    {
        let (p, p2, p3, e) = (panel.clone(), panel.clone(), panel, env.clone());
        let schema = json!({"type": "object", "required": ["name"], "properties": {"name": {"type": "string", "description": "The new host name: lower-case letters a-z, digits and '-', up to 63 characters."}}});
        v.push(
            Entry::change("HostName", "host_name_set", "Change the host name of this computer (kept for the next starts and used at once). The person approves a card first.", schema, |a| format!("Rename this computer to {}", a.get("name").and_then(Value::as_str).unwrap_or("?")), move |a| {
                let name = wanted(a)?;
                if let Some(n) = crate::hostname::locked_by(&(p.cmdline)()) {
                    return Err(format!("the name is fixed by the boot option iyakki.hostname={n}; edit the boot entry to change it"));
                }
                crate::hostname::save(&p.conf, &name).map_err(|e| format!("could not keep the name: {e}"))?;
                e.audit("hostname.apply", &name);
                (p.apply)(&name, &p.etc).map_err(|e| format!("kept for the next starts, but not applied now: {e}"))?;
                Ok(format!("The computer is now called {name}, and the name is kept for the next starts."))
            })
            .admin()
            .with_preview(move |a| format!("Now: {}\nAfter: {}", (p2.current)(), wanted(a).unwrap_or_default()))
            .with_refusal(move |a| wanted(a).err().or_else(|| crate::hostname::locked_by(&(p3.cmdline)()).map(|n| format!("the name is fixed by the boot option iyakki.hostname={n}")))),
        );
    }
    v
}

