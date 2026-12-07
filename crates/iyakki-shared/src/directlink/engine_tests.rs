//! The engine over the made-up machine: its own report is what authorize, pair and speed act on, the code is checked, and the wire form of the
//! report goes there and back without a title, state or button it does not know.

use std::net::Ipv4Addr;
use std::sync::Arc;

use super::*;
use crate::directlink::fake::{iface, FakeEnv};
use crate::directlink::tb::{Device, Kind, TbView};
use crate::directlink::{beacon, Hello, Snapshot};

fn beacon() -> beacon::Beacon {
    beacon::Beacon { host: "other-box".into(), version: "0.1.0-test".into(), role: "target".into(), dev_on: true, pairing_open: true, mac: "02:aa:bb:cc:dd:ee".into(), id: "ffeeddccbbaa99887766554433221100".into(), port: 7979, ip6: None }
}

fn cable() -> Arc<FakeEnv> {
    let env = Arc::new(FakeEnv::new());
    env.with(|s| {
        let mut i = iface("thunderbolt0", "thunderbolt-net", "02:11:22:33:44:55", true, true);
        i.ipv4 = vec![Ipv4Addr::new(169, 254, 5, 6)];
        s.ifaces = vec![i];
        s.tb = TbView { controller_present: true, driver_loaded: true, security: "user".into(), devices: vec![Device { name: "0-1".into(), kind: Kind::XDomain, authorized: None, vendor: "IYAKKI".into(), model: "other-box".into(), unique_id: "aa-bb".into(), rx_gbps: Some(20.0), tx_gbps: Some(20.0), lanes: Some(2) }], ..TbView::default() };
        s.snapshot = Some(Snapshot { at: 1000, links: vec![], peers: vec![Peer { iface: "thunderbolt0".into(), addr: Ipv4Addr::new(169, 254, 7, 7), addr6: None, beacon: beacon(), last_seen: 999 }] });
        s.hello = Ok(Hello { name: "other-box".into(), version: "0.1.0-test".into(), fingerprint: "AA:BB:CC:DD".into(), pairing_open: true });
    });
    env
}

#[test]
fn a_code_is_short_plain_and_not_empty() {
    assert_eq!(check_code("  K7QFM-2XPRT \n").unwrap(), "K7QFM-2XPRT");
    assert!(check_code("").is_err());
    assert!(check_code("   ").is_err());
    assert!(check_code(&"x".repeat(MAX_CODE_CHARS + 1)).is_err());
    assert!(check_code("ab\u{0}cd").is_err());
    assert!(check_code("ab\ncd").is_err());
}

#[test]
fn pairing_acts_on_the_engines_own_check_and_a_bad_code_never_reaches_the_machine() {
    let env = cable();
    let e = EnvEngine::new(env.clone());
    // no check yet: the engine looks itself, the screen sends no report
    let why = e.pair("wrong-code").expect_err("a wrong code paired");
    assert!(why.contains("wrong"), "{why}");
    assert!(e.pair("a\u{7}b").is_err());
    assert_eq!(env.calls().iter().filter(|c| c.starts_with("pair ")).count(), 1, "the bad code reached the machine: {:?}", env.calls());
    assert_eq!(e.pair("K7QFM-2XPRT").unwrap(), "Paired with other-box.");
}

#[test]
fn the_speed_is_kept_for_the_next_check_and_the_diagnostic_comes_from_the_engines_own_report() {
    let env = cable();
    let e = EnvEngine::new(env.clone());
    assert!(e.diagnostic().is_none(), "a diagnostic before any check");
    let r = e.check();
    assert!(r.peer.is_some(), "{}", r.last);
    e.pair("K7QFM-2XPRT").unwrap();
    env.with(|s| s.speed = Ok(SpeedSample { bytes: 64 << 20, secs: 0.5 }));
    let s = e.speed().expect("speed after pairing");
    assert!(s.sample.gbit_per_s() > 1.0);
    let again = e.check();
    assert!(again.checks.iter().any(|c| c.id == "speed" && c.state == State::Pass), "the kept speed is not in the next check: {:?}", again.checks);
    assert!(e.diagnostic().unwrap().contains("IYAKKI direct link report"));
}

#[test]
fn the_report_goes_through_the_wire_form_and_back() {
    let env = cable();
    let e = EnvEngine::new(env);
    let r = e.check();
    let json = serde_json::to_string(&ReportWire::from_report(&r)).unwrap();
    let back: ReportWire = serde_json::from_str(&json).unwrap();
    assert_eq!(back.into_report().unwrap(), r);
}

#[test]
fn a_wire_report_with_an_unknown_step_state_or_button_is_refused() {
    let base = ReportWire::from_report(&empty_report("x"));
    let mut a = base.clone();
    a.checks[0].id = "root-shell".into();
    assert!(a.into_report().is_err());
    let mut b = base.clone();
    b.checks[0].state = "maybe".into();
    assert!(b.into_report().is_err());
    let mut c = base.clone();
    c.checks[0].action = Some("authorize ../../etc".into());
    assert!(c.into_report().is_err());
    let mut d = base;
    d.checks[0].action = Some("format-disk".into());
    assert!(d.into_report().is_err());
}

#[test]
fn the_speed_goes_through_the_wire_form_and_back() {
    let s = Speed { sample: SpeedSample { bytes: 100, secs: 2.0 }, rtt_ms: Some(0.3) };
    assert_eq!(SpeedWire::from_speed(&s).into_speed(), s);
}

#[test]
fn the_watch_names_whether_the_other_computer_appeared() {
    let env = cable();
    let e = EnvEngine::new(env);
    let (found, words) = e.watch(5);
    assert!(found, "{words}");
}
