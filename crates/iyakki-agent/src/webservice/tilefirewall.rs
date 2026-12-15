//! The `firewall` domain of the browser tile host (F-SDK-262): what the FIREWALL tile (`iyakki-app-firewall`, the wire is written in its `core_port.rs`) asks of the
//! core, answered over the SDK's `FirewallPort`: the facts of the firewall engine (on, off, a change waiting for Keep or Undo, the incoming rules, the outgoing
//! part, problems, the connections blocked lately) and the request to open the rules page. The domain only reads: the rules change on the Settings page, with the
//! 60-second Keep/Undo and the approvals of that page. The real port is [`ServicesFirewall`], over the same engine and block log the shell's screen reads, and
//! it writes the audit lines (`firewall.tile.read` with the headline, `firewall.tile.open_settings`) inside the call, as the shell's port does.

use super::tiledomain::{lock, TileDomain};
use iyakki_ui_sdk::firewall::{FirewallPort, FwError, FwFacts, FwOutgoing, FwStatus};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn status_json(s: &FwStatus) -> Value {
    match s {
        FwStatus::On => json!({ "kind": "on" }),
        FwStatus::Pending { secs_left } => json!({ "kind": "pending", "secs_left": secs_left }),
        FwStatus::Off => json!({ "kind": "off" }),
        FwStatus::OffThisBoot => json!({ "kind": "off_this_boot" }),
        FwStatus::NotProtected(w) => json!({ "kind": "not_protected", "why": w }),
        FwStatus::Unavailable(w) => json!({ "kind": "unavailable", "why": w }),
    }
}

/// The facts in the wire form the tile's `CoreFirewall` decodes.
pub fn facts_json(f: &FwFacts) -> Value {
    json!({
        "status": status_json(&f.status),
        "open_rules": f.open_rules,
        "outgoing": f.outgoing.as_ref().map(|o| json!({ "block_by_default": o.block_by_default, "rules": o.rules, "forwards": o.forwards, "port_forwards": o.port_forwards })),
        "last_error": f.last_error,
        "warnings": f.warnings,
        "blocked_recent": f.blocked_recent,
    })
}

fn refused(e: FwError) -> String {
    json!({ "error": e.sentence() }).to_string()
}

/// Run one call of the tile on a port; the text is the JSON `CoreFirewall` decodes. The port writes the audit lines itself.
pub fn call_on(port: &mut dyn FirewallPort, method: &str, json: &str) -> Result<String, String> {
    serde_json::from_str::<Value>(json).map_err(|_| "the arguments are not JSON".to_string())?;
    Ok(match method {
        "facts" => match port.facts() {
            Ok(f) => facts_json(&f).to_string(),
            Err(e) => refused(e),
        },
        "open_rules" => match port.open_rules() {
            Ok(()) => json!({}).to_string(),
            Err(e) => refused(e),
        },
        _ => return Err("unknown method".into()),
    })
}

/// One person's FIREWALL domain over a port.
pub struct FirewallDomain(Mutex<Box<dyn FirewallPort + Send>>);

impl FirewallDomain {
    pub fn new(port: Box<dyn FirewallPort + Send>) -> FirewallDomain {
        FirewallDomain(Mutex::new(port))
    }
}

impl TileDomain for FirewallDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

/// The engine's view and the number of connections blocked lately as the tile's plain facts (the same reading as the shell's `facts_of`).
pub fn facts_of(v: &iyakki_fw::engine::View, blocked_recent: usize) -> FwFacts {
    use iyakki_fw::engine::Status;
    let o = &v.config.outgoing;
    FwFacts {
        status: match &v.status {
            Status::On => FwStatus::On,
            Status::Pending { secs_left } => FwStatus::Pending { secs_left: *secs_left },
            Status::Off => FwStatus::Off,
            Status::OffThisBoot => FwStatus::OffThisBoot,
            Status::NotProtected(w) => FwStatus::NotProtected(w.clone()),
            Status::Unavailable(w) => FwStatus::Unavailable(w.clone()),
        },
        open_rules: v.config.rules.iter().filter(|r| r.enabled).count(),
        outgoing: o.enabled.then(|| FwOutgoing { block_by_default: o.block_by_default, rules: o.rules.len(), forwards: o.forwards.len(), port_forwards: o.port_forwards.len() }),
        last_error: v.last_error.clone(),
        warnings: v.warnings.clone(),
        blocked_recent,
    }
}

