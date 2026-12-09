//! Keeps the firewall's allow rule for the fleet channel in step with the fleet (KI-5991; `iyakki_fw::fleetrule` has the rule): while
//! this computer is in a fleet, or waits to join one, and its channel listens, TCP on that port is allowed from the local networks;
//! when the fleet is left or the channel is closed the rule is removed. Looked at every two seconds with the developer-mode watcher.
//! Changes go to the audit log as `fleet.firewall.allow` and `fleet.firewall.removed` (a network, the port and the reason; no key, no code).

use iyakki_agent::fleet_hub::Hub;
use iyakki_fw::fleetrule::sync;
use iyakki_fw::service::Handle;

/// The port the channel needs open now: it listens and this computer is in a fleet or has a join waiting.
pub fn wanted_port(hub: &Hub) -> Option<u16> {
    let st = hub.status();
    let port = st.listening?;
    (!st.fleets.is_empty() || !st.pending.is_empty()).then_some(port)
}

/// One look. `last_error` keeps the same failure from being audited every two seconds.
pub fn tick(hub: Option<&Hub>, h: &Handle, audit: &dyn Fn(&str, &str), last_error: &mut String) {
    // a window on somebody else's computer, or a process that never applied the rules, has no firewall of ours to change
    if !h.lock().managed() {
        return;
    }
    let want = hub.and_then(wanted_port);
    match sync(h, want, "fleet") {
        Ok(changes) => {
            last_error.clear();
            for (a, d) in changes {
                audit(&a, &d);
            }
        }
        Err(e) => {
            if *last_error != e {
                audit("fleet.firewall.failed", &e);
                *last_error = e;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_agent::fleet::{FixedSource, Heartbeat};
    use iyakki_fw::backend::FakeBackend;
    use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Store};
    use iyakki_fw::fleetrule::{is_fleet, present};
    use std::net::IpAddr;
    use std::sync::{Arc, Mutex};

    struct Clk;
    impl Clock for Clk {
        fn now(&self) -> i64 {
            1_900_000_000
        }
    }
    struct NoDns;
    impl Resolver for NoDns {
        fn resolve(&self, _: &str) -> Result<Vec<IpAddr>, String> {
            Err("none".into())
        }
    }
    #[derive(Default)]
    struct Mem(Mutex<Option<Saved>>);
    impl Store for Mem {
        fn load(&self) -> Result<Option<Saved>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, s: &Saved) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(s.clone());
            Ok(())
        }
    }

    fn fw() -> Handle {
        let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk), Box::new(NoDns), Box::new(Mem::default()));
        e.boot(false);
        Handle::Own(Arc::new(Mutex::new(e)))
    }

    fn run(hub: &Hub, h: &Handle) -> Vec<String> {
        let log = Mutex::new(Vec::new());
        let mut err = String::new();
        tick(Some(hub), h, &|a, d| log.lock().unwrap().push(format!("{a}: {d}")), &mut err);
        log.into_inner().unwrap()
    }

    #[test]
    fn ki5991_creating_a_fleet_opens_the_channel_port_for_the_local_network_and_leaving_or_closing_removes_it() {
        let dir = std::env::temp_dir().join(format!("iyakki-fleetfw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Arc::new(Hub::load(&dir).unwrap());
        let h = fw();
        // listening alone, in no fleet: nothing is opened
        let port = hub.start_node("127.0.0.1:0", Arc::new(FixedSource(Heartbeat::default()))).unwrap().port();
        assert!(run(&hub, &h).is_empty() && !present(&h.lock()));
        // a fleet is created: the port is opened for the private networks, audited without a secret
        let fid = hub.create_fleet("lab", "alpha").unwrap();
        let log = run(&hub, &h);
        assert!(!log.is_empty() && log.iter().all(|l| l.starts_with("fleet.firewall.allow: TCP ") && l.contains(&format!("TCP {port} from "))), "{log:?}");
        assert!(!log.iter().any(|l| l.to_lowercase().contains("code") || l.to_lowercase().contains("key")));
        assert!(h.lock().would_allow_tcp("192.168.77.12".parse().unwrap(), port) && !h.lock().would_allow_tcp("8.8.8.8".parse().unwrap(), port));
        assert!(run(&hub, &h).is_empty(), "steady");
        // the fleet is left: the rule goes
        hub.leave(&fid).unwrap();
        hub.settle();
        let log = run(&hub, &h);
        assert!(!log.is_empty() && log.iter().all(|l| l.starts_with("fleet.firewall.removed")), "{log:?}");
        assert!(!h.lock().config().rules.iter().any(is_fleet));
        // a new fleet, then the channel is closed: the rule goes too
        hub.create_fleet("lab2", "alpha").unwrap();
        assert!(!run(&hub, &h).is_empty() && present(&h.lock()));
        hub.stop_node();
        assert!(run(&hub, &h).iter().all(|l| l.starts_with("fleet.firewall.removed")) && !present(&h.lock()));
        // an engine that never booted (a window on somebody else's computer) is not touched
        let idle = Handle::Own(Arc::new(Mutex::new(Engine::new(Box::new(FakeBackend::default()), Box::new(Clk), Box::new(NoDns), Box::new(Mem::default())))));
        assert!(run(&hub, &idle).is_empty());
    }
}
