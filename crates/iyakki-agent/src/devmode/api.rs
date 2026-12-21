//! The routes of developer mode beyond install/run/logs/screenshot, as plain functions of (who, method, path, query, body) so they are
//! tested without a network; the listener (`iyakki_remote::devserver`) only authenticates the request and calls [`handle`].
//!
//! Every route is in [`ROUTES`] with the scope it needs; [`scope_of`] is the single place the listener, the tests and the documents
//! read that from. [`handle`] checks the scope (and the account's role) BEFORE anything else happens, then logs the action in the
//! developer-mode activity log and the system audit log.

use std::path::PathBuf;

use iyakki_sec::policy::Policy;
use serde_json::{json, Value};

use super::debug::{self, Paths};
use super::files::{self, Sandbox};
use super::input::{self, InputEv};
use super::scopes::{self, Scope};
use super::{DevKey, DevMode};

/// The most one speed-check request may carry.
pub const SPEED_MAX_BODY: usize = 8 << 20;

/// Every signed route and what it needs (`None`: any paired computer).
pub const ROUTES: &[(&str, &str, Option<Scope>)] = &[
    ("GET", "/v1/dev/whoami", None),
    // the throughput check of `iyakki dev usb` (any paired computer): counts the bytes of the body and throws them away
    ("POST", "/v1/dev/speed", None),
    ("POST", "/v1/dev/install", Some(Scope::Install)),
    ("POST", "/v1/dev/uninstall", Some(Scope::Install)),
    ("GET", "/v1/dev/list", Some(Scope::Install)),
    ("GET", "/v1/dev/logs", Some(Scope::Install)),
    ("POST", "/v1/dev/open", Some(Scope::Install)),
    ("GET", "/v1/dev/screenshot", Some(Scope::Install)),
    ("GET", "/v1/dev/info", Some(Scope::Debug)),
    ("GET", "/v1/dev/ps", Some(Scope::Debug)),
    ("GET", "/v1/dev/dmesg", Some(Scope::Debug)),
    ("GET", "/v1/dev/syslog", Some(Scope::Debug)),
    // the persistent system log, one file per local day on the data volume (F-SYS-04), read by the core because the shell account cannot open that folder
    ("GET", "/v1/dev/kernellog", Some(Scope::Debug)),
    ("GET", "/v1/dev/status", Some(Scope::Debug)),
    // every change of developer access, newest first (on and off and why, port, grants, keys, scopes, firewall, addresses, refusals), read only
    ("GET", "/v1/dev/access-log", Some(Scope::Debug)),
    ("GET", "/v1/dev/state", Some(Scope::Debug)),
    // the core counts what a touch panel sends for a few seconds (read only, KI-4045)
    ("GET", "/v1/dev/touch/probe", Some(Scope::Debug)),
    // the core looks up what a paired phone offers and tries the first message of each profile, read only: counts, never text or numbers (F-NET-37)
    ("GET", "/v1/dev/phone/probe", Some(Scope::Debug)),
    // the last decisions about a touchpad or touch-screen sweep, as the shell wrote them (read only, KI-4810)
    ("GET", "/v1/dev/pad/trace", Some(Scope::Debug)),
    // the firmware's own ACPI code tables (DSDT and SSDTs), to be disassembled on the developer's computer (read only, administrators; KI-4045)
    ("GET", "/v1/dev/acpi/table", Some(Scope::Debug)),
    // the kernel's lists of the machine's pins (GPIO lines in use, every pad's configuration), to compare two states of the machine (read only, administrators)
    ("GET", "/v1/dev/pads", Some(Scope::Debug)),
    ("GET", "/v1/dev/inbox", Some(Scope::Debug)),
    ("GET", "/v1/dev/diag", Some(Scope::Debug)),
    ("GET", "/v1/dev/doctor", Some(Scope::Debug)),
    ("GET", "/v1/dev/flows/assist", Some(Scope::Debug)),
    // the fleet's work, read only (F-DEV-20); the changes are below (F-DEV-21)
    ("GET", "/v1/dev/work/status", Some(Scope::Debug)),
    ("GET", "/v1/dev/work/digest", Some(Scope::Debug)),
    ("GET", "/v1/dev/work/watch", Some(Scope::Debug)),
    // the fleet's work, changes (F-DEV-21): the `work` scope, an administrator's grant on the device
    ("POST", "/v1/dev/work/assign", Some(Scope::Work)),
    ("POST", "/v1/dev/work/cancel", Some(Scope::Work)),
    ("POST", "/v1/dev/work/pause", Some(Scope::Work)),
    ("POST", "/v1/dev/work/resume", Some(Scope::Work)),
    ("POST", "/v1/dev/work/plan/propose", Some(Scope::Work)),
    ("POST", "/v1/dev/work/plan/accept", Some(Scope::Work)),
    ("POST", "/v1/dev/work/plan/reject", Some(Scope::Work)),
    ("POST", "/v1/dev/work/kill", Some(Scope::Work)),
    // the Store's Setup items through the core (F-DEVMODE-47): looking needs `debug`, changing needs `config` (and, for install and repair, the `setup` approval)
    ("GET", "/v1/dev/setup/list", Some(Scope::Debug)),
    ("GET", "/v1/dev/setup/status", Some(Scope::Debug)),
    ("GET", "/v1/dev/setup/log", Some(Scope::Debug)),
    ("POST", "/v1/dev/setup/install", Some(Scope::Config)),
    ("POST", "/v1/dev/setup/repair", Some(Scope::Config)),
    ("POST", "/v1/dev/setup/stop", Some(Scope::Config)),
    ("POST", "/v1/dev/kube", Some(Scope::Kube)),
    // changes inside the namespace of this computer only (scope kube:write, never implied by kube)
    ("POST", "/v1/dev/kubew", Some(Scope::KubeWrite)),
    ("POST", "/v1/dev/click", Some(Scope::Input)),
    ("GET", "/v1/dev/files/ls", Some(Scope::Files)),
    ("GET", "/v1/dev/files/stat", Some(Scope::Files)),
    ("GET", "/v1/dev/files/get", Some(Scope::Files)),
    ("POST", "/v1/dev/files/put", Some(Scope::Files)),
    ("POST", "/v1/dev/files/rm", Some(Scope::Files)),
    ("POST", "/v1/dev/files/mkdir", Some(Scope::Files)),
    ("POST", "/v1/dev/input", Some(Scope::Input)),
    // F-DEV-31: a test surface for the UI program (a smaller screen at the top left of the real one, for a bounded time); it changes what is drawn,
    // never a setting, and needs the `input` scope like everything else that drives the screen
    ("POST", "/v1/dev/surface", Some(Scope::Input)),
    ("GET", "/v1/dev/config/list", Some(Scope::Config)),
    ("GET", "/v1/dev/config/get", Some(Scope::Config)),
    ("POST", "/v1/dev/config/set", Some(Scope::Config)),
    ("GET", "/v1/dev/config/export", Some(Scope::Config)),
    ("POST", "/v1/dev/config/import", Some(Scope::Config)),
    ("POST", "/v1/dev/config/provider", Some(Scope::Config)),
    ("POST", "/v1/dev/config/call", Some(Scope::Config)),
    ("GET", "/v1/dev/app/info", Some(Scope::Config)),
    ("GET", "/v1/dev/app/permissions", Some(Scope::Config)),
    ("GET", "/v1/dev/app/data", Some(Scope::Config)),
    ("POST", "/v1/dev/app/data/set", Some(Scope::Config)),
    ("POST", "/v1/dev/app/data/rm", Some(Scope::Config)),
    ("POST", "/v1/dev/app/clear", Some(Scope::Config)),
    ("POST", "/v1/dev/app/reset", Some(Scope::Config)),
    ("POST", "/v1/dev/app/grant", Some(Scope::Config)),
    ("POST", "/v1/dev/app/revoke", Some(Scope::Config)),
    // the scope depends on what is asked for (shell or power): checked inside
    ("POST", "/v1/dev/grant/ask", None),
    // a computer takes back its own waiting request (the client gave up): no scope needed, it can only remove its own
    ("POST", "/v1/dev/grant/cancel", None),
    ("POST", "/v1/dev/shell/open", Some(Scope::Shell)),
    ("POST", "/v1/dev/shell/exec", Some(Scope::Shell)),
    ("GET", "/v1/dev/shell/read", Some(Scope::Shell)),
    ("POST", "/v1/dev/shell/stdin", Some(Scope::Shell)),
    ("POST", "/v1/dev/shell/signal", Some(Scope::Shell)),
    ("POST", "/v1/dev/shell/resize", Some(Scope::Shell)),
    ("POST", "/v1/dev/shell/close", Some(Scope::Shell)),
    ("POST", "/v1/dev/forward/start", Some(Scope::Forward)),
    ("POST", "/v1/dev/forward/connect", Some(Scope::Forward)),
    ("POST", "/v1/dev/forward/send", Some(Scope::Forward)),
    ("GET", "/v1/dev/forward/recv", Some(Scope::Forward)),
    ("POST", "/v1/dev/forward/close", Some(Scope::Forward)),
    ("POST", "/v1/dev/forward/stop", Some(Scope::Forward)),
    ("POST", "/v1/dev/update/plan", Some(Scope::Update)),
    ("POST", "/v1/dev/update/stage", Some(Scope::Update)),
    ("GET", "/v1/dev/update/staged", Some(Scope::Update)),
    ("POST", "/v1/dev/update/apply", Some(Scope::Update)),
    ("POST", "/v1/dev/update/abort", Some(Scope::Update)),
    ("GET", "/v1/dev/update/status", Some(Scope::Update)),
    ("POST", "/v1/dev/patch/plan", Some(Scope::Update)),
    ("POST", "/v1/dev/patch/stage", Some(Scope::Update)),
    ("POST", "/v1/dev/patch/apply", Some(Scope::Update)),
    ("POST", "/v1/dev/patch/remove", Some(Scope::Update)),
    ("GET", "/v1/dev/patch/list", Some(Scope::Update)),
    // layer versions (F-UPD-33 to 35): the records and their history (read), and a rollback to the previous record by version
    ("GET", "/v1/dev/patch/layers", Some(Scope::Debug)),
    ("POST", "/v1/dev/patch/rollback", Some(Scope::Update)),
    // a program pushed without a device restart: the core makes the live restart request itself (patch_live.rs)
    ("POST", "/v1/dev/patch/live", Some(Scope::Update)),
    ("GET", "/v1/dev/patch/live/status", Some(Scope::Update)),
    ("POST", "/v1/dev/power/reboot", Some(Scope::Power)),
    ("POST", "/v1/dev/power/poweroff", Some(Scope::Power)),
];

