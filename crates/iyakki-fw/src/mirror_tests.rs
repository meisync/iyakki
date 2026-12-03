//! The UI program's mirror of the core's firewall (F-SPLIT-10): a mirror engine over a [`LocalFirewall`] that holds a real engine with fakes. Nothing
//! here touches the machine's firewall.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use crate::backend::FakeBackend;
use crate::blocked::{BlockLog, Blocked};
use crate::engine::{Clock, Engine, Resolver, Saved, Status, Store};
use crate::model::{Config, Preset};
use crate::remote::{FirewallApi, LocalFirewall, State, STATE_VERSION};
use crate::service::Handle;

#[derive(Clone)]
struct Clk(Arc<AtomicI64>);
impl Clock for Clk {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}
struct NoDns;
impl Resolver for NoDns {
    fn resolve(&self, _: &str) -> Result<Vec<std::net::IpAddr>, String> {
        Err("no dns in this test".into())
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

struct Core {
    api: Arc<LocalFirewall>,
    handle: Handle,
    clock: Clk,
    log: Arc<BlockLog>,
}

fn core() -> Core {
    let clock = Clk(Arc::new(AtomicI64::new(1_000_000)));
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(clock.clone()), Box::new(NoDns), Box::new(Mem::default()));
    e.sync_dns = false;
    e.boot(false);
    let handle = Handle::Own(Arc::new(Mutex::new(e)));
    let log = BlockLog::new();
    Core { api: Arc::new(LocalFirewall::new(handle.clone(), log.clone())), handle, clock, log }
}

/// A backend that must never be asked: the mirror holds one only because an engine needs one.
struct Never;
impl crate::backend::Backend for Never {
    fn replace(&mut self, _: &crate::ruleset::Ruleset) -> Result<(), crate::backend::BackendError> {
        panic!("a mirror must never put rules in the kernel")
    }
    fn remove(&mut self) -> Result<(), crate::backend::BackendError> {
        panic!("a mirror must never take rules out of the kernel")
    }
    fn counters(&mut self) -> Result<(u64, u64), crate::backend::BackendError> {
        panic!("a mirror must never read the kernel")
    }
    fn replace_out(&mut self, _: &[crate::nl::tablegen::TableSpec]) -> Result<(), crate::backend::BackendError> {
        panic!("a mirror must never put rules in the kernel")
    }
}

/// The program's engine over the core's api, on the same clock (it is the same machine).
fn mirror(c: &Core) -> Engine {
    let mut e = Engine::new(Box::new(Never), Box::new(c.clock.clone()), Box::new(NoDns), Box::new(crate::service::ElsewhereStore));
    e.set_remote(c.api.clone());
    e.load_state(c.api.state().unwrap()).unwrap();
    e
}

#[test]
fn the_mirror_shows_the_cores_firewall_and_a_change_goes_to_the_core_with_its_sixty_second_keep() {
    let c = core();
    let mut m = mirror(&c);
    assert!(m.managed(), "the core booted its engine, so the mirror says it is managed");
    assert_eq!(m.status(), c.handle.lock().status());
    let mut cfg = m.config().clone();
    cfg.set_preset(Preset::WebServer, true);
    m.propose(cfg, "admin").unwrap();
    // the change is in the CORE's engine, waiting for Keep, and the mirror shows the same
    assert!(matches!(c.handle.lock().status(), Status::Pending { .. }), "{:?}", c.handle.lock().status());
    assert!(c.handle.lock().config().has(Preset::WebServer));
    assert!(matches!(m.status(), Status::Pending { .. }));
    c.clock.0.fetch_add(20, Ordering::SeqCst);
    assert_eq!(m.status(), Status::Pending { secs_left: 40 }, "the seconds left count down on the program's side between two answers");
    m.keep("admin").unwrap();
    assert_eq!(c.handle.lock().status(), Status::On);
    assert_eq!(m.status(), Status::On);
    assert!(c.handle.lock().state().events.iter().any(|l| l.contains("firewall.keep") && l.contains("admin")), "the core's own log says who kept it");
}

#[test]
fn revert_emergency_off_and_dns_refresh_reach_the_core_and_its_refusals_come_back_in_its_words() {
    let c = core();
    let mut m = mirror(&c);
    let mut cfg = m.config().clone();
    cfg.set_preset(Preset::MediaServer, true);
    m.propose(cfg, "admin").unwrap();
    m.revert_by("admin", "admin pressed Revert").unwrap();
    assert!(!c.handle.lock().config().has(Preset::MediaServer), "the core took the change back");
    assert!(!m.config().has(Preset::MediaServer));
    let e = m.revert_by("admin", "again").unwrap_err();
    assert!(e.contains("nothing to revert"), "the core's own sentence: {e}");
    m.disable_now("admin").unwrap();
    assert_eq!(c.handle.lock().status(), Status::Off);
    assert_eq!(m.status(), Status::Off);
    m.request_dns_refresh_by("admin").unwrap();
    assert!(m.revert("no name").is_err(), "a revert that names nobody is refused, never made up");
}

#[test]
fn a_mirror_never_runs_a_timer_or_boots_a_table_of_its_own() {
    let c = core();
    let mut m = mirror(&c);
    let before = m.status();
    m.tick();
    m.boot(true);
    m.network_changed();
    assert_eq!(m.status(), before, "boot with the off flag on the mirror changed nothing (and the backend that panics was never asked)");
}

struct Dead;
impl FirewallApi for Dead {
    fn state(&self) -> Result<State, String> {
        Err("nobody is signed in".into())
    }
    fn propose(&self, _: &str, _: Config) -> Result<State, String> {
        Err("the core does not answer".into())
    }
    fn keep(&self, _: &str) -> Result<State, String> {
        Err("the core does not answer".into())
    }
    fn revert(&self, _: &str, _: &str) -> Result<State, String> {
        Err("the core does not answer".into())
    }
    fn disable_now(&self, _: &str) -> Result<State, String> {
        Err("the core does not answer".into())
    }
    fn refresh_dns(&self, _: &str) -> Result<(), String> {
        Err("the core does not answer".into())
    }
    fn counters(&self) -> Option<(u64, u64)> {
        None
    }
    fn rule_counts(&self) -> Vec<crate::ruleset::RuleCount> {
        Vec::new()
    }
    fn blocked(&self) -> Vec<Blocked> {
        Vec::new()
    }
    fn clear_blocked(&self, _: &str) -> Result<(), String> {
        Err("the core does not answer".into())
    }
}

#[test]
fn the_mirror_that_cannot_read_the_core_says_so_and_is_never_off() {
    let mut e = crate::service::elsewhere_engine();
    e.set_remote(Arc::new(Dead));
    e.mirror_failed("nobody is signed in");
    assert!(matches!(e.status(), Status::Unavailable(ref w) if w.contains("kept by the core") && w.contains("not been read from it yet")), "{:?}", e.status());
    assert!(!e.managed(), "not read: no alert on the top bar for a firewall nobody has seen");
    let err = e.propose(Config::default(), "admin").unwrap_err();
    assert!(err.contains("does not answer"), "{err}");
    assert!(e.disable_now("admin").is_err());
    assert!(e.request_dns_refresh_by("admin").is_err());
}

#[test]
fn a_state_of_another_version_is_refused_in_words_and_changes_nothing() {
    let c = core();
    let mut m = mirror(&c);
    let before = m.config().clone();
    let mut s = c.api.state().unwrap();
    s.version = STATE_VERSION + 1;
    let e = m.load_state(s).unwrap_err();
    assert!(e.contains("update IYAKKI"), "{e}");
    assert_eq!(m.config(), &before);
}

#[test]
fn the_blocked_log_of_the_program_is_the_cores_list_newest_first() {
    let c = core();
    for i in 0..3u16 {
        c.log.push(Blocked { at: 100 + i64::from(i) * 60, src: "192.168.0.9".parse().unwrap(), proto: 6, dport: 1000 + i, count: 1 });
    }
    let program = BlockLog::new();
    program.replace(c.api.blocked());
    assert_eq!(program.recent(), c.log.recent());
    assert_eq!(program.recent()[0].dport, 1002, "newest first, the same as in the core");
    program.clear();
    assert!(program.recent().is_empty());
}

#[test]
fn clearing_the_list_by_a_person_reaches_the_cores_own_log() {
    let c = core();
    c.log.push(Blocked { at: 1, src: "10.0.0.1".parse().unwrap(), proto: 17, dport: 53, count: 1 });
    c.api.clear_blocked("admin").unwrap();
    assert!(c.log.recent().is_empty());
}
