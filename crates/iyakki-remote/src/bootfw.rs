//! Keeps the firewall rules of the web front ends that the Remote access switch does not own in step with them (KI-3987, D-FABLE-01): the
//! front end started at boot and the first-run adopt page. TCP 8443 is closed on a fresh install; once a second the core looks at which of
//! those two listen (`iyakki_shared::webaccess::boot_doors`) and `iyakki_fw::bootrule` opens exactly that port, for the private networks on a
//! computer with a screen and for any address on one with none, and takes the rule away when the listener stops. Audit lines are
//! `bootweb.firewall.allow|removed` and `adoptweb.firewall.allow|removed`.
//!
//! An update of an existing install also does one step, once: when the Remote desktop preset is on and nothing needs it (the Remote access switch is
//! off and no front end listens) the preset is switched off, with an audit line and a notice. The marker file `firewall-web-preset-checked` in the
//! data folder makes it once: a person who switches the preset on by hand afterwards keeps it.

use std::path::Path;

use iyakki_fw::bootrule;
use iyakki_fw::service::Handle;
use iyakki_shared::webaccess::DoorKind;

pub const MARKER: &str = "firewall-web-preset-checked";
/// The first look at the preset waits this long after the start, so a front end that starts a moment later is seen first.
pub const SETTLE_SECS: u64 = 20;

/// One look at the rules. `last_error` keeps the same failure from being audited every second.
pub fn tick(h: &Handle, doors: &[(u16, DoorKind)], headless: bool, audit: &dyn Fn(&str, &str), last_error: &mut String) {
    // a window on somebody else's computer, or a process that never applied the rules, has no firewall of ours to change
    if !h.lock().managed() {
        return;
    }
    let port = |k: DoorKind| doors.iter().find(|(_, d)| *d == k).map(|(p, _)| *p);
    match bootrule::sync(h, port(DoorKind::Boot), port(DoorKind::Adopt), headless, "web front end") {
        Ok(changes) => {
            last_error.clear();
            for (a, d) in changes {
                audit(&a, &d);
            }
        }
        Err(e) => {
            if *last_error != e {
                audit("bootweb.firewall.failed", &e);
                *last_error = e;
            }
        }
    }
}

/// The one-time step of an update. Returns the notice to show when the preset was switched off. Never fails silently: a refusal of the firewall
/// is audited and tried again at the next start (the marker is written only when the step is settled).
pub fn migrate_preset(h: &Handle, data: &Path, switch_listens: bool, front_end_listens: bool, audit: &dyn Fn(&str, &str)) -> Option<String> {
    let marker = data.join(MARKER);
    if marker.exists() || !h.lock().managed() {
        return None;
    }
    let settle = |note: &str| {
        if let Err(e) = std::fs::write(&marker, note) {
            audit("firewall.web_preset.failed", &format!("the marker could not be written: {e}"));
        }
    };
    let mut e = h.lock();
    if matches!(e.status(), iyakki_fw::engine::Status::Pending { .. }) {
        return None;
    }
    let Some(new) = bootrule::without_unused_preset(e.config(), switch_listens, front_end_listens) else {
        // nothing to switch off now; when a listener is what keeps it, look again at the next start
        if !(switch_listens || front_end_listens) {
            settle("nothing to do");
        }
        return None;
    };
    match e.propose(new, "update") {
        Ok(()) => {
            let _ = e.keep("update");
            settle("preset switched off");
            audit("firewall.web_preset.closed", bootrule::PRESET_CLOSED_NOTICE);
            Some(bootrule::PRESET_CLOSED_NOTICE.to_string())
        }
        Err(err) => {
            audit("firewall.web_preset.failed", &err);
            None
        }
    }
}

/// The watcher the core starts: one thread, once a second.
pub fn spawn(data: std::path::PathBuf, audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>) {
    let _ = std::thread::Builder::new().name("iyakki-boot-fw".into()).spawn(move || {
        let started = std::time::Instant::now();
        let mut last = String::new();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let doors = iyakki_shared::webaccess::boot_doors();
            tick(&Handle::Global, &doors, !iyakki_shared::webaccess::has_screen(), &*audit, &mut last);
            if started.elapsed().as_secs() >= SETTLE_SECS {
                let switch = iyakki_shared::webaccess::read_status(&data);
                let listens = !doors.is_empty();
                let switch_listens = switch.listening && !switch.boot;
                if let Some(notice) = migrate_preset(&Handle::Global, &data, switch_listens, listens, &*audit) {
                    log::warn!("firewall: {notice}");
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "bootfw_tests.rs"]
mod tests;
