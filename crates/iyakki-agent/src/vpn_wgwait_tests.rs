//! A WireGuard server that never answers (found on real hardware 2026-12-05: a provider file whose `Endpoint` named a whole city
//! of servers while its peer key belonged to one of them). The manager says so after [`iyakki_vpn::wgwait::NO_ANSWER_AFTER`]
//! seconds with the address it tried and the checks a person can do, writes one log line without an address, and names a server
//! name that moved between attempts. Also: the handshake itself always leaves by the network that was there before the tunnel.
//! Fake system layer and fake keys only.

use iyakki_vpn::wgwait::NO_ANSWER_AFTER;

use crate::vpn_mgr::{State, IFNAME};
use crate::vpn_mgr_tests::{conf, import_full, rig, Rig};
use crate::vpn_sys::Sys;

const NOW: u64 = 1_000_000;

fn rename(r: &Rig, host: &str, ips: &[&str]) {
    r.sys.st.lock().unwrap().names.retain(|(h, _)| h != host);
    r.sys.name(host, ips);
}

#[test]
fn after_twenty_seconds_without_a_handshake_the_status_says_what_to_check_and_the_log_gets_one_line() {
    let r = rig("wgwait1");
    let id = import_full(&r, "home");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.mgr.status(&id).state, State::Connecting);
    r.mgr.tick(NOW + NO_ANSWER_AFTER - 1);
    assert_eq!(r.mgr.status(&id).error, None, "not yet: the kernel is still inside its first tries");
    r.mgr.tick(NOW + NO_ANSWER_AFTER);
    let s = r.mgr.status(&id);
    assert_eq!(s.state, State::Connecting, "it keeps trying");
    let e = s.error.expect("an honest word after the wait");
    assert!(e.starts_with("no answer from the server in 20 seconds (tried 203.0.113.9:51820): check that UDP port 51820 is not blocked and that this key is not in use on another device"), "{e}");
    assert!(e.contains("If the name vpn.example.com stands for a group of servers"), "{e}");
    // the seconds count on; the log line is written once and carries no address
    r.mgr.tick(NOW + 47);
    assert!(r.mgr.status(&id).error.unwrap().starts_with("no answer from the server in 47 seconds (tried 203.0.113.9:51820)"));
    let log = r.mgr.log(&id);
    assert_eq!(log.iter().filter(|l| l.contains("No answer from the server in 20 seconds")).count(), 1, "{log:?}");
    assert!(!log.join("|").contains("203.0.113.9"), "{log:?}");
    // the server answers after all: connected, the sentence goes
    r.sys.st.lock().unwrap().handshake = Some(NOW as i64 + 48);
    r.mgr.tick(NOW + 49);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }));
    assert_eq!(r.mgr.status(&id).error, None);
}

#[test]
fn a_server_name_that_gives_another_address_on_the_next_attempt_is_named_as_a_group_of_servers() {
    let r = rig("wgwait2");
    let id = import_full(&r, "city");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.mgr.tick(NOW + 25);
    assert!(!r.mgr.status(&id).error.unwrap().contains("different addresses"), "one address so far");
    // the person presses Retry; the name now gives the next server of the group
    rename(&r, "vpn.example.com", &["203.0.113.10"]);
    r.mgr.retry(&id, NOW + 30);
    r.mgr.tick(NOW + 30 + NO_ANSWER_AFTER);
    let e = r.mgr.status(&id).error.unwrap();
    assert!(e.starts_with("no answer from the server in 20 seconds (tried 203.0.113.10:51820)"), "{e}");
    assert!(e.contains("The name vpn.example.com has given 2 different addresses (203.0.113.9, 203.0.113.10): it stands for a group of servers"), "{e}");
    // a handshake proves the name good: the memory of moved addresses goes
    r.sys.st.lock().unwrap().handshake = Some(NOW as i64 + 60);
    r.mgr.tick(NOW + 61);
    assert!(matches!(r.mgr.status(&id).state, State::Connected { .. }));
    r.sys.st.lock().unwrap().handshake = None;
    r.mgr.retry(&id, NOW + 80);
    r.mgr.tick(NOW + 80 + NO_ANSWER_AFTER);
    assert!(!r.mgr.status(&id).error.unwrap().contains("different addresses"));
    // deleting the profile forgets it too
    r.mgr.remove(&id).unwrap();
}

#[test]
fn an_endpoint_written_as_an_address_gets_no_word_about_names() {
    let r = rig("wgwait3");
    let id = r.mgr.import("addr", conf("0.0.0.0/0", "203.0.113.77:443").as_bytes()).unwrap().profile.id;
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    r.mgr.tick(NOW + NO_ANSWER_AFTER);
    assert_eq!(r.mgr.status(&id).error.as_deref(), Some("no answer from the server in 20 seconds (tried 203.0.113.77:443): check that UDP port 443 is not blocked and that this key is not in use on another device"));
}

/// The loop check. The address the kernel is told to send the handshake to is the one the name gave when the tunnel was built, the
/// name is looked up once per connect, and the routes that exist afterwards send exactly that address out through the old gateway
/// on the real interface (longest prefix wins over the two tunnel halves) while everything else goes into the tunnel.
#[test]
fn the_handshake_leaves_by_the_network_that_was_there_before_the_tunnel() {
    let r = rig("wgwait4");
    let id = import_full(&r, "loop");
    r.mgr.set_enabled(&id, true, NOW).unwrap();
    assert_eq!(r.sys.calls().iter().filter(|c| c.starts_with("resolve ")).count(), 1, "{:?}", r.sys.calls());
    let endpoint = r.sys.wg_status(IFNAME).unwrap().peers[0].endpoint.expect("the kernel got an address, not a name");
    assert_eq!(endpoint.to_string(), "203.0.113.9:51820");
    let routes = r.sys.st.lock().unwrap().routes.clone();
    let via = |dst: &str| -> String {
        let d: std::net::Ipv4Addr = dst.parse().unwrap();
        let mut best: Option<(u8, String)> = None;
        for line in &routes {
            let mut w = line.split(' ');
            let dest = w.next().unwrap();
            let (net, len) = match dest.split_once('/') {
                Some((n, l)) => (n.to_string(), l.parse::<u8>().unwrap()),
                None if dest == "default" => ("0.0.0.0".to_string(), 0),
                None => (dest.to_string(), 32),
            };
            let Ok(net) = net.parse::<std::net::Ipv4Addr>() else { continue };
            let mask = if len == 0 { 0 } else { u32::MAX << (32 - len) };
            if u32::from(d) & mask == u32::from(net) & mask && best.as_ref().is_none_or(|(l, _)| len >= *l) {
                best = Some((len, line.split(" dev ").nth(1).unwrap().to_string()));
            }
        }
        best.map(|b| b.1).unwrap_or_else(|| "the default route".into())
    };
    assert_eq!(via(&endpoint.ip().to_string()), "eth0", "the handshake must not enter the tunnel it is building: {routes:?}");
    assert!(routes.contains(&"203.0.113.9/32 via 192.168.1.1 dev eth0".to_string()), "{routes:?}");
    // the neighbours of the server and the VPN's own DNS do go into the tunnel
    assert_eq!(via("203.0.113.10"), IFNAME);
    assert_eq!(via("10.8.0.1"), IFNAME);
    assert_eq!(via("8.8.8.8"), IFNAME);
}