/// The scope a route needs: `Some(None)` for a route any paired computer may call, `None` for a route that does not exist.
pub fn scope_of(method: &str, path: &str) -> Option<Option<Scope>> {
    ROUTES.iter().find(|(m, p, _)| *m == method && *p == path).map(|(_, _, s)| *s)
}

/// An answer: status, content type, body.
#[derive(Debug, Clone)]
pub struct Out {
    pub status: u16,
    pub ctype: &'static str,
    pub body: Vec<u8>,
}

impl Out {
    pub fn json(status: u16, v: &Value) -> Out {
        Out { status, ctype: "application/json", body: serde_json::to_vec(v).unwrap_or_default() }
    }

    pub fn err(status: u16, msg: &str) -> Out {
        Out::json(status, &json!({ "error": msg }))
    }

    pub fn bytes(body: Vec<u8>) -> Out {
        Out { status: 200, ctype: "application/octet-stream", body }
    }
}

/// Who is asking, and what the device lends this call.
pub struct Ctx<'a> {
    pub dm: &'a DevMode,
    pub key: &'a DevKey,
    pub policy: &'a Policy,
    pub role: &'a str,
    pub hostname: &'a str,
    pub paths: &'a Paths,
    /// The newest n lines of the system audit log.
    pub audit_tail: &'a dyn Fn(usize) -> Vec<String>,
    /// Write to the system audit log: (action, detail). The computer and account are added by the caller.
    pub audit: &'a dyn Fn(&str, &str),
    pub firewall_file: PathBuf,
    /// The account's home folder when it is not the usual one (tests); None on a device.
    pub home: Option<PathBuf>,
    /// The services of the device (settings, vault, store); None where there are none (some tests).
    pub svc: Option<&'a crate::services::Services>,
    /// Settings that live outside `settings.json` (host name, display size, firewall).
    pub ext: Option<&'a dyn super::config::ConfigExt>,
    /// The port developer mode listens on (a forward to it is refused).
    pub own_port: u16,
    /// Restart (true) or switch off (false) the device, a moment after the answer is sent.
    pub power: &'a dyn Fn(bool),
    /// The boot partition (system update); None where there is none.
    pub boot: Option<&'a dyn super::update::BootMount>,
    /// The text of `/etc/iyakki-release`.
    pub release: &'a str,
    /// The data folder is RAM only.
    pub volatile: bool,
    /// Bytes free on the data partition, when it is not to be read from the file system (tests).
    pub data_free: Option<u64>,
    /// The device's managed `kubectl` (scope `kube`); None where there is no cluster (some tests).
    pub kube: Option<&'a dyn super::kube::Kubectl>,
    /// The cluster as developer namespaces use it (scope `kube:write`); None where there is no cluster (some tests).
    pub kubew: Option<&'a dyn super::kubedev::KubeRunner>,
}

impl Ctx<'_> {
    pub(super) fn log(&self, action: &str, detail: &str, ok: bool) {
        self.dm.log(&self.key.name, &self.key.account, action, detail, ok);
    }

    /// A refusal: logged as refused, answered 403.
    pub(super) fn refuse(&self, action: &str, why: &str) -> Out {
        self.log(action, why, false);
        Out::err(403, why)
    }

    /// An action that changes something: activity log and audit log.
    pub(super) fn did(&self, action: &str, detail: &str) {
        self.log(action, detail, true);
        (self.audit)(&format!("devmode.{}", action.trim_start_matches("dev.")), detail);
    }

    fn admin(&self) -> bool {
        self.policy.manage_settings
    }

    pub(super) fn sandbox(&self) -> Sandbox {
        Sandbox::for_account(self.policy, &self.key.account, self.dm.data_dir(), self.key.has(Scope::FilesSystem) && scopes::check(self.key, self.policy, Scope::FilesSystem).is_ok(), self.home.as_deref())
    }
}

fn num(s: &str) -> Option<u64> {
    s.trim().parse().ok()
}

