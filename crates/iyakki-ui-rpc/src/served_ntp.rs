//! The clock from the network over the UI socket (F-SDK-6713, KI-1097). The Settings > Time page of the UI program read the agent facade's `ntp()`, which
//! answered the quiet default: the status was empty, setting the clock did nothing and "Ask the network time now" did nothing, and no error showed.
//! Here the core serves the facet as one object, `CoreNtp`, made by the root call `core_ntp` (the pattern of `served_extlogin.rs`).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Administrators: setting the clock (`set_clock`) and any sync that may set it need the administrator rule of the page (`manage_settings`, read from
//!   the core's accounts by `Registry::admin_of`). A person who is not an administrator may still ask the servers: the answer is shown, the clock is not
//!   changed, and a clock that is ahead is not put back.
//! * What the screen names: the server names (at most 8, each the settings' own rule: letters, digits, `.`, `-`, `:`, at most 253 characters), a
//!   yes/no choice to put the clock back, and the seconds to wait (the core keeps 1 to 10). The screen's own closure that would set the clock never
//!   crosses: the core sets the clock itself, with its own facet, and only for an administrator.
//! * The clock value a screen sends is refused unless it is a finite time between 2000 and 2100.
//! * Audit: `ntp.set-clock` and `ntp.sync` with the account and the outcome in words (never a server name, an address or a value of the clock).

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent_api::NtpFacet;
use iyakki_shared::ntp::Status as NtpStatus;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreNtp";
/// The most servers one sync may ask.
const MAX_SERVERS: usize = 8;
/// The earliest and the latest clock a screen may set (2000-01-01 and 2100-01-01, unix seconds).
const CLOCK_MIN: f64 = 946_684_800.0;
const CLOCK_MAX: f64 = 4_102_444_800.0;
/// What a call that the core refuses says about the clock (the page shows it as the status line).
const NOT_ADMIN: &str = "Only an administrator can set the clock.";
const BAD_SERVER: &str = "That time server name is not one the settings accept.";
const TOO_MANY: &str = "Too many time servers: at most 8 in one question.";

/// The core's end: the real facet as the root object `CoreNtp`, made by the root call `core_ntp`.
pub(crate) fn serve_ntp_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_ntp" => ServedParts::need(&root.parts.ntp, "clock from the network").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(NtpObj { facet }))))),
        _ => return None,
    })
}

fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))
}

fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("ntp.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

/// The status as the wire has it: the five fields, a number that is not finite is sent as 0 (JSON has no NaN).
fn enc(s: &NtpStatus) -> Value {
    let fin = |x: f64| if x.is_finite() { x } else { 0.0 };
    json!([s.last_sync, s.server, fin(s.offset), s.message, s.pending_back.map(fin)])
}

fn dec(v: Value) -> Result<NtpStatus, String> {
    let (last_sync, server, offset, message, pending_back): (i64, String, f64, String, Option<f64>) = serde_json::from_value(v).map_err(|e| format!("the status did not come whole: {e}"))?;
    Ok(NtpStatus { last_sync, server, offset, message, pending_back })
}

fn message_only(text: &str) -> NtpStatus {
    NtpStatus { message: text.into(), ..NtpStatus::default() }
}

/// The object the program holds: every call is the core's own facet, held to the account of the connection.
struct NtpObj {
    facet: Arc<dyn NtpFacet>,
}

impl Served for NtpObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "status" => {
                acting(reg)?;
                ser(&enc(&self.facet.status()))
            }
            "set_clock" => {
                let (unix,): (f64,) = de(a)?;
                let me = acting(reg)?;
                if !reg.admin_of(&me)? {
                    audit(reg, "set-clock", &me, "refused: not an administrator");
                    return ser(&Err::<(), String>(NOT_ADMIN.into()));
                }
                if !unix.is_finite() || !(CLOCK_MIN..=CLOCK_MAX).contains(&unix) {
                    audit(reg, "set-clock", &me, "refused: the time is out of range");
                    return ser(&Err::<(), String>("That time is not one the clock can be set to.".into()));
                }
                let r = self.facet.set_clock(unix);
                audit(reg, "set-clock", &me, if r.is_ok() { "set" } else { "failed" });
                ser(&r)
            }
            "sync_once" => {
                let (servers, force_back, secs): (Vec<String>, bool, f64) = de(a)?;
                let me = acting(reg)?;
                if servers.len() > MAX_SERVERS {
                    return ser(&enc(&message_only(TOO_MANY)));
                }
                if servers.iter().any(|s| !iyakki_shared::ntp::valid_server(s)) {
                    return ser(&enc(&message_only(BAD_SERVER)));
                }
                let admin = reg.admin_of(&me)?;
                // a person who is not an administrator asks the servers and is told the answer; the clock is not changed, nor put back
                let force = force_back && admin;
                let wait = if secs.is_finite() { secs.clamp(1.0, 10.0) } else { 4.0 };
                let apply = move |unix: f64| -> Result<(), String> {
                    if admin {
                        self.facet.set_clock(unix)
                    } else {
                        Err(NOT_ADMIN.into())
                    }
                };
                let st = self.facet.sync_once(&servers, force, Duration::from_secs_f64(wait), &apply);
                audit(reg, "sync", &me, &format!("{} server(s), {}", servers.len(), if admin { "by an administrator" } else { "asked, not set" }));
                ser(&enc(&st))
            }
            "reset_status" => {
                acting(reg)?;
                self.facet.reset_status();
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The clock as the UI program has it: asks the core for everything, and holds no closure of its own (the core sets the clock).
pub struct RemoteNtp {
    rpc: Rpc,
    obj: u64,
}

impl RemoteNtp {
    /// Ask the core for its clock object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteNtp>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_ntp", json!([]))?;
        Ok(Arc::new(RemoteNtp { rpc: rpc.clone(), obj }))
    }
}

impl Drop for RemoteNtp {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl NtpFacet for RemoteNtp {
    fn status(&self) -> NtpStatus {
        match self.rpc.call::<Value>(IFACE, self.obj, "status", json!([])).and_then(dec) {
            Ok(s) => s,
            Err(why) => message_only(&why),
        }
    }
    fn set_clock(&self, unix: f64) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, "set_clock", json!([unix])).unwrap_or_else(|e| Err(e))
    }
    /// The closure `apply` never crosses: the core sets the clock with its own facet, for an administrator only.
    fn sync_once(&self, servers: &[String], force_back: bool, timeout: Duration, _apply: &dyn Fn(f64) -> Result<(), String>) -> NtpStatus {
        match self.rpc.call::<Value>(IFACE, self.obj, "sync_once", json!([servers, force_back, timeout.as_secs_f64()])).and_then(dec) {
            Ok(s) => s,
            Err(why) => message_only(&why),
        }
    }
    fn reset_status(&self) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "reset_status", json!([]));
    }
}

/// What the program has when the core serves no clock: every answer says why, in words (never the quiet default).
pub struct RefusingNtp(pub String);

impl NtpFacet for RefusingNtp {
    fn status(&self) -> NtpStatus {
        message_only(&self.0)
    }
    fn set_clock(&self, _unix: f64) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn sync_once(&self, _servers: &[String], _force_back: bool, _timeout: Duration, _apply: &dyn Fn(f64) -> Result<(), String>) -> NtpStatus {
        message_only(&self.0)
    }
}
