//! The assistant's tools for the remote client modes (F-SDK-1424, F-SDK-1422; docs/development/REMOTE-CLIENT-MODES-PLAN.md sections 3 and 7). All of it is
//! EXPERIMENTAL and off by default, and every answer says so.
//!
//! * `remote_mode_status` (free): the three modes, which are ready and why not, the machine default, the person's own choice, the last fallback.
//! * `remote_mode_set` (asks): `mode` is `frame`, `pixel`, `browser` or `default`; `scope` is `me` (the person's own sign-ins, the default) or `machine`
//!   (the default of the machine: administrators only, and a HARD card every time that no session grant covers: `iyakki_shared::toolpolicy::hard_ask`).
//!   Audited as `remote.mode.set` with the old and the new value by the book.
//! * `remote_frame_open` (asks): opens a frame on an address for this person (mode 1) and says what it shows; the person then looks at it at `/frame/`.
//!   A private or local address is refused with the code `frame_private_host`.
//! * `remote_frame_allow_host` (asks, hard, administrators): lets frames fetch one private or local host, or takes it back (`on=false`).
//!
//! The choices are the core's: the file `remote-modes.json` and the table of frames are read and written through `iyakki_shared::remotemodes` and
//! `iyakki_remoteframe`, the same objects the Settings page, `/modes` and `/frame/` use.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use iyakki_shared::remotemodes::{Mode, ModeBook, ModeEnv, ModeStatus, Readiness, EXPERIMENTAL};

pub const STATUS_TOOL: &str = "remote_mode_status";
pub const SET_TOOL: &str = "remote_mode_set";
pub const FRAME_OPEN_TOOL: &str = "remote_frame_open";
pub const ALLOW_TOOL: &str = "remote_frame_allow_host";

pub fn is_remote_mode_tool(n: &str) -> bool {
    [STATUS_TOOL, SET_TOOL, FRAME_OPEN_TOOL, ALLOW_TOOL].contains(&n)
}

/// What the tools need from the machine (a fake in tests).
pub trait Backend: Send + Sync {
    fn status(&self) -> ModeStatus;
    /// `machine`: the machine default (administrators only).
    fn set(&self, machine: bool, mode: Option<Mode>) -> Result<ModeStatus, String>;
    fn is_admin(&self) -> bool;
    fn frame_open(&self, address: &str) -> Result<String, String>;
    fn allow_host(&self, host: &str, on: bool) -> Result<String, String>;
}

pub struct RemoteModeTools {
    inner: Arc<dyn Tools>,
    backend: Arc<dyn Backend>,
}