/// Serve a route of this module. `None`: not one of mine (the caller answers 404). The scope is checked first.
pub fn handle(cx: &Ctx, method: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Option<Out> {
    let need = scope_of(method, path)?;
    let action = format!("dev.{}", path.trim_start_matches("/v1/dev/").replace('/', "."));
    if let Some(s) = need {
        if let Err(e) = scopes::check(cx.key, cx.policy, s) {
            return Some(cx.refuse(&action, &e));
        }
    }
    match path {
        "/v1/dev/speed" => {
            if body.len() > SPEED_MAX_BODY {
                return Some(cx.refuse(&action, "the speed check sends at most 8 MiB per request"));
            }
            Some(Out::json(200, &json!({ "received": body.len() })))
        }
        "/v1/dev/info" => {
            let mut v = debug::info(cx.paths, cx.hostname);
            // what is missing now, with the click that gets it: the reading DOCTOR and the Store share (KI-45501)
            v["firmware"]["gaps"] = debug::firmware_gaps_json(&crate::gpu_steps::firmware_gaps_now(cx.dm.data_dir()));
            // the compat report (F-CORE-19): which versions of what are here, who is connected, which deprecated names were used
            let admin = cx.admin();
            let rep = crate::compatreport::report(if admin { crate::compatreport::peers(cx.dm.data_dir(), &cx.dm.keys(), cx.dm.now()) } else { vec![] });
            let mut lines = rep.lines(admin);
            lines.extend(crate::twophase::status_lines(cx.dm.data_dir()));
            v["compat"] = serde_json::json!({ "lines": lines, "report": rep });
            cx.log(&action, "", true);
            Some(Out::json(200, &v))
        }
        "/v1/dev/work/status" | "/v1/dev/work/digest" | "/v1/dev/work/watch" => Some(work_route(cx, &action, path, q)),
        "/v1/dev/work/assign" | "/v1/dev/work/cancel" | "/v1/dev/work/pause" | "/v1/dev/work/resume" | "/v1/dev/work/plan/propose" | "/v1/dev/work/plan/accept" | "/v1/dev/work/plan/reject" | "/v1/dev/work/kill" => Some(work_change_route(cx, &action, path, body)),
        "/v1/dev/touch/probe" => {
            let asked = match q("seconds").trim() {
                "" => None,
                t => match t.parse::<u64>() {
                    Ok(n) => Some(n),
                    Err(_) => return Some(Out::err(422, "seconds: a whole number from 1 to 30")),
                },
            };
            let secs = iyakki_core_local::touchdiag::clamp_secs(asked);
            let rep = (cx.paths.touch_probe)(secs);
            // what the log keeps: how long, and the verdict class; never a byte the panel sent
            cx.log(&action, &format!("{secs} s, {} touch node(s)", rep.hid.len() + rep.other_evdev.len()), !rep.timed_out);
            Some(Out::json(200, &serde_json::to_value(&rep).unwrap_or(Value::Null)))
        }
        "/v1/dev/phone/probe" => {
            let phone = q("phone");
            if phone.chars().any(|c| c.is_control()) || phone.chars().count() > 60 {
                return Some(Out::err(422, "phone: a name or address of at most 60 characters"));
            }
            let lines = (cx.paths.phone_probe)(phone.trim(), crate::phonetools::file_audit(cx.dm.data_dir()));
            // what the log keeps: how many lines and the last one (the tally); never a name, a number or a text
            let tally = lines.last().cloned().unwrap_or_default();
            cx.log(&action, &tally.chars().take(80).collect::<String>(), !lines.iter().any(|l| l.contains("FAILED")));
            Some(Out::json(200, &serde_json::json!({ "lines": lines })))
        }
        "/v1/dev/pads" => {
            if !cx.admin() {
                return Some(cx.refuse(&action, "the pin lists are for administrator accounts"));
            }
            match iyakki_core_local::acpiscan::read_pads(&cx.paths.sys.sys) {
                Err(e) => Some(Out::err(500, &format!("the kernel's pin lists cannot be read (is debugfs mounted?): {e}"))),
                Ok(files) => {
                    cx.log(&action, &format!("{} list(s)", files.len()), true);
                    let v: Vec<Value> = files.iter().map(|(n, t)| serde_json::json!({ "name": n, "text": t })).collect();
                    Some(Out::json(200, &serde_json::json!({ "files": v })))
                }
            }
        }
        "/v1/dev/acpi/table" => {
            // the firmware's code tables only (DSDT, SSDTn): never a table that holds a licence key (MSDM) or anything else
            if !cx.admin() {
                return Some(cx.refuse(&action, "the firmware's ACPI tables are for administrator accounts"));
            }
            let tables = match iyakki_core_local::acpiscan::read_tables(&cx.paths.sys.sys) {
                Ok(t) => t,
                Err(e) => return Some(Out::err(500, &format!("the ACPI tables cannot be read: {e}"))),
            };
            let name = q("name");
            if name.is_empty() {
                cx.log(&action, &format!("list of {} table(s)", tables.len()), true);
                let list: Vec<Value> = tables.iter().map(|(n, d)| serde_json::json!({ "name": n, "bytes": d.len() })).collect();
                return Some(Out::json(200, &serde_json::json!({ "tables": list })));
            }
            match tables.iter().find(|(n, _)| *n == name) {
                None => Some(Out::err(404, "name: DSDT or one of the SSDTs the list names")),
                Some((n, d)) => {
                    cx.log(&action, &format!("{n}, {} bytes", d.len()), true);
                    let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
                    Some(Out::json(200, &serde_json::json!({ "name": n, "bytes": d.len(), "hex": hex })))
                }
            }
        }
        "/v1/dev/pad/trace" => {
            // the shell's own report file, beside its touch report: counts, shares of the pad and words, never a position or a key
            let file = iyakki_core_local::padtrace::beside(&cx.paths.touch_file);
            let t = iyakki_core_local::padtrace::read(&file);
            cx.log(&action, &format!("{} decision(s)", t.as_ref().map_or(0, |t| t.decisions.len())), true);
            Some(Out::json(200, &iyakki_core_local::padtrace::to_json(t.as_ref(), iyakki_core_local::touchfacts::unix_now())))
        }
        "/v1/dev/ps" => {
            let all = cx.admin();
            let v = debug::ps(cx.paths, all, &cx.key.account);
            cx.log(&action, if all { "all processes" } else { "own processes" }, true);
            Some(Out::json(200, &v))
        }
        "/v1/dev/dmesg" => {
            if !cx.admin() {
                return Some(cx.refuse(&action, "the kernel log is for administrator accounts"));
            }
            let grep = q("grep");
            let v = debug::kmsg_json(cx.paths, num(&q("since")).unwrap_or(0), &grep, num(&q("max")).unwrap_or(500) as usize);
            if num(&q("since")).unwrap_or(0) == 0 {
                cx.log(&action, &format!("grep {:?}", grep.chars().take(40).collect::<String>()), true);
            }
            Some(Out::json(200, &v))
        }
        "/v1/dev/syslog" => {
            if !cx.admin() {
                return Some(cx.refuse(&action, "the system logs are for administrator accounts"));
            }
            let src = q("src");
            match debug::syslog(cx.paths, if src.is_empty() { "shell" } else { &src }, num(&q("n")).unwrap_or(200) as usize, cx.audit_tail) {
                Ok(v) => {
                    cx.log(&action, &src, true);
                    Some(Out::json(200, &v))
                }
                Err(e) => Some(Out::err(422, &e)),
            }
        }
        "/v1/dev/kernellog" => {
            if !cx.admin() {
                return Some(cx.refuse(&action, "the system log is for administrator accounts"));
            }
            let day = q("day");
            match debug::kernellog(cx.dm.data_dir(), &day, num(&q("tail")).unwrap_or(0) as usize) {
                Ok(v) => {
                    cx.log(&action, if day.is_empty() { "today and the unclean day" } else { &day }, true);
                    Some(Out::json(200, &v))
                }
                Err((status, e)) => Some(Out::err(status, &e)),
            }
        }
        "/v1/dev/access-log" => {
            let n = num(&q("n")).unwrap_or(100).clamp(1, 1000) as usize;
            let lines: Vec<String> = cx.dm.access_log(n).iter().map(|a| a.line()).collect();
            cx.log(&action, "", true);
            Some(Out::json(200, &serde_json::json!({ "lines": lines, "text": lines.join("\n") })))
        }
        "/v1/dev/status" => {
            let v = debug::status(cx.paths, cx.dm.data_dir(), &cx.firewall_file);
            cx.log(&action, "", true);
            Some(Out::json(200, &v))
        }
        "/v1/dev/kubew" => Some(super::kubew::route(cx, &action, body)),
        "/v1/dev/state" | "/v1/dev/inbox" | "/v1/dev/diag" | "/v1/dev/doctor" | "/v1/dev/flows/assist" | "/v1/dev/kube" | "/v1/dev/click" => Some(super::api_diag::route(cx, &action, path, q, body)),
        p if p.starts_with("/v1/dev/files/") => Some(files_route(cx, &action, p, q, body)),
        "/v1/dev/input" => Some(input_route(cx, &action, body)),
        "/v1/dev/surface" => Some(surface_route(cx, &action, body)),
        "/v1/dev/grant/ask" => Some(grant_route(cx, &action, body)),
        "/v1/dev/grant/cancel" => {
            let kind = serde_json::from_slice::<Value>(body).ok().and_then(|v| v["kind"].as_str().map(String::from)).unwrap_or_else(|| "shell".into());
            let gone = cx.dm.grant_cancel(&cx.key.name, &kind);
            cx.log(&action, &kind, true);
            Some(Out::json(200, &serde_json::json!({ "cancelled": gone })))
        }
        p if p.starts_with("/v1/dev/shell/") => Some(shell_route(cx, &action, p, q, body)),
        p if p.starts_with("/v1/dev/forward/") => Some(forward_route(cx, &action, p, q, body)),
        p if p.starts_with("/v1/dev/update/") => Some(update_route(cx, &action, p, q, body)),
        p if p.starts_with("/v1/dev/patch/") => Some(patch_route(cx, &action, p, q, body)),
        p if p.starts_with("/v1/dev/setup/") => Some(setup_route(cx, &action, p, q)),
        p if p.starts_with("/v1/dev/power/") => Some(power_route(cx, &action, p)),
        p if p.starts_with("/v1/dev/config/") || p.starts_with("/v1/dev/app/") => Some(config_route(cx, &action, p, q, body)),
        _ => None,
    }
}

fn files_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    let sb = cx.sandbox();
    let p = q("path");
    let fail = |e: String| {
        cx.log(action, &format!("refused {}: {e}", p.chars().take(80).collect::<String>()), false);
        Out::err(403, &e)
    };
    match path {
        "/v1/dev/files/ls" => match files::ls(&sb, &p) {
            Ok(v) => {
                cx.log(action, &p, true);
                Out::json(200, &v)
            }
            Err(e) => fail(e),
        },
        "/v1/dev/files/stat" => match files::stat(&sb, &p, q("hash") == "1") {
            Ok(v) => Out::json(200, &v),
            Err(e) => fail(e),
        },
        "/v1/dev/files/get" => {
            let offset = num(&q("offset")).unwrap_or(0);
            match files::get(&sb, &p, offset, num(&q("len")).map_or(files::MAX_CHUNK, |n| n as usize)) {
                Ok(b) => {
                    if offset == 0 {
                        cx.did(action, &format!("pull {p}"));
                    }
                    Out::bytes(b)
                }
                Err(e) => fail(e),
            }
        }
        "/v1/dev/files/put" => {
            let offset = num(&q("offset")).unwrap_or(0);
            let mode = num(&q("mode")).map(|m| m as u32);
            match files::put(&sb, &p, offset, num(&q("total")).unwrap_or(0), &q("sha256"), q("overwrite") == "1", mode, body) {
                Ok(v) => {
                    if v["done"].as_bool() == Some(true) {
                        cx.did(action, &format!("push {} ({} bytes)", v["path"].as_str().unwrap_or(&p), v["have"]));
                    }
                    Out::json(200, &v)
                }
                Err((code, v)) => {
                    cx.log(action, &format!("refused {}: {}", p.chars().take(80).collect::<String>(), v["error"].as_str().unwrap_or("")), false);
                    Out::json(code, &v)
                }
            }
        }
        "/v1/dev/files/rm" => match files::rm(&sb, &p, q("recursive") == "1") {
            Ok(v) => {
                cx.did(action, &format!("remove {}", v["removed"].as_str().unwrap_or(&p)));
                Out::json(200, &v)
            }
            Err(e) => fail(e),
        },
        "/v1/dev/files/mkdir" => match files::mkdir(&sb, &p) {
            Ok(v) => {
                cx.did(action, &format!("mkdir {}", v["path"].as_str().unwrap_or(&p)));
                Out::json(200, &v)
            }
            Err(e) => fail(e),
        },
        _ => Out::err(404, "not found"),
    }
}

