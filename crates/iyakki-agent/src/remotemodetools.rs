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
pub const FRAME_SUBMIT_TOOL: &str = "remote_frame_submit";
pub const FRAME_DOWNLOAD_TOOL: &str = "remote_frame_download";
pub const ALLOW_TOOL: &str = "remote_frame_allow_host";

pub fn is_remote_mode_tool(n: &str) -> bool {
    [STATUS_TOOL, SET_TOOL, FRAME_OPEN_TOOL, FRAME_SUBMIT_TOOL, FRAME_DOWNLOAD_TOOL, ALLOW_TOOL].contains(&n)
}

/// What the tools need from the machine (a fake in tests).
pub trait Backend: Send + Sync {
    fn status(&self) -> ModeStatus;
    /// `machine`: the machine default (administrators only).
    fn set(&self, machine: bool, mode: Option<Mode>) -> Result<ModeStatus, String>;
    fn is_admin(&self) -> bool;
    fn frame_open(&self, address: &str) -> Result<String, String>;
    fn allow_host(&self, host: &str, on: bool) -> Result<String, String>;
    /// F-SDK-1751: the forms of an open frame (`frame` is the id or its first characters).
    fn frame_forms(&self, _frame: &str) -> Result<Vec<iyakki_remoteframe::FormInfo>, String> {
        Err("frames are not available here".into())
    }
    /// F-SDK-1751: send form number `form` (from 1) of a frame with these values. The caller has the person's yes; a password never comes this way.
    fn frame_submit(&self, _frame: &str, _form: usize, _values: &[(String, String)]) -> Result<String, String> {
        Err("frames are not available here".into())
    }
    /// F-SDK-1751: [`Backend::frame_submit`] for a form with file fields: `paths` names, for each file field, a file of the person's own home folder (the core reads
    /// it, never the page). The caller has the person's yes.
    fn frame_submit_files(&self, _frame: &str, _form: usize, _values: &[(String, String)], _paths: &[(String, String)]) -> Result<String, String> {
        Err("frames are not available here".into())
    }
    /// F-SDK-9997: the file that waits for a yes in a frame (host, file name, size and type; never the content).
    fn frame_download_card(&self, _frame: &str) -> Result<iyakki_remoteframe::DownloadCard, String> {
        Err("frames are not available here".into())
    }
    /// F-SDK-9997: save that file into the person's Downloads folder through the core. The caller has the person's yes.
    fn frame_download(&self, _frame: &str) -> Result<String, String> {
        Err("frames are not available here".into())
    }
}

/// F-SDK-9997: `1.5 MB`, `420 KB` or `90 bytes` for a card.
fn size_words(bytes: usize) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / f64::from(1u32 << 20))
    } else if bytes >= 1 << 10 {
        format!("{} KB", bytes >> 10)
    } else {
        format!("{bytes} bytes")
    }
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

impl RemoteModeTools {
    /// `(frame, form number from 1, the text values)`.
    fn submit_args(args: &Value) -> Result<(String, usize, Vec<(String, String)>), String> {
        let frame = word(args, "frame");
        let form = args.get("form").and_then(Value::as_u64).unwrap_or(0) as usize;
        let fields = args.get("fields").and_then(Value::as_object);
        let (true, true, Some(fields)) = (!frame.is_empty(), form > 0, fields) else { return Err("say the frame id, the form number and the fields".into()) };
        let mut values = Vec::new();
        for (k, v) in fields {
            values.push((k.clone(), v.as_str().ok_or_else(|| format!("the value of {k} must be text"))?.to_string()));
        }
        Ok((frame, form, values))
    }

    /// F-SDK-1751: `(field, path)` for each file the call names (a file of the person's own home folder), in the order given.
    fn file_args(args: &Value) -> Result<Vec<(String, String)>, String> {
        let Some(files) = args.get("files") else { return Ok(Vec::new()) };
        let files = files.as_object().ok_or("files must name a path for each file field")?;
        files.iter().map(|(k, v)| v.as_str().map(|p| (k.clone(), p.to_string())).ok_or_else(|| format!("the path of {k} must be text (a file of your home folder)"))).collect()
    }