fn word(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

impl RemoteModeTools {
    pub fn new(inner: Arc<dyn Tools>, backend: Arc<dyn Backend>) -> RemoteModeTools {
        RemoteModeTools { inner, backend }
    }

    /// `(machine scope, the mode or None for "default")`.
    fn set_args(args: &Value) -> Result<(bool, Option<Mode>), String> {
        let machine = match word(args, "scope").as_str() {
            "" | "me" | "person" => false,
            "machine" => true,
            other => return Err(format!("scope is `me` or `machine`, not `{other}`")),
        };
        let m = word(args, "mode");
        if m == "default" {
            if machine {
                return Err("the machine default is one of frame, pixel or browser; `default` is for your own choice (it goes back to the machine's)".into());
            }
            return Ok((false, None));
        }
        let mode = Mode::parse(&m).ok_or_else(|| "say the mode: frame, pixel, browser (or default, for your own choice)".to_string())?;
        Ok((machine, Some(mode)))
    }
}

impl Tools for RemoteModeTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }

    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_remote_mode_tool(&d.spec.name));
        let ask = |name: &str, desc: &str, schema: Value| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk: Risk::Ask, untrusted: false };
        v.push(ToolDef { spec: ToolSpec { name: STATUS_TOOL.into(), description: format!("Show the remote client modes ({EXPERIMENTAL}): the frame, the screen picture and my own browser, which are ready and why not, the machine's default, the person's own choice and the last fallback. Changes nothing."), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false });
        v.push(ask(SET_TOOL, "Choose the remote client mode (experimental): which way a browser on another computer shows this machine. mode is frame, pixel or browser (default for your own choice: back to the machine's). scope me (default) changes the person's own sign-ins; scope machine changes the machine's default, which needs an administrator and a card every time. The person approves a card.", json!({"type": "object", "properties": {"mode": {"type": "string", "enum": ["frame", "pixel", "browser", "default"]}, "scope": {"type": "string", "enum": ["me", "machine"]}}, "required": ["mode"]})));
        v.push(ask(FRAME_OPEN_TOOL, "Open a frame (remote client mode 1, experimental) on a web address for this person: the machine fetches the page and shows it as plain text in the browser page /frame/. Scripts, video and forms are not shown. A private or local address is refused. The person approves a card.", json!({"type": "object", "properties": {"address": {"type": "string", "description": "An http or https address, for example example.org."}}, "required": ["address"]})));
        v.push(ask(ALLOW_TOOL, "Allow (or, with on=false, forget) ONE private or local host that frames may fetch, for example a printer or a server at home (administrators; a card every time, never covered by a session grant).", json!({"type": "object", "properties": {"host": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["host"]})));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            STATUS_TOOL => Ok(self.backend.status().describe()),
            SET_TOOL => {
                let (machine, mode) = Self::set_args(args)?;
                let st = self.backend.set(machine, mode)?;
                Ok(format!("Done. {}", st.describe()))
            }
            FRAME_OPEN_TOOL => self.backend.frame_open(&word(args, "address")),
            ALLOW_TOOL => self.backend.allow_host(&word(args, "host"), args.get("on").and_then(Value::as_bool).unwrap_or(true)),
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match name {
            STATUS_TOOL => "Show the remote client modes".into(),
            SET_TOOL => match Self::set_args(args) {
                Ok((true, Some(m))) => format!("Make the {} the machine's default remote client mode", m.label()),
                Ok((false, Some(m))) => format!("Use the {} for your own remote sign-ins", m.label()),
                Ok((_, None)) => "Follow the machine's default remote client mode".into(),
                Err(_) => "Choose a remote client mode".into(),
            },
            FRAME_OPEN_TOOL => format!("Open a frame on {} (fetches the page for you)", word(args, "address")),
            ALLOW_TOOL => format!("{} {} for frames", if args.get("on").and_then(Value::as_bool) == Some(false) { "Stop allowing" } else { "Allow" }, word(args, "host")),
            _ => self.inner.describe(name, args),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            SET_TOOL => Some(match Self::set_args(args) {
                Ok((machine, mode)) => {
                    let st = self.backend.status();
                    let now = if machine { st.machine_default.label().to_string() } else { st.person.map_or("the machine's default".to_string(), |m| m.label().to_string()) };
                    let next = mode.map_or("the machine's default".to_string(), |m| m.label().to_string());
                    let ready = mode.and_then(|m| st.rows.iter().find(|r| r.mode == m)).map(|r| if r.ready { String::new() } else { format!("\nThat mode is not ready now ({}); until it is, sign-ins fall back to the screen picture with a notice.", r.reason) }).unwrap_or_default();
                    format!("{} ({EXPERIMENTAL}).\nNow: {now}.\nAfter: {next}.{ready}", if machine { "The machine's default remote client mode: it applies to everyone who has no choice of their own" } else { "Your own remote client mode" })
                }
                Err(e) => format!("Cannot change it: {e}"),
            }),
            FRAME_OPEN_TOOL => Some(format!("This computer fetches {} for you and shows it as a plain page (no scripts, no video, no forms) at /frame/. Private and local addresses are refused. {EXPERIMENTAL}.", word(args, "address"))),
            ALLOW_TOOL => Some(format!("Frames may fetch the private or local host {} (it can reach this computer's own network from a browser anywhere). Only this one host; you can take it back. {EXPERIMENTAL}.", word(args, "host"))),
            STATUS_TOOL => None,
            _ => self.inner.preview(name, args),
        }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            SET_TOOL => match Self::set_args(args) {
                Err(e) => Some(e),
                Ok((true, _)) if !self.backend.is_admin() => Some(iyakki_shared::remotemodes::ADMIN_ONLY.to_string()),
                Ok(_) => None,
            },
            FRAME_OPEN_TOOL if word(args, "address").is_empty() => Some("say the address to open".into()),
            ALLOW_TOOL if !self.backend.is_admin() => Some("Only administrators allow a private host for frames.".into()),
            ALLOW_TOOL if iyakki_remoteframe::hosts::clean(&word(args, "host")).is_err() => iyakki_remoteframe::hosts::clean(&word(args, "host")).err(),
            STATUS_TOOL => None,
            _ => self.inner.refusal(name, args),
        }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_remote_mode_tool(name) && self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        // the status tool is free to keep; the others ask every time; every other tool is decided by the tools underneath (the screen and camera grants live there)
        if is_remote_mode_tool(name) { name == STATUS_TOOL } else { self.inner.approved_always(name) }
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        match iyakki_shared::toolpolicy::hard_ask(name, args) {
            Some(why) if is_remote_mode_tool(name) => Some(why.into()),
            _ => self.inner.grant_blocker(name, args),
        }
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

/// The real backend: the person's own book over the data folder, the readiness the browser front end installed, the process's table of frames.
pub struct RealBackend {
    pub dir: std::path::PathBuf,
    pub user: String,
    pub admin: bool,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

struct ToolEnv {
    user: String,
    admin: bool,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ModeEnv for ToolEnv {
    fn readiness(&self, mode: Mode, who: &str) -> Readiness {
        iyakki_shared::remotemodes::installed_readiness(mode, who)
    }
    fn is_admin(&self, who: &str) -> bool {
        self.admin && who == self.user
    }
    fn audit(&self, _who: &str, action: &str, detail: &str) {
        (self.audit)(action, detail)
    }
}

impl RealBackend {
    fn book(&self) -> ModeBook {
        ModeBook::open(&self.dir, Arc::new(ToolEnv { user: self.user.clone(), admin: self.admin, audit: self.audit.clone() }))
    }
}

impl Backend for RealBackend {
    fn status(&self) -> ModeStatus {
        self.book().status(&self.user)
    }

    fn set(&self, machine: bool, mode: Option<Mode>) -> Result<ModeStatus, String> {
        let book = self.book();
        if machine {
            book.set_default(&self.user, mode.ok_or("the machine default needs a mode")?).map_err(|e| e.to_string())
        } else {
            book.set_person(&self.user, mode).map_err(|e| e.to_string())
        }
    }

    fn is_admin(&self) -> bool {
        self.admin
    }

    fn frame_open(&self, address: &str) -> Result<String, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let o = frames.open(&self.user, address).map_err(|e| e.to_string())?;
        let notes = if o.page.notes.is_empty() { String::new() } else { format!(" Notes: {}", o.page.notes.join(" ")) };
        Ok(format!("Opened a frame on {} (\"{}\"). The person sees it in a browser at /frame/ (frame id {}).{notes} {EXPERIMENTAL}.", o.page.address, o.page.title, &o.id[..8]))
    }

    fn allow_host(&self, host: &str, on: bool) -> Result<String, String> {
        if !self.admin {
            return Err("Only administrators allow a private host for frames.".into());
        }
        let list = iyakki_remoteframe::AllowedHosts::new(&self.dir);
        let line = if on {
            let h = list.allow(host)?;
            (self.audit)("remote.frame.allow", &format!("host={h}"));
            format!("Frames may now fetch {h}. Say remote_frame_allow_host with on=false to take it back.")
        } else {
            let gone = list.forget(host)?;
            (self.audit)("remote.frame.forget", &format!("host={}", host.trim()));
            if gone { format!("Frames may no longer fetch {}.", host.trim()) } else { format!("{} was not on the list.", host.trim()) }
        };
        Ok(line)
    }
}

#[cfg(test)]
#[path = "remotemodetools_tests.rs"]
mod tests;