fn input_route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let i = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
    let ev = match v["kind"].as_str().unwrap_or("") {
        "tap" => match (i("x"), i("y")) {
            (Some(x), Some(y)) => InputEv::Tap(x, y),
            _ => return Out::err(422, "tap needs x and y"),
        },
        "swipe" => match (i("x1"), i("y1"), i("x2"), i("y2")) {
            (Some(a), Some(b), Some(c), Some(d)) => InputEv::Swipe(a, b, c, d, v["ms"].as_u64().unwrap_or(300).min(5000) as u32),
            _ => return Out::err(422, "swipe needs x1 y1 x2 y2"),
        },
        "key" => InputEv::Key(v["name"].as_str().unwrap_or("").to_string()),
        "text" => InputEv::Text(v["text"].as_str().unwrap_or("").to_string()),
        // F-DEV-29: `dy` notches up (negative: down), `dx` notches towards the start (negative: right)
        "wheel" => match (i("x"), i("y")) {
            (Some(x), Some(y)) => InputEv::Wheel(x, y, i("dy").unwrap_or(0), i("dx").unwrap_or(0)),
            _ => return Out::err(422, "wheel needs x, y and dy (or dx)"),
        },
        // F-DEV-29: scales in percent (100 is as the fingers landed)
        "pinch" => match (i("x"), i("y"), v["from"].as_u64(), v["to"].as_u64()) {
            (Some(x), Some(y), Some(from), Some(to)) if from <= 10_000 && to <= 10_000 => InputEv::Pinch(x, y, from as u32 * 10, to as u32 * 10, v["ms"].as_u64().unwrap_or(400).min(60_000) as u32),
            _ => return Out::err(422, "pinch needs x, y, from and to (percent)"),
        },
        // F-DEV-28: a drag that is a drag; `hold` 0 and a finger is a swipe of the finger
        // F-DEV-36: with `steps` the mouse button drags in that many moves (KI-22201, KI-22004)
        "drag" if !v["steps"].is_null() => match (i("x1"), i("y1"), i("x2"), i("y2"), v["steps"].as_u64().and_then(|n| u32::try_from(n).ok())) {
            (Some(a), Some(b), Some(c), Some(d), Some(n)) if !v["finger"].as_bool().unwrap_or(false) => InputEv::Stepped(a, b, c, d, n, v["ms"].as_u64().unwrap_or(400).min(60_000) as u32),
            (.., Some(_)) if v["finger"].as_bool().unwrap_or(false) => return Out::err(422, "--steps is for the mouse button; a finger drag has its own steps"),
            _ => return Out::err(422, "drag with steps needs x1 y1 x2 y2 and steps (2 to 200)"),
        },
        "drag" => match (i("x1"), i("y1"), i("x2"), i("y2")) {
            (Some(a), Some(b), Some(c), Some(d)) => InputEv::Drag(a, b, c, d, v["hold"].as_u64().unwrap_or(0).min(60_000) as u32, v["ms"].as_u64().unwrap_or(400).min(60_000) as u32, v["finger"].as_bool().unwrap_or(false)),
            _ => return Out::err(422, "drag needs x1 y1 x2 y2"),
        },
        // F-DEV-28: a long press: the button stays down at one place for `ms`, then comes up there
        "hold" => match (i("x"), i("y")) {
            (Some(x), Some(y)) => InputEv::Drag(x, y, x, y, v["ms"].as_u64().unwrap_or(700).min(60_000) as u32, 0, false),
            _ => return Out::err(422, "hold needs x and y"),
        },
        // F-DEV-36: a right click (the context menu), F-SDK-6200
        "rightclick" => match (i("x"), i("y")) {
            (Some(x), Some(y)) => InputEv::RightClick(x, y),
            _ => return Out::err(422, "rightclick needs x and y"),
        },
        // F-DEV-36: the text size of the signed-in person, applied at once (KI-19102)
        "textsize" => match v["size"].as_str().and_then(input::text_size_level) {
            Some(l) => InputEv::TextSize(l),
            None => return Out::err(422, &input::text_size_words()),
        },
        k @ ("press" | "move" | "release") => match (input::PointerStep::parse(k), i("x"), i("y")) {
            (Some(step), Some(x), Some(y)) => InputEv::Pointer(step, x, y),
            _ => return Out::err(422, "press, move and release need x and y"),
        },
        other => return Out::err(422, &format!("unknown input {other:?}: tap, swipe, key, text, wheel, pinch, drag, hold, press, move or release")),
    };
    if let Err(e) = input::validate(&ev) {
        return Out::err(422, &e);
    }
    // every new verb is its own line in the audit log (`devmode.input.wheel`...); the four old ones keep `devmode.input`
    let verb = v["kind"].as_str().unwrap_or("");
    let own = format!("{action}.{verb}");
    let action = if matches!(verb, "tap" | "swipe" | "key" | "text") { action } else { own.as_str() };
    // F-DEV-28: a press that travels must not begin on a switch: the press would toggle it (a finger drag makes no press and is let through)
    let press_at = match &ev {
        InputEv::Swipe(x, y, ..) | InputEv::Drag(x, y, _, _, _, _, false) | InputEv::Stepped(x, y, ..) | InputEv::Pointer(input::PointerStep::Press, x, y) => Some((*x, *y)),
        _ => None,
    };
    if let (Some((x, y)), false) = (press_at, v["force"].as_bool().unwrap_or(false)) {
        if let Some(name) = super::api_diag::switch_at(cx, x, y) {
            return cx.refuse(action, &format!("that press starts on the switch {name:?} and would toggle it: start beside it, send a finger drag (`iyakki dev input drag ... --finger`), or say --force"));
        }
    }
    if input::approval_card(cx.dm.data_dir()) {
        return cx.refuse(action, input::APPROVAL_SENTENCE);
    }
    // KI-9701: text goes to a field, never to a page that would read it as shortcuts (`input key` is for shortcuts). Checked here, in the core,
    // against the state `dev state` reports; when no screen is being drawn there is nothing to check against and nothing to misread.
    if matches!(ev, InputEv::Text(_)) && super::state::alive(cx.dm.data_dir()) {
        match super::state::fetch(cx.dm.data_dir(), super::api_diag::SCREEN_WAIT_MS) {
            Ok(snap) if snap.focused.is_empty() => return cx.refuse(action, "No text field has the focus. Click a field first, or use `input key` for a shortcut."),
            Ok(_) => {}
            Err(e) => return cx.refuse(action, &format!("Text was not sent because the screen could not say whether a text field has the focus: {e}")),
        }
    }
    if input::secret_focus(cx.dm.data_dir()) && !(cx.key.has(Scope::InputPassword) && scopes::check(cx.key, cx.policy, Scope::InputPassword).is_ok()) {
        return cx.refuse(action, "a password field has focus on the device: input is refused unless the computer holds the input:password scope");
    }
    match input::push_from(cx.dm.data_dir(), &cx.key.name, &[ev.clone()]) {
        Ok(_) => {
            // text is never written to the log (it may be a secret); the kind and the length are
            let what = match &ev {
                InputEv::Tap(x, y) => format!("tap {x} {y}"),
                InputEv::Swipe(a, b, c, d, _) => format!("swipe {a},{b} to {c},{d}"),
                InputEv::Key(k) => format!("key {k}"),
                InputEv::Text(t) => format!("text of {} characters", t.chars().count()),
                InputEv::Wheel(x, y, dy, dx) => format!("wheel {dy} up, {dx} left at {x},{y}"),
                InputEv::Pinch(x, y, from, to, ms) => format!("pinch at {x},{y} from {}% to {}% in {ms} ms", from / 10, to / 10),
                InputEv::Drag(a, b, c, d, hold, ms, finger) => format!("{} {a},{b} to {c},{d}, held {hold} ms, travel {ms} ms", if *finger { "finger drag" } else if (a, b) == (c, d) { "hold" } else { "drag" }),
                InputEv::Pointer(step, x, y) => format!("{} {x},{y}", step.id()),
                InputEv::Stepped(a, b, c, d, steps, ms) => format!("drag {a},{b} to {c},{d} in {steps} steps, travel {ms} ms"),
                InputEv::RightClick(x, y) => format!("right click {x},{y}"),
                InputEv::TextSize(l) => format!("text size {}", input::TEXT_SIZES[*l as usize].0),
                InputEv::Surface(..) | InputEv::Shot(..) => "not an input".to_string(),
            };
            cx.did(action, &what);
            Out::json(200, &json!({ "queued": true }))
        }
        Err(e) => {
            cx.log(action, &e, false);
            Out::err(429, &e)
        }
    }
}

/// F-DEV-31 (`iyakki dev surface WxH [--seconds N]`, `iyakki dev surface reset`): the UI program draws the whole screen on a surface of that size
/// at the top left of the real screen until the time is over, developer mode goes off or `reset` comes. Nothing is saved; the queue to the shell
/// carries it, so a UI program that does not know it simply goes on as it was.
fn surface_route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let n = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok());
    let ev = if v["reset"].as_bool() == Some(true) {
        InputEv::Surface(0, 0, 0)
    } else {
        match (n("w"), n("h")) {
            (Some(w), Some(h)) if w > 0 && h > 0 => InputEv::Surface(w, h, n("seconds").unwrap_or(600)),
            _ => return Out::err(422, "a surface needs w and h (or reset: true)"),
        }
    };
    if let Err(e) = input::validate(&ev) {
        return Out::err(422, &e);
    }
    match input::push_from(cx.dm.data_dir(), &cx.key.name, &[ev.clone()]) {
        Ok(_) => {
            let what = match ev {
                InputEv::Surface(0, 0, _) => "the real screen again".to_string(),
                InputEv::Surface(w, h, secs) => format!("test surface {w}x{h} for {secs} s"),
                _ => String::new(),
            };
            cx.did(action, &what);
            Out::json(200, &json!({ "queued": true, "surface": what }))
        }
        Err(e) => {
            cx.log(action, &e, false);
            Out::err(429, &e)
        }
    }
}

