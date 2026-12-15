//! FIREWALL on the UI SDK, the shell's side: the FIREWALL app's `FirewallPort` over the firewall engine, the block log and the audit log, for the
//! person the tile was opened by. The app is the crate `iyakki-app-firewall`; the tile that carries it is `sdk_apps::FirewallTile`. It is the only
//! FIREWALL: the older tile (`iyakki-tile-firewall`, its adapter `firewall_tile.rs`) was deleted (docs/development/SDK-MIGRATION-FIREWALL-NOTES.md).
//!
//! The port only reads the engine. Opening Settings -> Firewall is a request the shell takes after the key (`App::take_jump`); the rules change
//! there, with the 60-second Keep/Undo and the approvals of that page. Both calls write the audit line the older tile wrote.

use std::sync::Arc;

use iyakki_fw::blocked::BlockLog;
use iyakki_fw::engine::{Status, View};
use iyakki_fw::service::Handle;
use iyakki_ui_sdk::firewall::{FirewallPort, FwError, FwFacts, FwOutgoing, FwStatus};

/// The FIREWALL tile's accent (the colour the older tile had, kept so the shell's tile looks the same).
pub const ACCENT: [u8; 4] = iyakki_app_firewall::ACCENT;

use super::sdk_apps::Asked;

fn status_of(s: &Status) -> FwStatus {
    match s {
        Status::On => FwStatus::On,
        Status::Pending { secs_left } => FwStatus::Pending { secs_left: *secs_left },
        Status::Off => FwStatus::Off,
        Status::OffThisBoot => FwStatus::OffThisBoot,
        Status::NotProtected(w) => FwStatus::NotProtected(w.clone()),
        Status::Unavailable(w) => FwStatus::Unavailable(w.clone()),
    }
}

/// The engine's view and the number of connections blocked lately as the app's plain facts.
pub fn facts_of(v: &View, blocked_recent: usize) -> FwFacts {
    let o = &v.config.outgoing;
    FwFacts {
        status: status_of(&v.status),
        open_rules: v.config.rules.iter().filter(|r| r.enabled).count(),
        outgoing: o.enabled.then(|| FwOutgoing { block_by_default: o.block_by_default, rules: o.rules.len(), forwards: o.forwards.len(), port_forwards: o.port_forwards.len() }),
        last_error: v.last_error.clone(),
        warnings: v.warnings.clone(),
        blocked_recent,
    }
}

pub struct CoreFirewallPort {
    handle: Handle,
    log: Arc<BlockLog>,
    user: String,
    audit: Arc<dyn iyakki_agent_api::AuditApi>,
    asked: Asked,
}

impl CoreFirewallPort {
    pub fn new(handle: Handle, log: Arc<BlockLog>, audit: Arc<dyn iyakki_agent_api::AuditApi>, user: &str, asked: Asked) -> CoreFirewallPort {
        CoreFirewallPort { handle, log, user: user.to_string(), audit, asked }
    }
}

impl FirewallPort for CoreFirewallPort {
    fn facts(&mut self) -> Result<FwFacts, FwError> {
        let f = facts_of(&self.handle.lock().view(), self.log.recent().len());
        self.audit.record(&self.user, "firewall.tile.read", f.status.headline());
        Ok(f)
    }
    fn open_rules(&mut self) -> Result<(), FwError> {
        self.audit.record(&self.user, "firewall.tile.open_settings", "");
        *self.asked.lock().unwrap_or_else(|e| e.into_inner()) = Some("settings\ttab:firewall".to_string());
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use iyakki_fw::backend::FakeBackend;
    use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Store};
    use iyakki_fw::outbound::OutConfig;
    use iyakki_ui_sdk::firewall::{summary, Tone};
    use std::sync::Mutex;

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
    #[derive(Default)]
    struct S(Mutex<Option<Saved>>);
    impl Store for S {
        fn load(&self) -> Result<Option<Saved>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, s: &Saved) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(s.clone());
            Ok(())
        }
    }

    pub(in crate::apps) fn handle() -> Handle {
        let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(C), Box::new(D), Box::new(S::default()));
        e.boot(false);
        Handle::Own(Arc::new(Mutex::new(e)))
    }

    fn view_with(f: impl FnOnce(&mut View)) -> View {
        let h = handle();
        let mut v = h.lock().view();
        f(&mut v);
        v
    }

    // the three engine-facing tests of the older adapter (deleted with it), over the app's facts

    #[test]
    fn the_words_follow_the_state_and_say_bad_news_plainly() {
        let on = summary(&facts_of(&view_with(|_| {}), 0));
        assert_eq!(on[0].tone, Tone::Good);
        assert!(on[0].text.starts_with("The firewall is ON"));
        assert!(on.iter().any(|l| l.text == "Outgoing: not filtered (everything may leave)."));
        let off = summary(&facts_of(&view_with(|v| v.status = Status::Off), 0));
        assert_eq!(off[0].tone, Tone::Bad);
        let np = summary(&facts_of(&view_with(|v| v.status = Status::NotProtected("no kernel table".into())), 0));
        assert!(np[0].text.contains("NOT PROTECTED") && np[0].text.contains("no kernel table"));
        let pend = summary(&facts_of(&view_with(|v| v.status = Status::Pending { secs_left: 42 }), 0));
        assert!(pend[0].text.contains("42 seconds"));
    }

    #[test]
    fn the_outgoing_part_and_the_blocked_count_are_counted_in_words() {
        let v = view_with(|v| v.config.outgoing = OutConfig { enabled: true, block_by_default: true, ..OutConfig::default() });
        let l = summary(&facts_of(&v, 1));
        assert!(l.iter().any(|x| x.text.contains("blocked unless a rule allows it") && x.text.contains("0 rules")));
        assert!(l.iter().any(|x| x.text == "1 connection blocked lately."));
        assert!(summary(&facts_of(&v, 3)).iter().any(|x| x.text == "3 connections blocked lately."));
    }

    #[test]
    fn the_port_reads_the_engine_records_the_audit_lines_and_asks_the_shell_for_the_rules_page_once() {
        let cx = crate::apps::tests::cx_with_admin_store("fwsdk");
        let asked: Asked = Default::default();
        let mut p = CoreFirewallPort::new(handle(), BlockLog::new(), cx.audit.clone(), &cx.session.user, asked.clone());
        let f = p.facts().unwrap();
        assert_eq!(f.status, FwStatus::On);
        assert!(asked.lock().unwrap().is_none(), "reading asks for nothing");
        p.open_rules().unwrap();
        assert_eq!(asked.lock().unwrap().take().as_deref(), Some("settings\ttab:firewall"));
        assert!(asked.lock().unwrap().is_none());
    }
}
