//! The sweep that finds a paired device again when its address changed and the multicast lookup is blocked. Fake network, no real device.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use iyakki_mobile_proto::discover::{Answer, Network};

use super::cli_devices;
use super::client::{self, Device, Home};
use super::findbykey::{self, Sweep};

const NOW: i64 = 1_800_000_000;

fn fp(seed: u8) -> String {
    (0..32u8).map(|i| format!("{:02X}", i.wrapping_mul(7).wrapping_add(seed))).collect::<Vec<_>>().join(":")
}

fn dev(name: &str, host: &str, seed: u8) -> Device {
    Device { name: name.into(), host: host.into(), addr: String::new(), port: 7979, fingerprint: fp(seed), account: "admin".into(), paired_at: NOW - 1000, seen_at: NOW - 1000 }
}

fn home(tag: &str) -> Home {
    let d = crate::testdir::unique("findbykey", tag);
    let _ = std::fs::remove_dir_all(&d);
    Home::at(&d)
}

fn ip(s: &str) -> Ipv4Addr {
    s.parse().unwrap()
}

/// Which address answers with which certificate (on any port), and every look that was made.
struct Fake {
    at: HashMap<Ipv4Addr, String>,
    looks: Mutex<Vec<(Ipv4Addr, u16)>>,
    slow: Duration,
}

impl Fake {
    fn new(at: &[(&str, u8)]) -> Fake {
        Fake { at: at.iter().map(|(a, s)| (ip(a), fp(*s))).collect(), looks: Mutex::new(vec![]), slow: Duration::ZERO }
    }
    fn looks(&self) -> usize {
        self.looks.lock().unwrap().len()
    }
}

impl Network for Fake {
    fn probe(&self, host: Ipv4Addr, port: u16, _timeout_ms: u64) -> Option<Answer> {
        self.looks.lock().unwrap().push((host, port));
        if !self.slow.is_zero() {
            std::thread::sleep(self.slow);
        }
        self.at.get(&host).map(|f| Answer { product: "iyakki".into(), version: "0.1".into(), name: "x".into(), fingerprint: f.clone(), clients: true })
    }
}

fn tls(good: &'static str, other: &'static str) -> impl FnMut(&str) -> Result<String, String> {
    move |a: &str| {
        if a == good {
            Ok(format!("answered by {a}"))
        } else if a == other {
            Err("the device's certificate changed (it is 00:11, the one paired was AA:BB): if the device was reinstalled, pair again".into())
        } else {
            Err(format!("cannot reach {a}:7979: timed out"))
        }
    }
}

const OWN: &str = "192.168.52.20";

fn sweeper<'a>(net: &'a Fake) -> impl Fn(&Device) -> Sweep + 'a {
    move |d: &Device| findbykey::sweep_with(net, d, &[ip(OWN)], Duration::from_secs(10))
}

#[test]
fn a_match_on_another_address_is_used_for_this_call_and_saved_with_one_line() {
    let h = home("match");
    let d = dev("macmini", "192.168.52.109", 1);
    h.add(d.clone()).unwrap();
    let net = Fake::new(&[("192.168.52.107", 1), ("192.168.52.60", 2), ("192.168.52.1", 9)]);
    let mut notes = Vec::new();
    let r = client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec![], &sweeper(&net), &mut tls("192.168.52.107", "none"), &mut |n| notes.push(n.to_string())).unwrap();
    assert_eq!(r, "answered by 192.168.52.107");
    assert_eq!(notes, vec!["macmini moved from 192.168.52.109 to 192.168.52.107 (found by looking at the local network)".to_string()]);
    assert_eq!(h.device(Some("macmini")).unwrap().host, "192.168.52.107", "saved");
    // `dev devices` marks it
    let lines = cli_devices::list_lines(&h, NOW + 60);
    assert!(lines[0].contains("ADDRESS UPDATED by looking at the network") && lines[0].contains("192.168.52.109"), "{lines:?}");
    // a later pairing under the same name at another address does not carry the mark
    let mut moved_again = h.device(Some("macmini")).unwrap();
    moved_again.host = "192.168.52.50".into();
    h.add(moved_again).unwrap();
    assert!(!cli_devices::list_lines(&h, NOW + 60)[0].contains("ADDRESS UPDATED"));
}

#[test]
fn no_match_leaves_the_entry_and_says_what_was_looked_at() {
    let h = home("nomatch");
    let d = dev("macmini", "192.168.52.109", 1);
    h.add(d.clone()).unwrap();
    let net = Fake::new(&[("192.168.52.60", 2)]);
    let mut notes = Vec::new();
    let e = client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec![], &sweeper(&net), &mut tls("none", "none"), &mut |n| notes.push(n.to_string())).unwrap_err();
    assert!(e.contains("no device announcing this device's key"), "{e}");
    assert!(e.contains("looked at 192.168.52.0/24") && e.contains("none answered with this device's certificate"), "{e}");
    assert!(notes.is_empty());
    assert_eq!(h.device(None).unwrap().host, "192.168.52.109");
    assert!(!cli_devices::list_lines(&h, NOW)[0].contains("ADDRESS UPDATED"));
}

