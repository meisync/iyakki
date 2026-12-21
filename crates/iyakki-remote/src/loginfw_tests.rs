use super::*;
use iyakki_fw::backend::FakeBackend;
use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Store};
use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

fn rig() -> (Handle, Arc<AtomicI64>) {
    let t = Arc::new(AtomicI64::new(2_000_000));
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk(t.clone())), Box::new(NoDns), Box::new(Mem::default()));
    e.boot(false);
    (Handle::Own(Arc::new(Mutex::new(e))), t)
}

fn allows(h: &Handle, port: u16) -> bool {
    h.lock().would_allow_tcp("192.168.52.20".parse().unwrap(), port)
}

/// KI-4010 with the fake firewall: opens when the form wants the port, audits port only, closes when it stops wanting it (cancel, finish,
/// failure, closed form), and the time limit ends it when nobody does.
#[test]
fn the_port_follows_the_form_and_the_audit_lines_carry_the_port_only() {
    let (h, t) = rig();
    let log = Mutex::new(Vec::<(String, String)>::new());
    let audit = |a: &str, d: &str| log.lock().unwrap().push((a.to_string(), d.to_string()));
    let mut err = String::new();
    // no form: nothing happens
    tick(&h, None, &audit, &mut err);
    assert!(log.lock().unwrap().is_empty() && !allows(&h, 32123));
    // form open
    tick(&h, Some((32123, Duration::from_secs(590))), &audit, &mut err);
    tick(&h, Some((32123, Duration::from_secs(580))), &audit, &mut err);
    assert!(allows(&h, 32123) && !allows(&h, 32124));
    assert_eq!(*log.lock().unwrap(), vec![("extlogin.port.open".to_string(), "TCP 32123, local networks only".to_string())], "one open line, idempotent");
    // cancelled, finished, failed or closed: the form no longer wants it
    tick(&h, None, &audit, &mut err);
    assert!(!allows(&h, 32123));
    assert_eq!(log.lock().unwrap().last().unwrap().0, "extlogin.port.close");
    assert!(log.lock().unwrap().iter().all(|(_, d)| !d.contains("login/") && !d.contains("192.168")), "no address, no token");
    // a core that dies leaves the rule: its own end time closes it
    tick(&h, Some((32200, Duration::from_secs(600))), &audit, &mut err);
    assert!(allows(&h, 32200));
    t.fetch_add(601, Ordering::SeqCst);
    assert!(!allows(&h, 32200));
}
