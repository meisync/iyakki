//! The firewall rules of the web front ends that the Remote access switch does not own (KI-3987, D-FABLE-01): the one started at boot
//! (`iyakki.web`, `--web`, `IYAKKI_WEB`) and the first-run adopt page. TCP 8443 is closed on a fresh install; each of these two opens its port
//! only while it really listens, by a rule of its own that goes when the listener stops. On a computer with a screen the rule allows the
//! private networks only; on a computer with no screen the web desktop is the only way in, so the rule allows any address and its reason says so.
//! Same shape as [`crate::webrule`] (which it uses); audit actions are `bootweb.firewall.*` and `adoptweb.firewall.*`.

use crate::engine::Status;
use crate::model::{Config, Preset, Rule};
use crate::service::Handle;
use crate::webrule::{plan_any, plan_with};

pub const REASON_BOOT: &str = "boot web front end (closes when it stops)";
pub const REASON_BOOT_ANY: &str = "boot web front end, no screen: any address (closes with it)";
pub const REASON_ADOPT: &str = "first-run set-up page (closes when it ends)";
pub const REASON_ADOPT_ANY: &str = "first-run set-up page, no screen: any address (closes with it)";

pub fn is_boot_rule(r: &Rule) -> bool {
    [REASON_BOOT, REASON_BOOT_ANY, REASON_ADOPT, REASON_ADOPT_ANY].contains(&r.comment.as_str())
}

/// The rule list with the boot front end's and the adopt page's rules as wanted (`boot`, `adopt`: the port each listens on, `None`: closed) and
/// what changed as `(audit action, detail)`. A rule of the other scope (private networks against any address) goes when the scope changes.
pub fn plan(cfg: &Config, boot: Option<u16>, adopt: Option<u16>, headless: bool, ipv6: bool) -> (Config, Vec<(String, String)>) {
    let mut out = cfg.clone();
    let mut all = Vec::new();
    for (port, local, any, prefix) in [(boot, REASON_BOOT, REASON_BOOT_ANY, "bootweb.firewall"), (adopt, REASON_ADOPT, REASON_ADOPT_ANY, "adoptweb.firewall")] {
        let (private, any_port) = if headless { (None, port) } else { (port, None) };
        let (next, ch) = plan_with(&out, private, ipv6, local, prefix);
        all.extend(ch);
        let (next, ch) = plan_any(&next, any_port, ipv6, any, prefix);
        all.extend(ch);
        out = next;
    }
    (out, all)
}

pub fn present(e: &crate::engine::Engine) -> bool {
    e.config().rules.iter().any(|r| is_boot_rule(r) && r.enabled)
}

/// Apply [`plan`] without the 60-second question (one TCP port: opening it cannot cut anybody off). Nothing is done while the person has a
/// change waiting for Keep.
pub fn sync(h: &Handle, boot: Option<u16>, adopt: Option<u16>, headless: bool, who: &str) -> Result<Vec<(String, String)>, String> {
    let mut e = h.lock();
    if matches!(e.status(), Status::Pending { .. }) {
        return Ok(vec![]);
    }
    let (new, changes) = plan(e.config(), boot, adopt, headless, e.ctx().ipv6);
    if new == *e.config() {
        return Ok(vec![]);
    }
    e.propose(new, who)?;
    let _ = e.keep(who);
    Ok(changes)
}

/// The one-time step of an update (an install made before TCP 8443 was closed by default): the Remote desktop preset is on, nothing needs it (the
/// Remote access switch is off and no front end listens), so it is switched off. `None` when there is nothing to do; otherwise the new list.
/// A person who switches the preset on again by hand keeps it: the caller runs this once only.
pub fn without_unused_preset(cfg: &Config, switch_listens: bool, front_end_listens: bool) -> Option<Config> {
    if !cfg.presets.contains(&Preset::RemoteDesktop) || switch_listens || front_end_listens {
        return None;
    }
    let mut out = cfg.clone();
    out.set_preset(Preset::RemoteDesktop, false);
    Some(out)
}

pub const PRESET_CLOSED_NOTICE: &str = "TCP 8443 is closed now: the Remote desktop preset was on but nothing was listening. To open it again, switch Remote access on in Settings, or switch the preset on in Settings, Firewall.";

#[cfg(test)]
#[path = "bootrule_tests.rs"]
mod tests;
