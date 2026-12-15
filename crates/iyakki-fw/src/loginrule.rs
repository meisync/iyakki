//! The firewall rule of the sign-in's second step (KI-4010): while the sign-in of Claude Code shows "2 Send the code", the small HTTPS page
//! of this computer (the phone relay, `iyakki_agent::extagent::relay`) listens on a port of its own; the phone must reach it, so for the
//! length of that form the firewall lets that one TCP port in from the local networks only. One set of rules at a time, named
//! [`REASON_LOGIN`]; each rule ends at `until` at the latest (the backstop when the program that opened it dies), and the rules are
//! removed the moment nothing is wanted (form closed, sign-in finished, failed or cancelled). Same shape as [`crate::webrule`]; the
//! audit lines are `extlogin.port.open` and `extlogin.port.close` and carry the port only (never a code, a token or the address).

use crate::engine::{Engine, Status};
use crate::model::{Config, Rule};
use crate::service::Handle;

pub const REASON_LOGIN: &str = "agent sign-in, step 2 (closes with the form, ten minutes at most)";
/// The longest the port stays open.
pub const OPEN_SECS: i64 = 600;

pub fn is_login(r: &Rule) -> bool {
    r.comment == REASON_LOGIN
}

/// The rule list with the sign-in rules as wanted (`want`: the port and the time it ends at, `None`: closed) and what changed as
/// `(audit action, detail)`.
pub fn plan(cfg: &Config, want: Option<(u16, i64)>, ipv6: bool) -> (Config, Vec<(String, String)>) {
    let (mut out, ch) = crate::webrule::plan_with(cfg, want.map(|w| w.0), ipv6, REASON_LOGIN, "extlogin.port");
    if let Some((_, until)) = want {
        for r in out.rules.iter_mut().filter(|r| is_login(r) && r.expires == 0) {
            r.expires = until;
        }
    }
    // one line per change of the port, not one per network: the audit says "open" or "close" and the port, nothing else
    let mut lines: Vec<(String, String)> = Vec::new();
    for (a, d) in ch {
        let (action, port) = (if a.ends_with(".allow") { "extlogin.port.open" } else { "extlogin.port.close" }, d.split_whitespace().nth(1).unwrap_or("").to_string());
        let l = (action.to_string(), format!("TCP {port}, local networks only"));
        if !lines.contains(&l) {
            lines.push(l);
        }
    }
    (out, lines)
}

pub fn present(e: &Engine) -> bool {
    e.config().rules.iter().any(|r| is_login(r) && r.enabled)
}

/// Apply [`plan`] to the engine without the 60-second question (one TCP port, private networks only: it cannot cut anybody off). Nothing
/// is done while the person has a change waiting for Keep.
pub fn sync(h: &Handle, want: Option<(u16, i64)>, who: &str) -> Result<Vec<(String, String)>, String> {
    let mut e = h.lock();
    if matches!(e.status(), Status::Pending { .. }) {
        return Ok(vec![]);
    }
    let (new, changes) = plan(e.config(), want, e.ctx().ipv6);
    if new == *e.config() {
        return Ok(vec![]);
    }
    e.propose(new, who)?;
    let _ = e.keep(who);
    Ok(changes)
}

#[cfg(test)]
#[path = "loginrule_tests.rs"]
mod tests;
