//! Keeps the firewall's rule for the sign-in's step 2 in step with the sign-in form (KI-4010): once a second the core asks the relay
//! (`iyakki_agent::extagent::relay::firewall_want`) whether a form waits for a code and on which port, and opens or closes that one port
//! to the local networks (`iyakki_fw::loginrule`). The rule also carries a time limit, so a core that dies leaves nothing open for longer
//! than ten minutes. Audit: `extlogin.port.open` and `extlogin.port.close` (the port only).

use iyakki_fw::service::Handle;

/// One look. `last_error` keeps the same failure from being audited every second.
pub fn tick(h: &Handle, want: Option<(u16, std::time::Duration)>, audit: &dyn Fn(&str, &str), last_error: &mut String) {
    // a window on somebody else's computer, or a process that never applied the rules, has no firewall of ours to change
    if !h.lock().managed() {
        return;
    }
    let until = want.map(|(p, d)| (p, h.lock().now() + d.as_secs().min(iyakki_fw::loginrule::OPEN_SECS as u64) as i64));
    match iyakki_fw::loginrule::sync(h, until, "sign-in") {
        Ok(changes) => {
            last_error.clear();
            for (a, d) in changes {
                audit(&a, &d);
            }
        }
        Err(e) => {
            if *last_error != e {
                audit("extlogin.port.failed", &e);
                *last_error = e;
            }
        }
    }
}

/// The watcher the core starts: one thread, once a second.
pub fn spawn(audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>) {
    let _ = std::thread::Builder::new().name("iyakki-login-fw".into()).spawn(move || {
        let mut last = String::new();
        let mut had = false;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let want = iyakki_agent::extagent::relay::firewall_want();
            // nothing was ever wanted: do not even look at the firewall
            if want.is_none() && !had {
                continue;
            }
            tick(&iyakki_fw::service::Handle::Global, want, &*audit, &mut last);
            had = want.is_some();
        }
    });
}

#[cfg(test)]
#[path = "loginfw_tests.rs"]
mod tests;