fn config_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    let Some(svc) = cx.svc else { return Out::err(503, "settings are not available here") };
    let (acct, who) = (cx.key.account.as_str(), cx.key.name.as_str());
    let json_body = || serde_json::from_slice::<Value>(body).map_err(|_| "the request body is not JSON".to_string());
    let reply = |r: Result<Value, String>, what: &dyn Fn(&Value) -> String, changes: bool| match r {
        Ok(v) => {
            if changes {
                cx.did(action, &what(&v));
            } else {
                cx.log(action, &what(&v), true);
            }
            Out::json(200, &v)
        }
        Err(e) => {
            cx.log(action, &format!("refused: {}", e.chars().take(150).collect::<String>()), false);
            Out::err(422, &e)
        }
    };
    let app = q("app");
    match path {
        "/v1/dev/config/list" => reply(Ok(super::config::list(svc, cx.ext, acct)), &|_| String::new(), false),
        "/v1/dev/config/get" => reply(super::config::get(svc, cx.ext, cx.policy, acct, &q("key")), &|_| q("key"), false),
        "/v1/dev/config/set" => {
            let r = json_body().and_then(|v| {
                let key = v["key"].as_str().unwrap_or("").to_string();
                super::config::set(svc, cx.ext, cx.policy, acct, who, &key, &v["value"]).map(|m| json!({ "message": m, "key": key }))
            });
            reply(r, &|v| v["message"].as_str().unwrap_or("").to_string(), true)
        }
        "/v1/dev/config/export" => reply(super::config::export(svc, cx.ext, cx.policy, acct), &|_| "profile exported".into(), false),
        "/v1/dev/config/import" => {
            let r = json_body().and_then(|v| super::config::import(svc, cx.ext, cx.policy, acct, who, &v));
            reply(r, &|v| format!("profile imported: {} settings applied, providers added {}", v["applied"], v["providers_added"]), true)
        }
        "/v1/dev/config/provider" => {
            // the key travels in the body and is never echoed or logged
            let r = json_body().and_then(|v| super::config::provider(svc, cx.policy, &v, who, cx.dm.trusted_for(who, "shell").is_some(), cx.audit));
            reply(r, &|v| v.as_object().map(|o| o.iter().filter(|(k, _)| *k != "key").map(|(k, x)| format!("{k}={}", x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))).collect::<Vec<_>>().join(" ")).unwrap_or_default(), true)
        }
        "/v1/dev/config/call" => {
            let r = json_body().and_then(|v| {
                if !cx.policy.manage_settings {
                    return Err("this needs an administrator account".to_string());
                }
                cx.ext.and_then(|e| e.call(v["action"].as_str().unwrap_or(""), &v["args"], who)).unwrap_or_else(|| Err(format!("{:?} is not an action a computer may call", v["action"].as_str().unwrap_or(""))))
            });
            reply(r, &|v| v["message"].as_str().unwrap_or("done").to_string(), true)
        }
        "/v1/dev/app/info" => reply(super::app::info(svc, cx.policy, acct, &app), &|_| app.clone(), false),
        "/v1/dev/app/permissions" => reply(super::app::permissions(svc, cx.policy, acct, &app), &|_| app.clone(), false),
        "/v1/dev/app/data" => reply(super::app::data(svc, cx.policy, acct, &app, &q("key")), &|_| format!("{app} {}", q("key")), false),
        "/v1/dev/app/data/set" => {
            let r = String::from_utf8(body.to_vec()).map_err(|_| "the value is text".to_string()).and_then(|v| super::app::set_data(svc, cx.policy, acct, &app, &q("key"), &v));
            reply(r, &|v| format!("{app} set {} ({} bytes)", q("key"), v["bytes"]), true)
        }
        "/v1/dev/app/data/rm" => reply(super::app::remove_data(svc, cx.policy, acct, &app, &q("key")), &|_| format!("{app} removed {}", q("key")), true),
        "/v1/dev/app/clear" => reply(super::appcards::asked(&super::appcards::DevCards(cx.dm), who, "app.clear_data", &app, || super::app::clear_data(svc, cx.policy, acct, &app)), &|v| format!("{app} cleared {} keys", v["cleared_keys"]), true),
        "/v1/dev/app/reset" => reply(super::appcards::asked(&super::appcards::DevCards(cx.dm), who, "app.reset", &app, || super::app::reset(svc, cx.dm, cx.policy, acct, &app)), &|v| format!("{app} reset ({} keys cleared)", v["cleared_keys"]), true),
        "/v1/dev/app/grant" | "/v1/dev/app/revoke" => {
            cx.log(action, &format!("{app}: not available"), false);
            Out::err(501, "an app holds exactly the capabilities its manifest declares (see `app permissions`): change the manifest and install it again; there is no separate grant to switch")
        }
        _ => Out::err(404, "not found"),
    }
}

/// The Store's Setup items (F-DEVMODE-47). The jobs are the ones a click in the Store starts, owned by the computer's account; `install` and `repair`
/// need the `setup` approval (a card on the device's own screen, or the computer's trust level); nothing privileged runs here.
fn setup_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String) -> Out {
    use super::setup;
    let (data, owner) = (cx.dm.data_dir().to_path_buf(), cx.key.account.clone());
    let name = q("item");
    let item = || setup::parse_item(&name);
    let fail = |e: String| {
        cx.log(action, &format!("refused: {}", e.chars().take(150).collect::<String>()), false);
        Out::err(422, &e)
    };
    let changes = matches!(path, "/v1/dev/setup/install" | "/v1/dev/setup/repair" | "/v1/dev/setup/stop");
    if changes && !cx.policy.manage_settings {
        return cx.refuse(action, "installing and repairing software needs an administrator account");
    }
    match path {
        "/v1/dev/setup/list" => {
            let v = setup::list(&data, &owner);
            let items: Vec<Value> = v.as_array().into_iter().flatten().map(|i| json!({"item": i["item"], "line": setup::status_line(i)})).collect();
            cx.log(action, "", true);
            Out::json(200, &json!({ "items": items }))
        }
        "/v1/dev/setup/status" => match item() {
            Ok(i) => {
                let mut v = setup::status(&data, &owner, i);
                v["line"] = json!(setup::status_line(&v));
                cx.log(action, i.id(), true);
                Out::json(200, &v)
            }
            Err(e) => fail(e),
        },
        "/v1/dev/setup/log" => match item().and_then(|i| setup::log(&data, &owner, i, q("lines").parse().unwrap_or(60)).map(|t| (i, t))) {
            Ok((i, t)) => {
                cx.log(action, i.id(), true);
                Out::json(200, &json!({ "item": i.id(), "log": t }))
            }
            Err(e) => fail(e),
        },
        "/v1/dev/setup/stop" => match item().and_then(|i| setup::stop(&data, &owner, i)) {
            Ok(v) => {
                cx.did(action, &format!("{} stopped", name));
                Out::json(200, &v)
            }
            Err(e) => fail(e),
        },
        "/v1/dev/setup/install" | "/v1/dev/setup/repair" => {
            let i = match item() {
                Ok(i) => i,
                Err(e) => return fail(e),
            };
            let by = if let Some(g) = cx.dm.shell_grant_kind(&cx.key.name, "setup") {
                if g.once {
                    cx.dm.grant_used_once(&cx.key.name, "setup");
                }
                format!("approved by {}", g.by)
            } else if cx.dm.trusted_for(&cx.key.name, "setup").is_some() {
                cx.dm.trusted_note_use(&cx.key.name, "setup", "install or repair software");
                "trusted computer switch".to_string()
            } else {
                return cx.refuse(action, "not approved: ask for the approval first (the administrator confirms on the device's screen)");
            };
            let launch = match setup::this_launch(&data) {
                Ok(l) => l,
                Err(e) => return fail(e),
            };
            let r = if path.ends_with("install") { setup::install(&data, &owner, i, &launch) } else { setup::repair(&data, &owner, i, &launch) };
            match r {
                Ok(v) => {
                    cx.did(action, &format!("{} ({by})", i.id()));
                    Out::json(200, &v)
                }
                Err(e) => fail(e),
            }
        }
        _ => Out::err(404, "not found"),
    }
}

fn grant_json(st: &super::grants::ShellStatus) -> Value {
    use super::grants::ShellStatus as S;
    match st {
        S::None => json!({ "state": "none" }),
        S::Pending => json!({ "state": "pending" }),
        S::Denied => json!({ "state": "denied" }),
        S::Granted(g) => json!({ "state": "granted", "kind": g.kind, "as_root": g.as_root, "once": g.once, "expires": g.expires }),
    }
}

