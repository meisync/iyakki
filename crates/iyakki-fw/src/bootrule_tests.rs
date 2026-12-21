//! KI-3987 (D-FABLE-01): the boot front end and the first-run adopt page each own a rule that exists only while they listen.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use super::*;
use crate::backend::FakeBackend;
use crate::engine::{Clock, Engine, Resolver, Saved, Store};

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

fn rig() -> Handle {
    let mut e = Engine::new(Box::new(FakeBackend::default()), Box::new(Clk), Box::new(NoDns), Box::new(Mem::default()));
    e.boot(false);
    Handle::Own(Arc::new(Mutex::new(e)))
}

fn allows(h: &Handle, src: &str, port: u16) -> bool {
    h.lock().would_allow_tcp(src.parse().unwrap(), port)
}

#[test]
fn a_fresh_machine_keeps_8443_closed_a_listening_boot_front_end_opens_it_for_the_private_networks_and_stopping_closes_it() {
    let h = rig();
    assert!(!allows(&h, "192.168.1.9", 8443) && !allows(&h, "203.0.113.9", 8443), "closed by default");
    let ch = sync(&h, Some(8443), None, false, "boot").unwrap();
    assert!(ch.iter().all(|c| c.0 == "bootweb.firewall.allow" && c.1.contains(REASON_BOOT)), "{ch:?}");
    assert!(allows(&h, "192.168.1.9", 8443) && allows(&h, "10.1.2.3", 8443));
    assert!(!allows(&h, "203.0.113.9", 8443), "a public address is not let in on a computer with a screen");
    assert!(sync(&h, Some(8443), None, false, "boot").unwrap().is_empty(), "steady");
    let ch = sync(&h, None, None, false, "boot").unwrap();
    assert!(!ch.is_empty() && ch.iter().all(|c| c.0 == "bootweb.firewall.removed"), "{ch:?}");
    assert!(!allows(&h, "192.168.1.9", 8443) && !h.lock().config().rules.iter().any(is_boot_rule));
}

#[test]
fn the_adopt_page_has_its_own_rule_and_reason_and_a_computer_with_no_screen_lets_any_address_in_and_says_so() {
    let h = rig();
    sync(&h, None, Some(8443), false, "adopt").unwrap();
    assert!(allows(&h, "192.168.1.9", 8443) && !allows(&h, "203.0.113.9", 8443));
    assert!(h.lock().config().rules.iter().filter(|r| is_boot_rule(r)).all(|r| r.comment == REASON_ADOPT));
    sync(&h, None, None, false, "adopt").unwrap();
    assert!(!allows(&h, "192.168.1.9", 8443));
    // no screen: the web desktop is the only way in, so any address; the reason says so; the other scope's rule goes
    sync(&h, Some(8443), None, true, "boot").unwrap();
    assert!(allows(&h, "203.0.113.9", 8443) && allows(&h, "192.168.1.9", 8443));
    let rules = h.lock().config().rules.clone();
    assert!(rules.iter().filter(|r| is_boot_rule(r)).all(|r| r.comment == REASON_BOOT_ANY && r.comment.contains("any address")), "{rules:?}");
    sync(&h, Some(8443), None, false, "boot").unwrap();
    assert!(!allows(&h, "203.0.113.9", 8443) && allows(&h, "192.168.1.9", 8443), "a screen appeared: private networks only again");
    sync(&h, None, None, true, "boot").unwrap();
    assert!(!allows(&h, "203.0.113.9", 8443));
}

#[test]
fn rules_of_the_person_and_of_the_remote_access_switch_stay_untouched() {
    let h = rig();
    {
        let mut e = h.lock();
        let mut cfg = e.config().clone();
        let mut mine = crate::model::Rule::new(crate::model::Kind::Ip, "192.168.1.5");
        mine.comment = "mine".into();
        cfg.add(mine);
        e.propose(cfg, "t").unwrap();
        e.keep("t").unwrap();
    }
    crate::webrule::sync(&h, Some(8443), "remote access").unwrap();
    sync(&h, Some(8443), None, false, "boot").unwrap();
    sync(&h, None, None, false, "boot").unwrap();
    let rules = h.lock().config().rules.clone();
    assert!(rules.iter().any(|r| r.comment == "mine") && rules.iter().any(crate::webrule::is_web), "{rules:?}");
    assert!(allows(&h, "192.168.1.9", 8443), "the switch's own rule still opens the port");
}

#[test]
fn an_update_switches_off_the_unused_remote_desktop_preset_once_and_leaves_a_used_or_absent_one() {
    let mut cfg = crate::model::Config::default();
    assert!(without_unused_preset(&cfg, false, false).is_none(), "no preset: nothing to do");
    cfg.set_preset(Preset::RemoteDesktop, true);
    assert!(without_unused_preset(&cfg, true, false).is_none(), "the switch listens: the port is used");
    assert!(without_unused_preset(&cfg, false, true).is_none(), "a front end listens: its own rule takes over first, nobody is cut off");
    let off = without_unused_preset(&cfg, false, false).unwrap();
    assert!(off.presets.is_empty());
    cfg.set_preset(Preset::Ssh, true);
    assert_eq!(without_unused_preset(&cfg, false, false).unwrap().presets, vec![Preset::Ssh], "other presets stay");
    assert!(PRESET_CLOSED_NOTICE.contains("8443") && PRESET_CLOSED_NOTICE.contains("open it again"));
}