#[test]
fn a_different_certificate_at_the_saved_address_is_never_trusted() {
    let h = home("othercert");
    let d = dev("macmini", "192.168.52.109", 1);
    h.add(d.clone()).unwrap();
    // another machine took the old address; ours is nowhere
    let net = Fake::new(&[("192.168.52.109", 7)]);
    let mut notes = Vec::new();
    let e = client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec![], &sweeper(&net), &mut tls("none", "192.168.52.109"), &mut |n| notes.push(n.to_string())).unwrap_err();
    assert!(e.contains("a different machine is at 192.168.52.109"), "{e}");
    assert!(notes.is_empty() && h.device(None).unwrap().host == "192.168.52.109");
    // the sweep itself returns no address for it
    assert!(findbykey::sweep_with(&net, &d, &[ip(OWN)], Duration::from_secs(10)).addrs.is_empty());
    // a forged answer cannot claim our certificate: the pinned check of the call still refuses it
    let net2 = Fake::new(&[("192.168.52.77", 1)]);
    let e = client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec![], &sweeper(&net2), &mut tls("none", "192.168.52.77"), &mut |_| {}).unwrap_err();
    assert!(e.contains("a different machine is at 192.168.52.77"), "{e}");
    assert_eq!(h.device(None).unwrap().host, "192.168.52.109");
}

#[test]
fn a_public_address_is_never_swept_and_only_private_ranges_are_planned() {
    let net = Fake::new(&[("8.8.8.8", 1)]);
    let d = dev("cloud", "8.8.8.8", 1);
    let s = findbykey::sweep_with(&net, &d, &[], Duration::from_secs(10));
    assert_eq!(net.looks(), 0, "nothing was looked at");
    assert!(s.addrs.is_empty() && s.said.contains("no private network"), "{}", s.said);
    // a public own address does not add a range either
    assert!(findbykey::plan_hosts("8.8.8.8", &[ip("1.2.3.4")]).is_empty());
    // private: the saved address's /24 and the own /24, own and saved addresses left out, no public host
    let hosts = findbykey::plan_hosts("192.168.52.109", &[ip("10.0.0.5")]);
    assert!(hosts.iter().all(|h| h.octets()[0] == 192 || h.octets()[0] == 10));
    assert_eq!(hosts.len(), 253 + 253);
    assert!(!hosts.contains(&ip("10.0.0.5")) && !hosts.contains(&ip("192.168.52.109")));
    assert!(hosts.contains(&ip("192.168.52.107")) && hosts.contains(&ip("10.0.0.1")));
    // a device paired by a .local name has no saved address: only this computer's /24
    assert_eq!(findbykey::plan_hosts("iyakki-0a1b2c.local", &[ip(OWN)]).len(), 253);
    // a published address that is not private (172.32.x) is not a range
    assert!(findbykey::plan_hosts("172.32.0.9", &[]).is_empty());
    // the scan asks both the service port and the dev port
    let net = Fake::new(&[]);
    findbykey::sweep_with(&net, &dev("m", "192.168.52.109", 1), &[ip(OWN)], Duration::from_secs(10));
    let looks = net.looks.lock().unwrap();
    assert_eq!(looks.len(), 252 * 2, "own and saved addresses are left out");
    assert!(looks.iter().any(|(_, p)| *p == 8443) && looks.iter().any(|(_, p)| *p == 7979));
}

#[test]
fn the_sweep_never_runs_for_a_call_that_succeeded_and_stops_at_its_time() {
    let h = home("quick");
    let d = dev("macmini", "192.168.52.109", 1);
    h.add(d.clone()).unwrap();
    let r = client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec![], &|_| panic!("no sweep"), &mut tls("192.168.52.109", "none"), &mut |_| {}).unwrap();
    assert_eq!(r, "answered by 192.168.52.109");
    // multicast found it: no sweep either
    client::reach_by_key_sweep(&d, Some(&h), &|_| vec![], &|_| vec!["192.168.52.50".into()], &|_| panic!("no sweep"), &mut tls("192.168.52.50", "none"), &mut |_| {}).unwrap();
    // a slow network is cut at the time given
    let mut net = Fake::new(&[]);
    net.slow = Duration::from_millis(250);
    let t = Instant::now();
    let s = findbykey::sweep_with(&net, &dev("m", "192.168.52.109", 1), &[ip(OWN)], Duration::from_millis(400));
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed()); // flaky-ok: the sweep of a whole /24 at 250 ms a look would take over a minute; 3 s only tells it was cut at the 400 ms budget
    assert!(net.looks() < 252 * 2 && s.said.contains("ran out of time"), "{} {}", net.looks(), s.said);
}