/// Ask for (or look at) the approval on the device's screen. Safe to call again and again while waiting.
fn grant_route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let kind = v["kind"].as_str().unwrap_or("shell");
    let need = match kind {
        "shell" => Scope::Shell,
        "patch" => Scope::Update,
        "setup" => Scope::Config,
        _ => Scope::Power,
    };
    if let Err(e) = scopes::check(cx.key, cx.policy, need) {
        return cx.refuse(action, &e);
    }
    // the person's standing restart grant answers the restart/switch-off ask at once (it has no card): the restart itself is then done
    // under the grant's own rules (audit line, restart-loop guard) by the power route
    if kind == "power" && cx.dm.shell_grant_kind(&cx.key.name, "power").is_none() && cx.policy.manage_settings && cx.dm.restart_grant_active(&cx.key.name) {
        let now = cx.dm.now();
        let g = super::grants::ShellGrant { kind: "power".into(), computer: cx.key.name.clone(), account: cx.key.account.clone(), as_root: false, once: false, expires: now + 120, by: "standing restart grant".into(), since: now };
        return Out::json(200, &grant_json(&super::grants::ShellStatus::Granted(g)));
    }
    // a repeat of a request that is already waiting or granted just reports it
    let have = cx.dm.shell_status_kind(&cx.key.name, kind);
    let st = match have {
        super::grants::ShellStatus::Pending | super::grants::ShellStatus::Granted(_) => have,
        super::grants::ShellStatus::Denied if v["retry"].as_bool() != Some(true) => {
            // the denial is reported once; asking again after that makes a new request
            cx.dm.shell_clear_denied(&cx.key.name);
            // KI-3963: the refusal is a decision about this computer: it belongs in the system audit log, in the style of the approved one
            // (`devmode.power.reboot ... approved by ...`), once, when the computer is told
            let what = match kind {
                "power" => "restart or switch off",
                "patch" => "patch the system",
                "setup" => "install or repair software",
                _ => "run commands",
            };
            cx.log(&format!("dev.{kind}.denied"), &format!("refused: {what}"), false);
            (cx.audit)(&format!("devmode.{kind}.denied"), &format!("{} was refused: {what} (refused on the device's screen)", cx.key.name));
            super::grants::ShellStatus::Denied
        }
        _ => match cx.dm.grant_request(cx.key, kind, v["as_root"].as_bool().unwrap_or(false), v["minutes"].as_u64().unwrap_or(10) as u32, v["why"].as_str().unwrap_or("")) {
            Ok(s) => s,
            Err(e) => return Out::err(429, &e),
        },
    };
    Out::json(200, &grant_json(&st))
}

fn passwd_text(cx: &Ctx) -> String {
    std::fs::read_to_string(&cx.paths.sys.passwd).unwrap_or_default()
}

fn shell_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    let comp = cx.key.name.as_str();
    let num = |n: &str| q(n).parse::<u64>().ok();
    let Some(sid) = (if path == "/v1/dev/shell/open" { Some(0) } else { num("sid") }) else { return Out::err(422, "sid: the session number") };
    let fail = |e: String| {
        cx.log(action, &format!("refused: {}", e.chars().take(150).collect::<String>()), false);
        Out::err(409, &e)
    };
    match path {
        "/v1/dev/shell/open" => {
            let euid = unsafe_euid();
            let home = cx.home.clone().unwrap_or_else(|| crate::scope::home_root(&cx.key.account, cx.dm.data_dir()));
            match super::shellexec::open(cx.dm, cx.key, cx.policy, &passwd_text(cx), euid, &home) {
                Ok(sid) => {
                    let cwd = super::shellexec::cwd(cx.dm, sid, comp).unwrap_or_default();
                    let g = cx.dm.shell_grant_kind(comp, "shell");
                    cx.did(action, &format!("session {sid} opened{}", if g.as_ref().is_some_and(|g| g.as_root) { " AS ROOT" } else { "" }));
                    Out::json(200, &json!({ "sid": sid, "cwd": cwd.display().to_string(), "as_root": g.as_ref().is_some_and(|g| g.as_root), "expires": g.map(|g| g.expires) }))
                }
                Err(e) => fail(e),
            }
        }
        "/v1/dev/shell/exec" => {
            let line = String::from_utf8_lossy(body).to_string();
            // `tty=1`: on a terminal of `rows` by `cols` (F-DEV-16); an empty line then means an interactive shell
            let tty = q("tty") == "1";
            let started = if tty { super::shellexec::exec_tty(cx.dm, sid, comp, &line, num("rows").unwrap_or(0), num("cols").unwrap_or(0), &q("term")) } else { super::shellexec::exec(cx.dm, sid, comp, &line) };
            match started {
                Ok((id, cwd)) => {
                    // the command line is the audit record; a credential in it is hidden
                    let shown = debug::scrub(&line.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>());
                    cx.did(action, &format!("session {sid} in {}{}: {}", cwd.display(), if tty { " (terminal)" } else { "" }, if tty && shown.trim().is_empty() { "interactive shell".to_string() } else { shown }));
                    Out::json(200, &json!({ "id": id, "cwd": cwd.display().to_string() }))
                }
                Err(e) => fail(e),
            }
        }
        "/v1/dev/shell/read" => match super::shellexec::read(cx.dm, sid, comp, num("id").unwrap_or(0), num("since").unwrap_or(0), num("wait").unwrap_or(0)) {
            Ok((bytes, next, lost, done, code)) => Out::json(200, &json!({ "text": String::from_utf8_lossy(&bytes), "b64": if q("enc") == "b64" { crate::sshkey::b64(&bytes) } else { String::new() }, "next": next, "lost": lost, "done": done, "code": code, "cwd": super::shellexec::cwd(cx.dm, sid, comp).map(|p| p.display().to_string()).unwrap_or_default() })),
            Err(e) => Out::err(409, &e),
        },
        "/v1/dev/shell/stdin" => match super::shellexec::write_stdin(cx.dm, sid, comp, num("id").unwrap_or(0), body, q("eof") == "1") {
            Ok(()) => Out::json(200, &json!({ "ok": true })),
            Err(e) => Out::err(409, &e),
        },
        "/v1/dev/shell/signal" => match super::shellexec::signal(cx.dm, sid, comp, num("id").unwrap_or(0), &q("sig")) {
            Ok(()) => {
                cx.log(action, &format!("session {sid} command {} <- {}", q("id"), q("sig")), true);
                Out::json(200, &json!({ "ok": true }))
            }
            Err(e) => Out::err(409, &e),
        },
        "/v1/dev/shell/resize" => match super::shellexec::resize(cx.dm, sid, comp, num("id").unwrap_or(0), num("rows").unwrap_or(0), num("cols").unwrap_or(0)) {
            Ok(()) => Out::json(200, &json!({ "ok": true })),
            Err(e) => Out::err(409, &e),
        },
        "/v1/dev/shell/close" => match super::shellexec::close(cx.dm, sid, comp) {
            Ok(()) => Out::json(200, &json!({ "ok": true })),
            Err(e) => Out::err(409, &e),
        },
        _ => Out::err(404, "not found"),
    }
}

fn unsafe_euid() -> u32 {
    // SAFETY: geteuid(2) takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

fn forward_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    let comp = cx.key.name.as_str();
    let num = |n: &str| q(n).parse::<u64>().ok();
    if path == "/v1/dev/forward/start" {
        let Some(port) = q("port").parse::<u16>().ok() else { return Out::err(422, "port: 1 to 65535") };
        return match super::tunnel::start(cx.dm, cx.key, port, cx.own_port) {
            Ok(fid) => {
                cx.did(action, &format!("forward {port} opened (session {fid})"));
                Out::json(200, &json!({ "fid": fid, "port": port }))
            }
            Err(e) => {
                cx.log(action, &format!("refused: {e}"), false);
                Out::err(422, &e)
            }
        };
    }
    let Some(fid) = num("fid") else { return Out::err(422, "fid: the forward number") };
    let cid = num("cid").unwrap_or(0);
    match path {
        "/v1/dev/forward/connect" => match super::tunnel::connect(cx.dm, fid, comp) {
            Ok(cid) => {
                cx.log(action, &format!("forward {fid} connection {cid}"), true);
                Out::json(200, &json!({ "cid": cid }))
            }
            Err(e) => Out::err(502, &e),
        },
        "/v1/dev/forward/send" => match super::tunnel::send(cx.dm, fid, comp, cid, body) {
            Ok(()) => Out::json(200, &json!({ "ok": true })),
            Err(e) => Out::err(502, &e),
        },
        "/v1/dev/forward/recv" => match super::tunnel::recv(cx.dm, fid, comp, cid, num("wait").unwrap_or(0)) {
            Ok(Some(b)) => Out::bytes(b),
            Ok(None) => Out::err(410, "the connection is closed"),
            Err(e) => Out::err(502, &e),
        },
        "/v1/dev/forward/close" => match super::tunnel::close(cx.dm, fid, comp, cid) {
            Ok(()) => Out::json(200, &json!({ "ok": true })),
            Err(e) => Out::err(502, &e),
        },
        "/v1/dev/forward/stop" => match super::tunnel::stop(cx.dm, fid, comp) {
            Ok(()) => {
                cx.log(action, &format!("forward {fid} closed"), true);
                Out::json(200, &json!({ "ok": true }))
            }
            Err(e) => Out::err(502, &e),
        },
        _ => Out::err(404, "not found"),
    }
}

