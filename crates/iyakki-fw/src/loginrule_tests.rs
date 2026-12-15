//! KI-4010: the port of the sign-in's step 2 is open for the form only, local networks only, one rule set, with a time limit.

use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use super::*;
use crate::backend::FakeBackend;
use crate::engine::{Clock, Engine, Resolver, Saved, Store};
use crate::service::Handle;

struct Clk(Arc<AtomicI64>);
impl Clock for Clk {
    fn now(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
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

const T0: i64 = 2_000_000;

fn rig() -> (Handle, Arc<AtomicI64>) {
    let t = Arc::new(AtomicI64::new(T0));
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk(t.clone())), Box::new(NoDns), Box::new(Mem::default()));
    e.boot(false);
    (Handle::Own(Arc::new(Mutex::new(e))), t)
}

fn allows(h: &Handle, src: &str, port: u16) -> bool {
    h.lock().would_allow_tcp(src.parse().unwrap(), port)
}

fn count(h: &Handle) -> usize {
    h.lock().config().rules.iter().filter(|r| is_login(r)).count()
}

#[test]
fn the_port_opens_for_the_local_networks_only_and_the_audit_line_names_the_port_alone() {
    let (h, _t) = rig();
    let ch = sync(&h, Some((32123, T0 + OPEN_SECS)), "sign-in").unwrap();
    assert_eq!(ch, vec![("extlogin.port.open".to_string(), "TCP 32123, local networks only".to_string())], "{ch:?}");
    assert!(allows(&h, "192.168.68.20", 32123) && allows(&h, "10.1.2.3", 32123));
    assert!(!allows(&h, "8.8.8.8", 32123) && !allows(&h, "192.168.68.20", 32124) && !allows(&h, "192.168.68.20", 22));
    assert!(h.lock().config().rules.iter().filter(|r| is_login(r)).all(|r| r.expires == T0 + OPEN_SECS));
}

#[test]
fn opening_again_is_idempotent_and_a_new_port_replaces_the_old_one() {
    let (h, _t) = rig();
    sync(&h, Some((32123, T0 + OPEN_SECS)), "sign-in").unwrap();
    let n = count(&h);
    assert!(sync(&h, Some((32123, T0 + OPEN_SECS)), "sign-in").unwrap().is_empty());
    assert_eq!(count(&h), n);
    let ch = sync(&h, Some((32200, T0 + OPEN_SECS)), "sign-in").unwrap();
    assert!(ch.iter().any(|c| c.0 == "extlogin.port.close") && ch.iter().any(|c| c.0 == "extlogin.port.open"), "{ch:?}");
    assert_eq!(count(&h), n, "one open set at a time");
    assert!(!allows(&h, "192.168.68.20", 32123) && allows(&h, "192.168.68.20", 32200));
}

#[test]
fn closing_removes_every_rule_and_leaves_the_persons_own_and_the_other_services_alone() {
    let (h, _t) = rig();
    {
        let mut e = h.lock();
        let mut c = e.config().clone();
        let mut mine = crate::model::Rule::new(crate::model::Kind::Ip, "192.168.50.99");
        mine.comment = "my laptop".into();
        c.add(mine);
        let (c, _) = crate::fleetrule::plan(&c, Some(7671), false);
        e.propose(c, "me").unwrap();
        e.keep("me").unwrap();
    }
    sync(&h, Some((32123, T0 + OPEN_SECS)), "sign-in").unwrap();
    let ch = sync(&h, None, "sign-in").unwrap();
    assert_eq!(ch, vec![("extlogin.port.close".to_string(), "TCP 32123, local networks only".to_string())], "{ch:?}");
    assert_eq!(count(&h), 0);
    let e = h.lock();
    assert!(e.config().rules.iter().any(|r| r.comment == "my laptop") && e.config().rules.iter().any(crate::fleetrule::is_fleet));
    drop(e);
    assert!(sync(&h, None, "sign-in").unwrap().is_empty(), "closing twice says nothing");
}

#[test]
fn the_backstop_time_ends_the_rule_even_when_nobody_closes_it() {
    let (h, t) = rig();
    sync(&h, Some((32123, T0 + OPEN_SECS)), "sign-in").unwrap();
    assert!(allows(&h, "192.168.68.20", 32123));
    t.fetch_add(OPEN_SECS + 1, Ordering::SeqCst);
    assert!(!allows(&h, "192.168.68.20", 32123), "an expired rule lets nothing in");
}