/// The firewall engine of this process and its block log, for the signed-in person. Only reads; opening the rules page writes the audit line (the browser has no
/// shell to ask: the person opens the Settings tile themself).
pub struct ServicesFirewall {
    handle: iyakki_fw::service::Handle,
    log: Arc<iyakki_fw::blocked::BlockLog>,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ServicesFirewall {
    pub fn new(audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesFirewall {
        ServicesFirewall { handle: iyakki_fw::service::Handle::Global, log: iyakki_fw::service::block_log(), audit }
    }

    #[cfg(test)]
    /// Over an engine of a test (its own fakes) and a log.
    pub fn over(handle: iyakki_fw::service::Handle, log: Arc<iyakki_fw::blocked::BlockLog>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesFirewall {
        ServicesFirewall { handle, log, audit }
    }
}

impl FirewallPort for ServicesFirewall {
    fn facts(&mut self) -> Result<FwFacts, FwError> {
        let f = facts_of(&self.handle.lock().view(), self.log.recent().len());
        (self.audit)("firewall.tile.read", f.status.headline());
        Ok(f)
    }

    fn open_rules(&mut self) -> Result<(), FwError> {
        (self.audit)("firewall.tile.open_settings", "");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::firewall::MemFirewall;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    fn busy() -> FwFacts {
        FwFacts {
            status: FwStatus::Pending { secs_left: 42 },
            open_rules: 2,
            outgoing: Some(FwOutgoing { block_by_default: true, rules: 3, forwards: 1, port_forwards: 2 }),
            last_error: Some("table busy".into()),
            warnings: vec!["Port 22 is open to every network.".into()],
            blocked_recent: 7,
        }
    }

    #[test]
    fn the_facts_leave_in_the_wire_the_tile_reads_and_every_state_has_its_word() {
        let mut m = MemFirewall::new(busy());
        let v = j(call_on(&mut m, "facts", "{}"));
        assert_eq!((v["status"]["kind"].as_str(), v["status"]["secs_left"].as_i64(), v["open_rules"].as_u64(), v["blocked_recent"].as_u64()), (Some("pending"), Some(42), Some(2), Some(7)));
        assert_eq!((v["outgoing"]["rules"].as_u64(), v["outgoing"]["block_by_default"].as_bool(), v["last_error"].as_str(), v["warnings"][0].as_str()), (Some(3), Some(true), Some("table busy"), Some("Port 22 is open to every network.")));
        assert_eq!(m.audit(), vec![("firewall.tile.read".to_string(), "ON".to_string())], "the port wrote the audit line of the read");
        for (s, kind) in [(FwStatus::On, "on"), (FwStatus::Off, "off"), (FwStatus::OffThisBoot, "off_this_boot"), (FwStatus::NotProtected("x".into()), "not_protected"), (FwStatus::Unavailable("y".into()), "unavailable")] {
            let mut f = busy();
            f.status = s;
            f.outgoing = None;
            m.set_facts(f);
            let v = j(call_on(&mut m, "facts", "{}"));
            assert_eq!(v["status"]["kind"], kind);
            assert!(v["outgoing"].is_null());
        }
    }

    #[test]
    fn opening_the_rules_page_is_one_audited_call_and_a_port_that_does_not_answer_is_refused_in_words() {
        let mut m = MemFirewall::new(busy());
        assert_eq!(j(call_on(&mut m, "open_rules", "{}")), json!({}));
        assert_eq!(m.opened(), 1);
        m.set_down(true);
        assert_eq!(j(call_on(&mut m, "facts", "{}"))["error"], "The firewall state is not available now.");
        assert_eq!(j(call_on(&mut m, "open_rules", "{}"))["error"], "The firewall state is not available now.");
        assert!(call_on(&mut m, "nope", "{}").is_err());
        assert!(call_on(&mut m, "facts", "not json").is_err());
    }

    #[test]
    fn the_real_port_reads_an_engine_and_the_block_log_and_writes_the_audit_lines() {
        use iyakki_fw::backend::FakeBackend;
        use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Store};
        struct C;
        impl Clock for C {
            fn now(&self) -> i64 {
                5_000_000
            }
        }
        struct D;
        impl Resolver for D {
            fn resolve(&self, _: &str) -> Result<Vec<std::net::IpAddr>, String> {
                Err("no".into())
            }
        }
        struct S;
        impl Store for S {
            fn load(&self) -> Result<Option<Saved>, String> {
                Ok(None)
            }
            fn save(&self, _: &Saved) -> Result<(), String> {
                Ok(())
            }
        }
        let mut eng = Engine::new(Box::new(FakeBackend::default()), Box::new(C), Box::new(D), Box::new(S));
        eng.boot(false);
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let mut p = ServicesFirewall::over(iyakki_fw::service::Handle::Own(Arc::new(Mutex::new(eng))), iyakki_fw::blocked::BlockLog::new(), Arc::new(move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"))));
        let f = p.facts().unwrap();
        assert_eq!((f.status.clone(), f.blocked_recent, f.open_rules), (FwStatus::On, 0, 0));
        p.open_rules().unwrap();
        let l = lines.lock().unwrap();
        assert_eq!(l.len(), 2);
        assert!(l[0] == "firewall.tile.read|ON" && l[1] == "firewall.tile.open_settings|", "{l:?}");
    }
}