/// Restart or switch off. Needs an approved grant (any kind) unless... never: the device's screen is asked every time.
fn power_route(cx: &Ctx, action: &str, path: &str) -> Out {
    let reboot = path.ends_with("reboot");
    let what = if reboot { "restart" } else { "switch off" };
    // an approved grant (a card at the screen) first; else the administrator's standing restart grant, which needs no card and so also
    // works while the sign-in screen shows. Restart and switch-off only, and only for an administrator account.
    // a `power` or `shell` approval counts; a `patch` approval never opens a restart
    let by = if let Some(g) = cx.dm.shell_grant_kind(&cx.key.name, "power").or_else(|| cx.dm.shell_grant_kind(&cx.key.name, "shell")) {
        if !cx.policy.manage_settings {
            return cx.refuse(action, "restart and switch-off are for administrator accounts");
        }
        cx.dm.power_used(&cx.key.name);
        format!("approved by {}", g.by)
    } else if cx.dm.trusted_for(&cx.key.name, "power").is_some() {
        if !cx.policy.manage_settings {
            return cx.refuse(action, "restart and switch-off are for administrator accounts");
        }
        cx.dm.trusted_note_use(&cx.key.name, "power", what);
        "trusted computer switch".to_string()
    } else if cx.dm.restart_grant_active(&cx.key.name) {
        if !cx.policy.manage_settings {
            return cx.refuse(action, "restart and switch-off are for administrator accounts");
        }
        match cx.dm.restart_grant_use(&cx.key.name, what) {
            Ok(by) => format!("standing restart grant of {by}"),
            Err(e) => return Out::err(403, &e),
        }
    } else {
        return cx.refuse(action, "not approved: ask for the approval first (the administrator confirms on the device's screen)");
    };
    cx.did(action, &format!("{what} requested ({by})"));
    if reboot {
        // a dual-boot computer would otherwise start the other system: with the setting on, IYAKKI is set as the one-time next boot
        let on = cx.svc.is_some_and(|s| s.startup_reboot_into_iyakki());
        if let Some(m) = iyakki_core_api::startupdisk::StartupDisk::before_dev_reboot(&crate::startupdisk::local(None), on) {
            cx.did("dev.power.boot_next", &m);
        }
    }
    (cx.power)(reboot);
    Out::json(200, &json!({ "message": if reboot { "the device is restarting" } else { "the device is switching off" } }))
}

fn update_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    use super::update as up;
    let Some(boot) = cx.boot else { return Out::err(503, "this device has no boot partition to update") };
    let data = cx.dm.data_dir().to_path_buf();
    let free = || cx.data_free.unwrap_or_else(|| debug::statvfs(&data).1);
    let env = up::Env { dm: cx.dm, boot, release: cx.release.to_string(), volatile: cx.volatile, data_free: &free, fault_after: None };
    let stored = || -> Result<up::Manifest, String> { up::read_manifest(&data.join("boot-next")).map_err(|_| "no update is being prepared: send the plan first".to_string()) };
    let refuse = |why: String| {
        cx.log(action, &format!("refused: {}", why.chars().take(200).collect::<String>()), false);
        Out::err(409, &why)
    };
    match path {
        "/v1/dev/update/plan" => {
            let Ok(m) = serde_json::from_slice::<up::Manifest>(body) else { return Out::err(400, "the update description is not valid") };
            match up::plan(&env, &m, q("force") == "1") {
                Ok(p) => {
                    // a new plan starts from nothing staged
                    let st = data.join("boot-next");
                    if st.join(up::MANIFEST).exists() && up::read_manifest(&st).is_ok_and(|old| old != m) {
                        let _ = std::fs::remove_dir_all(&st);
                    }
                    if let Err(e) = std::fs::create_dir_all(&st).and_then(|_| std::fs::write(st.join(up::MANIFEST), body)) {
                        return Out::err(500, &e.to_string());
                    }
                    cx.did(action, &format!("{} -> {}: {} file(s) to send, {} the same", p.from, p.to, p.needs.len(), p.same));
                    Out::json(200, &serde_json::to_value(&p).unwrap_or_default())
                }
                Err(e) => refuse(e),
            }
        }
        "/v1/dev/update/staged" => match stored().and_then(|_| files::stat(&up_sandbox(&env)?, &q("path"), false)) {
            Ok(v) => Out::json(200, &v),
            Err(e) => refuse(e),
        },
        "/v1/dev/update/stage" => match stored() {
            Ok(m) => match up::stage_chunk(&env, &m, &q("path"), q("offset").parse().unwrap_or(0), body) {
                Ok(v) => {
                    if v["done"].as_bool() == Some(true) {
                        cx.log(action, &format!("staged {} ({} bytes)", q("path"), v["have"]), true);
                    }
                    Out::json(200, &v)
                }
                Err((code, v)) => {
                    cx.log(action, &format!("refused {}: {}", q("path"), v["error"].as_str().unwrap_or("")), false);
                    Out::json(code, &v)
                }
            },
            Err(e) => refuse(e),
        },
        "/v1/dev/update/apply" => match stored().and_then(|m| up::apply(&env, &m, q("force") == "1", &cx.key.name).map(|v| (m, v))) {
            Ok((m, v)) => {
                cx.did(action, &format!("{} (to {})", v["message"].as_str().unwrap_or("done"), m.version));
                if q("reboot") == "1" {
                    cx.did("dev.power.reboot", "restart requested by the update");
                    (cx.power)(true);
                }
                Out::json(200, &v)
            }
            Err(e) => {
                cx.log(action, &format!("FAILED: {}", e.chars().take(200).collect::<String>()), false);
                (cx.audit)("devmode.update.failed", &e.chars().take(200).collect::<String>());
                Out::err(409, &e)
            }
        },
        "/v1/dev/update/abort" => match up::discard_staged(&env) {
            Ok(v) => {
                cx.did(action, v["message"].as_str().unwrap_or("staged files removed"));
                Out::json(200, &v)
            }
            Err(e) => refuse(e),
        },
        "/v1/dev/update/status" => Out::json(200, &up::status(&data)),
        _ => Out::err(404, "not found"),
    }
}

fn up_sandbox(env: &super::update::Env) -> Result<Sandbox, String> {
    let s = env.dm.data_dir().join("boot-next");
    std::fs::create_dir_all(&s).map_err(|e| e.to_string())?;
    let real = std::fs::canonicalize(&s).map_err(|e| e.to_string())?;
    Ok(Sandbox::with_roots(&real, &[real.clone()], &[], &[]))
}

/// Hot patches (`iyakki dev patch`, docs/development/REMOTE-PATCH.md). The `update` scope is checked by [`handle`]; on top of it the
/// computer needs the approval card once (kind `patch`), and the wide paths, free `shell` steps and setuid bits need the `shell` scope
/// and a valid shell approval. Every change is audited.
fn patch_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    use super::patch as pt;
    let data = cx.dm.data_dir().to_path_buf();
    let free = || cx.data_free.unwrap_or_else(|| debug::statvfs(&data).1);
    let grant = cx.dm.shell_grant_kind(&cx.key.name, "shell");
    let shell_ok = cx.key.has(Scope::Shell) && scopes::check(cx.key, cx.policy, Scope::Shell).is_ok() && grant.is_some();
    let env = pt::Env { dm: cx.dm, live: &pt::SysLive, root: PathBuf::from("/"), release: cx.release.to_string(), wide: shell_ok, data_free: &free };
    let refuse = |why: String| {
        cx.log(action, &format!("refused: {}", why.chars().take(200).collect::<String>()), false);
        Out::err(409, &why)
    };
    if path == "/v1/dev/patch/list" {
        return Out::json(200, &pt::list(&env));
    }
    if path == "/v1/dev/patch/layers" {
        return Out::json(200, &pt::layers_view(&env));
    }
    if path == "/v1/dev/patch/live/status" {
        return match pt::live::host() {
            Some(h) => {
                let mut v = pt::live::status(h);
                // the watchdog's last word: which version the system went back to (F-UPD-34)
                v["last_rollback"] = json!(pt::rollback_note(&data));
                Out::json(200, &v)
            }
            None => Out::err(404, "this program has no live restart"),
        };
    }
    // the card: once per computer, then remembered; an approval of any kind that is valid now also counts
    let switched = cx.dm.trusted_for(&cx.key.name, "patch").is_some();
    if switched && matches!(path, "/v1/dev/patch/plan" | "/v1/dev/patch/apply" | "/v1/dev/patch/remove" | "/v1/dev/patch/live" | "/v1/dev/patch/rollback") {
        cx.dm.trusted_note_use(&cx.key.name, "patch", path.rsplit('/').next().unwrap_or("patch"));
    }
    if !switched && !cx.dm.patch_trusted(&cx.key.name) && !grant.as_ref().is_some_and(|g| matches!(g.kind.as_str(), "patch" | "shell")) {
        return cx.refuse(action, "not approved: an administrator confirms patching once on the device's screen (ask for the approval first)");
    }
    let id = q("id");
    let stored = || -> Result<pt::Manifest, String> { serde_json::from_slice(&std::fs::read(pt::staging_dir(&data, &id).join("manifest.json")).map_err(|_| "no patch is being prepared: send the plan first".to_string())?).map_err(|e| e.to_string()) };
    match path {
        "/v1/dev/patch/plan" => {
            let Ok(m) = serde_json::from_slice::<pt::Manifest>(body) else { return Out::err(400, "the patch description is not valid") };
            match pt::plan(&env, &m) {
                Ok(p) => {
                    let st = pt::staging_dir(&data, &m.id);
                    // a different plan under the same id starts from nothing staged
                    if st.join("manifest.json").exists() && std::fs::read(st.join("manifest.json")).ok().and_then(|b| serde_json::from_slice::<pt::Manifest>(&b).ok()).is_some_and(|old| old != m) {
                        let _ = std::fs::remove_dir_all(&st);
                    }
                    if let Err(e) = std::fs::create_dir_all(&st).and_then(|_| std::fs::write(st.join("manifest.json"), body)) {
                        return Out::err(500, &e.to_string());
                    }
                    cx.did(action, &format!("{}: {} file(s), {} bytes{}", p.id, p.files, p.bytes, if env.wide { " (wide)" } else { "" }));
                    Out::json(200, &serde_json::to_value(&p).unwrap_or_default())
                }
                Err(e) => refuse(e),
            }
        }
        "/v1/dev/patch/stage" => match stored() {
            Ok(m) => {
                let idx: usize = q("file").parse().unwrap_or(usize::MAX);
                let Some(o) = m.ops.get(idx).filter(|o| o.action != pt::Action::Delete && o.kind == pt::Kind::File) else { return Out::err(422, "file: the number of a file of the patch that has content") };
                let st = pt::staging_dir(&data, &m.id);
                let real = match std::fs::canonicalize(&st) {
                    Ok(r) => r,
                    Err(e) => return Out::err(500, &e.to_string()),
                };
                let sb = Sandbox::with_roots(&real, &[real.clone()], &[], &[]);
                match files::put(&sb, &pt::staged_name(idx), num(&q("offset")).unwrap_or(0), o.size, &o.sha256, true, None, body) {
                    Ok(v) => Out::json(200, &v),
                    Err((code, v)) => Out::json(code, &v),
                }
            }
            Err(e) => refuse(e),
        },
        "/v1/dev/patch/apply" => {
            let mode = if q("mode") == "next-boot" { pt::Mode::NextBoot } else { pt::Mode::Live };
            match stored().and_then(|m| pt::apply(&env, &m, mode, &cx.key.name).map(|v| (m, v))) {
                Ok((m, v)) => {
                    cx.did(action, &format!("{} {} ({} file(s){})", m.id, if mode == pt::Mode::Live { "live" } else { "next start" }, m.ops.len(), if env.wide { ", wide" } else { "" }));
                    Out::json(200, &v)
                }
                Err(e) => {
                    cx.log(action, &format!("FAILED: {}", e.chars().take(200).collect::<String>()), false);
                    (cx.audit)("devmode.patch.failed", &e.chars().take(200).collect::<String>());
                    Out::err(409, &e)
                }
            }
        }
        "/v1/dev/patch/live" => {
            let Some(h) = pt::live::host() else { return Out::err(404, "this program has no live restart") };
            match stored().and_then(|m| pt::live::push(&env, h, &m, &cx.key.name).map(|v| (m, v))) {
                Ok((m, v)) => {
                    cx.did(action, &format!("{} {} ({}{})", m.id, pt::live::audit_line(&m, &v), "live restart requested", if env.wide { ", wide" } else { "" }));
                    Out::json(200, &v)
                }
                Err(e) => {
                    cx.log(action, &format!("refused: {}", e.chars().take(200).collect::<String>()), false);
                    (cx.audit)("devmode.patch.live.refused", &e.chars().take(200).collect::<String>());
                    Out::err(409, &e)
                }
            }
        }
        "/v1/dev/patch/rollback" => {
            let opt = |k: &str| Some(q(k)).filter(|v| !v.is_empty());
            let (layer, version, commit) = (q("layer"), opt("version"), opt("commit"));
            match pt::rollback_layer(&env, &layer, version.as_deref(), commit.as_deref(), &cx.key.name) {
                Ok(v) => {
                    cx.did(action, &format!("{layer} back to {} @ {}", v["version"].as_str().unwrap_or(""), v["commit"].as_str().unwrap_or("")));
                    Out::json(200, &v)
                }
                Err(e) => refuse(e),
            }
        }
        "/v1/dev/patch/remove" => match pt::remove(&env, &id, &cx.key.name) {
            Ok(v) => {
                cx.did(action, &format!("{id} removed"));
                Out::json(200, &v)
            }
            Err(e) => refuse(e),
        },
        _ => Out::err(404, "not found"),
    }
}