    /// The form the call would send, or why it is refused (a password, a file, a name the form does not have).
    fn check_form(&self, frame: &str, form: usize, values: &[(String, String)], files: &[(String, String)]) -> Result<iyakki_remoteframe::FormInfo, String> {
        let forms = self.backend.frame_forms(frame)?;
        let info = forms.get(form - 1).cloned().ok_or_else(|| format!("that frame has no form {form} (it has {})", forms.len()))?;
        if info.has_password {
            return Err("this form has a password: a password is not typed into chat. Type it into the form bar of the frame page at /frame/ in the browser.".into());
        }
        for (k, _) in files {
            if !info.file_fields.iter().any(|f| f == k) {
                return Err(format!("this form has no file field called {k}"));
            }
        }
        if let Some(missing) = info.file_fields.iter().find(|f| !files.iter().any(|(k, _)| &k == f)) {
            return Err(format!("this form needs a file for the field {missing}: say its path in files (a file of your home folder)"));
        }
        if info.has_file && info.file_fields.is_empty() {
            return Err("this form sends a file the frame cannot name a field for. Use the screen picture.".into());
        }
        for (k, _) in values {
            if !info.fields.iter().any(|f| &f.name == k) {
                return Err(format!("this form has no field called {k}"));
            }
        }
        Ok(info)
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
        v.push(ask(FRAME_OPEN_TOOL, "Open a frame (remote client mode 1, experimental) on a web address for this person: the machine fetches the page and shows it as plain text in the browser page /frame/. Scripts and video are not shown; a form is sent only with remote_frame_submit or from the form bar, after a yes. A private or local address is refused. The person approves a card.", json!({"type": "object", "properties": {"address": {"type": "string", "description": "An http or https address, for example example.org."}}, "required": ["address"]})));
        v.push(ask(FRAME_SUBMIT_TOOL, "Send a form of an open frame (experimental): frame is the frame id from remote_frame_open, form the number of the form on the page (from 1), fields the text values by field name. The person approves a card that names the site and the fields. A form with a password is not sent through chat: the person types it into the form bar of the frame page at /frame/. A file field is sent only with files: the path of a file of the person's own home folder for each file field.", json!({"type": "object", "properties": {"frame": {"type": "string"}, "form": {"type": "integer", "minimum": 1}, "fields": {"type": "object", "additionalProperties": {"type": "string"}}, "files": {"type": "object", "description": "For each file field of the form, the path of a file in the person's own home folder (the core reads it; the path is never shown on a card or written to a log).", "additionalProperties": {"type": "string"}}}, "required": ["frame", "form", "fields"]})));
        v.push(ask(FRAME_DOWNLOAD_TOOL, "Save the file a frame found (experimental): when a link in a frame answers with a file instead of a page, the frame keeps its address and waits. frame is the frame id from remote_frame_open. The person approves a card that names the site, the file name and the size; the file is saved into the person's Downloads folder through the core and never opened or run. A private or local host is refused.", json!({"type": "object", "properties": {"frame": {"type": "string"}}, "required": ["frame"]})));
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
            FRAME_SUBMIT_TOOL => {
                let (frame, form, values) = Self::submit_args(args)?;
                let files = Self::file_args(args)?;
                if files.is_empty() { self.backend.frame_submit(&frame, form, &values) } else { self.backend.frame_submit_files(&frame, form, &values, &files) }
            }
            FRAME_DOWNLOAD_TOOL => self.backend.frame_download(&word(args, "frame")),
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
            FRAME_SUBMIT_TOOL => match Self::submit_args(args) {
                Ok((_, form, values)) => {
                    let files = Self::file_args(args).unwrap_or_default();
                    let names = values.iter().map(|(k, _)| k.as_str()).chain(files.iter().map(|(k, _)| k.as_str())).collect::<Vec<_>>().join(", ");
                    format!("Send form {form} of a frame ({names}){}", if files.is_empty() { "" } else { " with a file of yours" })
                }
                Err(_) => "Send a form of a frame".into(),
            },
            FRAME_DOWNLOAD_TOOL => "Save the file a frame found into your Downloads folder".into(),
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
            FRAME_OPEN_TOOL => Some(format!("This computer fetches {} for you and shows it as a plain page (no scripts, no video; a form is sent only after a yes) at /frame/. Private and local addresses are refused. {EXPERIMENTAL}.", word(args, "address"))),
            FRAME_SUBMIT_TOOL => Some(match Self::submit_args(args).and_then(|(f, n, v)| {
                let files = Self::file_args(args)?;
                self.check_form(&f, n, &v, &files).map(|i| (i, v, files))
            }) {
                Ok((info, v, files)) => {
                    let sent = format!("Send {} field{} ({}) to {} as a {} form. The values go to that site; they are not written to any log.", v.len(), if v.len() == 1 { "" } else { "s" }, v.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", "), info.action_host, info.method);
                    let with = if files.is_empty() { String::new() } else { format!(" Your own file{} for the field{} {} {} sent too, read from your home folder; its name and path are not written to any log.", if files.len() == 1 { "" } else { "s" }, if files.len() == 1 { "" } else { "s" }, files.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", "), if files.len() == 1 { "is" } else { "are" }) };
                    format!("{sent}{with} {EXPERIMENTAL}.")
                }
                Err(e) => format!("Cannot send it: {e}"),
            }),
            FRAME_DOWNLOAD_TOOL => Some(match self.backend.frame_download_card(&word(args, "frame")) {
                Ok(c) => format!("Save {} ({}, {}) from {} into your Downloads folder. The file is not opened or run. {EXPERIMENTAL}.", c.file_name, size_words(c.bytes), c.content_type, c.host),
                Err(e) => format!("Cannot save it: {e}"),
            }),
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
            FRAME_SUBMIT_TOOL => Self::submit_args(args).and_then(|(f, n, v)| self.check_form(&f, n, &v, &Self::file_args(args)?).map(|_| ())).err(),
            FRAME_DOWNLOAD_TOOL if word(args, "frame").is_empty() => Some("say the frame id".into()),
            FRAME_DOWNLOAD_TOOL => self.backend.frame_download_card(&word(args, "frame")).err(),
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
    /// A frame of this person by its id or by the first characters of it that the tools show.
    fn frame_id(&self, frames: &iyakki_remoteframe::RemoteFrame, frame: &str) -> Result<String, String> {
        let mine = frames.status(&self.user).frames;
        let hits: Vec<_> = mine.iter().filter(|f| !frame.is_empty() && f.id.starts_with(frame)).collect();
        match hits.as_slice() {
            [one] => Ok(one.id.clone()),
            [] => Err("no such frame (open one with remote_frame_open)".into()),
            _ => Err("more than one frame starts with that; give more characters".into()),
        }
    }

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

    fn frame_forms(&self, frame: &str) -> Result<Vec<iyakki_remoteframe::FormInfo>, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let id = self.frame_id(&frames, frame)?;
        frames.forms(&self.user, &id).map_err(|e| e.to_string())
    }

    fn frame_submit(&self, frame: &str, form: usize, values: &[(String, String)]) -> Result<String, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let id = self.frame_id(&frames, frame)?;
        let list = frames.forms(&self.user, &id).map_err(|e| e.to_string())?;
        let info = list.get(form.wrapping_sub(1)).ok_or_else(|| format!("that frame has no form {form}"))?;
        // the same checks as the refusal, here too: a call that skipped it still sends no password and no file
        if info.has_password || info.has_file {
            return Err("this form is not sent through chat (a password or a file)".into());
        }
        let card = frames.submit_card(&self.user, &id, &info.id, values).map_err(|e| e.to_string())?;
        let page = frames.submit(&self.user, &id, &card.card, true).map_err(|e| e.to_string())?;
        Ok(format!("Sent the form ({}, {}) and the frame now shows {} (\"{}\"). {EXPERIMENTAL}.", card.host, card.method, page.address, page.title))
    }

    fn frame_submit_files(&self, frame: &str, form: usize, values: &[(String, String)], paths: &[(String, String)]) -> Result<String, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let id = self.frame_id(&frames, frame)?;
        let list = frames.forms(&self.user, &id).map_err(|e| e.to_string())?;
        let info = list.get(form.wrapping_sub(1)).ok_or_else(|| format!("that frame has no form {form}"))?;
        if info.has_password {
            return Err("this form is not sent through chat (a password)".into());
        }
        let card = frames.submit_card_with_paths(&self.user, &id, &info.id, values, paths).map_err(|e| e.to_string())?;
        let page = frames.submit(&self.user, &id, &card.card, true).map_err(|e| e.to_string())?;
        Ok(format!("Sent the form with your file ({}, {}) and the frame now shows {} (\"{}\"). {EXPERIMENTAL}.", card.host, card.method, page.address, page.title))
    }

    fn frame_download_card(&self, frame: &str) -> Result<iyakki_remoteframe::DownloadCard, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let id = self.frame_id(&frames, frame)?;
        frames.download_card(&self.user, &id).map_err(|e| e.to_string())
    }

    fn frame_download(&self, frame: &str) -> Result<String, String> {
        let frames = iyakki_remoteframe::global().ok_or("frames are not running: switch on Settings, Remote access, Serve this desktop to browsers (experimental)")?;
        let id = self.frame_id(&frames, frame)?;
        let card = frames.download_card(&self.user, &id).map_err(|e| e.to_string())?;
        let saved = frames.download(&self.user, &id, &card.card, true).map_err(|e| e.to_string())?;
        Ok(format!("Saved {} ({}) from {} into {}. The file was not opened or run. {EXPERIMENTAL}.", saved.file_name, size_words(saved.bytes), card.host, saved.path))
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
