use super::*;
use iyakki_fw::backend::FakeBackend;
use iyakki_fw::engine::{Clock, Engine, Resolver, Saved, Store};
use iyakki_fw::model::{Config, Preset};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

struct Clk;
impl Clock for Clk {
    fn now(&self) -> i64 {
        2_000_000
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

fn rig(cfg: Config) -> Handle {
    let mem = Mem::default();
    *mem.0.lock().unwrap() = Some(Saved { config: cfg, resolved: Default::default() });
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk), Box::new(NoDns), Box::new(mem));
    e.boot(false);
    Handle::Own(Arc::new(Mutex::new(e)))
}

fn allows(h: &Handle, src: &str) -> bool {
    h.lock().would_allow_tcp(src.parse().unwrap(), 8443)
}

fn dir(tag: &str) -> iyakki_testkit::TestRoot {
    iyakki_testkit::TestRoot::new(tag)
}

#[test]
fn the_rule_lives_exactly_as_long_as_the_door_each_door_has_its_own_and_every_change_is_audited() {
    let h = rig(Config::default());
    let log = Mutex::new(Vec::<String>::new());
    let audit = |a: &str, d: &str| log.lock().unwrap().push(format!("{a}: {d}"));
    let mut last = String::new();
    assert!(!allows(&h, "192.168.1.9"), "closed on a fresh install");
    tick(&h, &[(8443, DoorKind::Boot)], false, &audit, &mut last);
    assert!(allows(&h, "192.168.1.9") && !allows(&h, "203.0.113.9"), "private networks only");
    assert!(log.lock().unwrap().iter().all(|l| l.starts_with("bootweb.firewall.allow: ") && l.contains("boot web front end")), "{:?}", log.lock().unwrap());
    // the door closes (Stop, or the listener ends): the rule goes
    tick(&h, &[], false, &audit, &mut last);
    assert!(!allows(&h, "192.168.1.9"));
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("bootweb.firewall.removed: ")));
    // the adopt page is its own door with its own audit prefix
    tick(&h, &[(8443, DoorKind::Adopt)], false, &audit, &mut last);
    assert!(allows(&h, "192.168.1.9"));
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("adoptweb.firewall.allow: ") && l.contains("first-run set-up page")));
    tick(&h, &[], false, &audit, &mut last);
    assert!(!allows(&h, "192.168.1.9") && last.is_empty());
}

#[test]
fn a_computer_with_no_screen_lets_any_address_reach_its_boot_front_end_and_the_list_says_so() {
    let h = rig(Config::default());
    let mut last = String::new();
    tick(&h, &[(8443, DoorKind::Boot)], true, &|_, _| {}, &mut last);
    assert!(allows(&h, "203.0.113.9") && allows(&h, "192.168.1.9"));
    assert!(h.lock().config().rules.iter().any(|r| r.comment.contains("no screen: any address")));
    tick(&h, &[], true, &|_, _| {}, &mut last);
    assert!(!allows(&h, "203.0.113.9"), "gone with the listener");
}

#[test]
fn an_update_switches_off_an_unused_preset_once_with_an_audit_line_and_a_notice_and_a_hand_made_preset_stays() {
    let mut old = Config::default();
    old.set_preset(Preset::RemoteDesktop, true);
    let d = dir("migrate");
    let h = rig(old.clone());
    let log = Mutex::new(Vec::<String>::new());
    let audit = |a: &str, x: &str| log.lock().unwrap().push(format!("{a}: {x}"));
    assert!(allows(&h, "192.168.1.9"), "an old install had the port open");
    // a front end listens or the switch is on: nothing is cut off, and the step waits for the next start
    assert!(migrate_preset(&h, d.path(), false, true, &audit).is_none() && migrate_preset(&h, d.path(), true, false, &audit).is_none());
    assert!(allows(&h, "192.168.1.9") && !d.path().join(MARKER).exists());
    // nothing needs it: switched off, with the notice and the audit line
    let notice = migrate_preset(&h, d.path(), false, false, &audit).expect("a notice");
    assert!(notice.contains("8443") && notice.contains("open it again"));
    assert!(!allows(&h, "192.168.1.9") && h.lock().config().presets.is_empty());
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("firewall.web_preset.closed: ")), "{:?}", log.lock().unwrap());
    assert!(d.path().join(MARKER).exists());
    // the person switches it on by hand: the step does not run again
    {
        let mut e = h.lock();
        let mut c = e.config().clone();
        c.set_preset(Preset::RemoteDesktop, true);
        e.propose(c, "person").unwrap();
        let _ = e.keep("person");
    }
    assert!(migrate_preset(&h, d.path(), false, false, &audit).is_none());
    assert!(allows(&h, "192.168.1.9"), "kept");
    // a fresh install has nothing to switch off and still settles
    let d2 = dir("fresh");
    assert!(migrate_preset(&rig(Config::default()), d2.path(), false, false, &audit).is_none() && d2.path().join(MARKER).exists());
}