/// The most events one page of `work watch` carries, and how many it carries when the computer does not say.
const WATCH_MAX: usize = 500;
const WATCH_DEFAULT: usize = 100;

/// `iyakki dev work status|digest|watch`: answered from the reader the core put into the developer mode. A device with no reader, or one that is not the
/// work master, says so in words; a read changes nothing and is logged by name only.
fn work_route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String) -> Out {
    let Some(r) = cx.dm.work_reader() else {
        cx.log(action, "no fleet work here", false);
        return Out::err(503, "this computer has no fleet work to read: it is not set up for it");
    };
    let got = match path {
        "/v1/dev/work/status" => match q("id").trim() {
            "" => r.digest(),
            id => r.status(id),
        },
        "/v1/dev/work/digest" => r.digest(),
        _ => {
            let since = match q("since").trim() {
                "" => 0,
                t => match t.parse::<u64>() {
                    Ok(n) => n,
                    Err(_) => return Out::err(422, "since: a whole number (the cursor the last watch gave)"),
                },
            };
            let max = match q("max").trim() {
                "" => WATCH_DEFAULT,
                t => t.parse::<usize>().unwrap_or(WATCH_DEFAULT).clamp(1, WATCH_MAX),
            };
            r.watch(since, max)
        }
    };
    match got {
        Ok(v) => {
            cx.log(action, "", true);
            Out::json(200, &v)
        }
        Err(e) => {
            cx.log(action, &e, false);
            Out::err(409, &e)
        }
    }
}

/// The most a work spec or plan file may be.
const WORK_BODY_MAX: usize = 64 * 1024;

/// `iyakki dev work assign|cancel|pause|resume|plan ...|kill` (F-DEV-21): the `work` scope was checked before this runs. The body is JSON; a spec that
/// holds what looks like a credential is refused, and a `shell` command needs the `shell` scope as well. Each change is audited by id (or the switch's
/// word) and never by what the file said.
fn work_change_route(cx: &Ctx, action: &str, path: &str, body: &[u8]) -> Out {
    let Some(a) = cx.dm.work_actor() else {
        cx.log(action, "no fleet work here", false);
        return Out::err(503, "this computer has no fleet work to change: it is not set up for it");
    };
    if body.len() > WORK_BODY_MAX {
        cx.log(action, "body too big", false);
        return Out::err(413, "the file is too big: at most 64 KiB");
    }
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        return Out::err(422, "the body must be JSON");
    };
    let id_of = |v: &Value| v.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let spec_like = matches!(path, "/v1/dev/work/assign" | "/v1/dev/work/plan/propose");
    if spec_like {
        if !v.is_object() {
            return Out::err(422, "the file must hold one JSON object");
        }
        if crate::credguard::detect(&String::from_utf8_lossy(body)).is_some() {
            return cx_refuse_with(cx, action, 422, "the file holds what looks like a credential: nothing was sent (give a work item the name of a secret, never its value)");
        }
    }
    if path == "/v1/dev/work/assign" && v.get("command").and_then(|c| c.get("name")).and_then(Value::as_str) == Some("shell") {
        if let Err(e) = scopes::check(cx.key, cx.policy, Scope::Shell) {
            return cx.refuse(action, &format!("a shell command as fleet work needs the shell scope as well: {e}"));
        }
    }
    let need_id = |what: &str| id_of(&v).ok_or_else(|| Out::err(422, &format!("{what}: give the item's id as {{\"id\": \"...\"}}")));
    let got: Result<(String, String, Value), Out> = (|| match path {
        "/v1/dev/work/assign" => {
            let id = a.assign(&v).map_err(fail)?;
            Ok((format!("id={id}"), format!("The fleet's work master has {id}. Follow it with `iyakki dev work status {id}`."), json!({"id": id})))
        }
        "/v1/dev/work/cancel" => {
            let id = need_id("cancel")?;
            Ok((format!("id={id}"), a.cancel(&id).map_err(fail)?, json!({})))
        }
        "/v1/dev/work/pause" | "/v1/dev/work/resume" => {
            let id = need_id("pause or resume")?;
            let on = path.ends_with("pause");
            Ok((format!("id={id}"), a.pause(&id, on).map_err(fail)?, json!({})))
        }
        "/v1/dev/work/plan/propose" => {
            let id = a.plan_propose(&v).map_err(fail)?;
            Ok((format!("id={id}"), format!("Plan {id} is drawn: nothing runs until it is accepted (`iyakki dev work plan accept {id}`)."), json!({"id": id})))
        }
        "/v1/dev/work/plan/accept" => {
            let id = need_id("plan accept")?;
            Ok((format!("id={id}"), a.plan_accept(&id).map_err(fail)?, json!({})))
        }
        "/v1/dev/work/plan/reject" => {
            let id = need_id("plan reject")?;
            Ok((format!("id={id}"), a.plan_reject(&id).map_err(fail)?, json!({})))
        }
        _ => {
            let Some(on) = v.get("on").and_then(Value::as_bool) else { return Err(Out::err(422, "kill: say {\"on\": true} or {\"on\": false}")) };
            Ok((format!("on={on}"), a.kill(on).map_err(fail)?, json!({})))
        }
    })()
    ;
    match got {
        Ok((detail, said, extra)) => {
            cx.did(action, &detail);
            let mut o = serde_json::Map::new();
            o.insert("said".into(), json!(said));
            if let Some(m) = extra.as_object() {
                o.extend(m.clone());
            }
            Out::json(200, &Value::Object(o))
        }
        Err(o) => {
            cx.log(action, "refused", false);
            o
        }
    }
}

/// The master said no, in words (not the master, no such item, a wrong state): 409, as the reads answer.
fn fail(e: String) -> Out {
    Out::err(409, &e)
}

fn cx_refuse_with(cx: &Ctx, action: &str, status: u16, why: &str) -> Out {
    cx.log(action, "refused: a credential in the file", false);
    Out::err(status, why)
}
