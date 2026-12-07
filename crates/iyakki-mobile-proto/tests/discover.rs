//! Find computers (F-MOB-60): the pure rules of looking for IYAKKI computers on a private network (a VPN's, or home's), against a pretend network.
use iyakki_mobile_proto::discover::*;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

fn ip(s: &str) -> Ipv4Addr {
    s.parse().unwrap()
}

const FP: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn answer(name: &str) -> Answer {
    Answer { product: "IYAKKI".into(), version: "0.1.0".into(), name: name.into(), fingerprint: FP.into(), clients: true }
}

/// A pretend network: which hosts answer on which port, and what was asked.
struct Fake {
    up: Vec<(Ipv4Addr, u16, Answer)>,
    asked: Mutex<Vec<(Ipv4Addr, u16)>>,
    live: AtomicUsize,
    peak: AtomicUsize,
}

impl Fake {
    fn new(up: Vec<(Ipv4Addr, u16, Answer)>) -> Fake {
        Fake { up, asked: Mutex::new(vec![]), live: AtomicUsize::new(0), peak: AtomicUsize::new(0) }
    }
}

impl Network for Fake {
    fn probe(&self, host: Ipv4Addr, port: u16, timeout_ms: u64) -> Option<Answer> {
        assert_eq!(timeout_ms, TIMEOUT_MS, "every probe carries the bounded timeout");
        let now = self.live.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(1));
        self.asked.lock().unwrap().push((host, port));
        self.live.fetch_sub(1, Ordering::SeqCst);
        self.up.iter().find(|(h, p, _)| *h == host && *p == port).map(|(_, _, a)| a.clone())
    }
}

#[test]
fn only_private_ranges_are_ever_looked_at_and_the_size_is_bounded() {
    for ok in ["10.0.0.0/24", "192.168.68.0/24", "172.16.5.0/24", "172.31.255.0/24", "10.8.0.0/22", "192.168.1.7/32"] {
        let c = parse_cidr(ok).unwrap_or_else(|e| panic!("{ok}: {e:?}"));
        assert!(hosts(&c).is_ok(), "{ok}");
    }
    for public in ["8.8.8.0/24", "172.32.0.0/24", "172.15.0.0/24", "100.64.0.0/24", "1.1.1.1/32", "0.0.0.0/0", "192.169.0.0/24", "11.0.0.0/24"] {
        assert_eq!(hosts(&parse_cidr(public).unwrap()).unwrap_err(), DiscoverError::NotPrivate, "{public}");
    }
    // a range that is private but starts outside, or runs out of it, is refused: a /8 of 10.x is private yet far too big
    assert_eq!(hosts(&parse_cidr("10.0.0.0/8").unwrap()).unwrap_err(), DiscoverError::TooBig);
    assert_eq!(hosts(&parse_cidr("10.0.0.0/21").unwrap()).unwrap_err(), DiscoverError::TooBig);
    assert_eq!(hosts(&parse_cidr("192.168.0.0/16").unwrap()).unwrap_err(), DiscoverError::TooBig);
    // the largest allowed is a /22: 1022 hosts, never the network or the broadcast address
    let big = hosts(&parse_cidr("10.1.4.0/22").unwrap()).unwrap();
    assert_eq!((big.len(), big[0], *big.last().unwrap()), (1022, ip("10.1.4.1"), ip("10.1.7.254")));
    assert!(big.len() <= MAX_HOSTS);
    let small = hosts(&parse_cidr("192.168.68.0/24").unwrap()).unwrap();
    assert_eq!((small.len(), small[0], *small.last().unwrap()), (254, ip("192.168.68.1"), ip("192.168.68.254")));
    assert_eq!(hosts(&parse_cidr("192.168.1.7/32").unwrap()).unwrap(), vec![ip("192.168.1.7")]);
    // an address with host bits set is the range it is in
    assert_eq!(hosts(&parse_cidr("192.168.68.77/24").unwrap()).unwrap().len(), 254);
}

#[test]
fn a_range_is_read_strictly() {
    for bad in ["", "10.0.0.0", "10.0.0.0/", "10.0.0.0/33", "10.0.0.0/-1", "10.0.0/24", "10.0.0.256/24", "ten/24", "10.0.0.0/24 ", "10.0.0.0/24/1", "10.0.0.0/ 24", "::1/64"] {
        assert!(parse_cidr(bad).is_err(), "{bad:?} must not parse");
    }
    assert_eq!(parse_cidr("10.0.0.0/24").unwrap().prefix(), 24);
    assert!(is_private(ip("10.1.2.3")) && is_private(ip("172.20.0.1")) && is_private(ip("192.168.0.1")));
    assert!(!is_private(ip("127.0.0.1")) && !is_private(ip("169.254.1.1")) && !is_private(ip("100.100.100.100")) && !is_private(ip("224.0.0.1")));
}

#[test]
fn an_answer_is_read_for_the_five_things_it_may_say_and_nothing_else() {
    let good = format!(r#"{{"product":"IYAKKI","version":"0.1.0-alpha.14","name":"Desk","fingerprint":"{FP}","clients":true}}"#);
    let a = parse_answer(good.as_bytes()).unwrap();
    assert_eq!((a.name.as_str(), a.version.as_str(), a.fingerprint.as_str(), a.clients), ("Desk", "0.1.0-alpha.14", FP, true));
    // an unknown field is ignored (a newer computer), never believed
    let more = format!(r#"{{"product":"IYAKKI","version":"1","name":"D","fingerprint":"{FP}","clients":false,"secret":"x","users":["ann"]}}"#);
    let b = parse_answer(more.as_bytes()).unwrap();
    assert!(!b.clients);
    assert!(!format!("{b:?}").contains("secret"));
    for bad in [
        r#"{"product":"Other","version":"1","name":"D","fingerprint":"AA","clients":true}"#.to_string(),
        format!(r#"{{"product":"IYAKKI","version":"1","name":"D","fingerprint":"{}","clients":true}}"#, FP.to_uppercase()),
        format!(r#"{{"product":"IYAKKI","version":"1","name":"D","fingerprint":"{}","clients":true}}"#, &FP[..60]),
        format!(r#"{{"product":"IYAKKI","version":"1","fingerprint":"{FP}","clients":true}}"#),
        "not json".to_string(),
        "".to_string(),
        format!(r#"{{"product":"IYAKKI","version":"1","name":"{}","fingerprint":"{FP}","clients":true}}"#, "n".repeat(MAX_ANSWER)),
    ] {
        assert!(parse_answer(bad.as_bytes()).is_err(), "{bad:.80}");
    }
    // a name with control characters or markup is made plain: it is shown on a screen
    let odd = format!("{{\"product\":\"IYAKKI\",\"version\":\"1\",\"name\":\"<b>Desk\\n\\u0007 one</b>\",\"fingerprint\":\"{FP}\",\"clients\":true}}");
    let c = parse_answer(odd.as_bytes()).unwrap();
    assert!(!c.name.contains(['<', '>', '\n', '\u{7}']), "{:?}", c.name);
    assert!(c.name.contains("Desk") && c.name.chars().count() <= MAX_NAME);
    assert_eq!(short_fingerprint(FP), "01:23:45:67:89:ab");
    assert_eq!(short_fingerprint("zz"), "");
}

#[test]
fn a_scan_asks_every_host_on_every_port_once_with_at_most_32_at_a_time_and_finds_the_computers() {
    let net = Fake::new(vec![(ip("192.168.68.20"), 8443, answer("Desk")), (ip("192.168.68.31"), 9443, answer("Laptop"))]);
    let cancel = AtomicBool::new(false);
    let r = scan(&net, &[parse_cidr("192.168.68.0/24").unwrap()], &[8443, 9443], &cancel, &|_| {}).unwrap();
    assert_eq!(r.probed, 254 * 2);
    assert!(!r.cancelled);
    let names: Vec<(&str, &str)> = r.found.iter().map(|f| (f.addr.as_str(), f.answer.name.as_str())).collect();
    assert_eq!(names, [("192.168.68.20:8443", "Desk"), ("192.168.68.31:9443", "Laptop")], "sorted by address, each with its port");
    let asked = net.asked.lock().unwrap();
    let mut all: Vec<_> = asked.clone();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 254 * 2, "each host and port once");
    assert!(asked.iter().all(|(h, _)| is_private(*h)), "only private addresses");
    assert!(net.peak.load(Ordering::SeqCst) <= PARALLEL, "never more than {PARALLEL} at once, saw {}", net.peak.load(Ordering::SeqCst));
    assert!(net.peak.load(Ordering::SeqCst) > 1, "and it does go in parallel");
}

#[test]
fn a_scan_refuses_a_public_or_too_large_range_before_it_asks_anything() {
    let net = Fake::new(vec![]);
    let cancel = AtomicBool::new(false);
    assert_eq!(scan(&net, &[parse_cidr("8.8.8.0/24").unwrap()], &[8443], &cancel, &|_| {}).unwrap_err(), DiscoverError::NotPrivate);
    assert_eq!(scan(&net, &[parse_cidr("10.0.0.0/16").unwrap()], &[8443], &cancel, &|_| {}).unwrap_err(), DiscoverError::TooBig);
    // two ranges together may not pass the bound either
    let two = [parse_cidr("10.0.0.0/22").unwrap(), parse_cidr("10.0.4.0/22").unwrap()];
    assert_eq!(scan(&net, &two, &[8443], &cancel, &|_| {}).unwrap_err(), DiscoverError::TooBig);
    assert!(scan(&net, &[], &[8443], &cancel, &|_| {}).is_err(), "nothing to look at is said, not silently nothing");
    assert!(scan(&net, &[parse_cidr("10.0.0.0/24").unwrap()], &[], &cancel, &|_| {}).is_err());
    assert!(scan(&net, &[parse_cidr("10.0.0.0/24").unwrap()], &[0], &cancel, &|_| {}).is_err(), "port 0 is not a port");
    assert!(net.asked.lock().unwrap().is_empty(), "no packet was sent for a refused range");
}

#[test]
fn cancel_stops_the_scan_soon_and_what_was_found_so_far_is_kept() {
    let net = Fake::new(vec![(ip("10.8.0.2"), 8443, answer("Home"))]);
    let cancel = AtomicBool::new(false);
    let seen = AtomicUsize::new(0);
    let r = scan(&net, &[parse_cidr("10.8.0.0/22").unwrap()], &[8443], &cancel, &|p| {
        seen.store(p.done, Ordering::SeqCst);
        if p.done >= 100 {
            cancel.store(true, Ordering::SeqCst);
        }
    })
    .unwrap();
    assert!(r.cancelled);
    assert!(r.probed >= 100 && r.probed < 100 + 2 * PARALLEL, "stopped within one round of workers, probed {}", r.probed);
    assert_eq!(net.asked.lock().unwrap().len(), r.probed);
    assert!(r.found.iter().all(|f| f.answer.name == "Home"));
    // a scan cancelled before it starts asks nothing
    let net2 = Fake::new(vec![]);
    let c2 = AtomicBool::new(true);
    let r2 = scan(&net2, &[parse_cidr("10.8.0.0/24").unwrap()], &[8443], &c2, &|_| {}).unwrap();
    assert!(r2.cancelled && r2.probed == 0 && net2.asked.lock().unwrap().is_empty());
}

#[test]
fn progress_counts_up_to_the_total_and_the_words_for_the_result_are_plain() {
    let net = Fake::new(vec![(ip("192.168.1.5"), 8443, answer("Desk"))]);
    let cancel = AtomicBool::new(false);
    let last = Mutex::new((0usize, 0usize));
    let r = scan(&net, &[parse_cidr("192.168.1.0/24").unwrap()], &[8443], &cancel, &|p| {
        let mut l = last.lock().unwrap();
        assert!(p.done >= l.0 && p.done <= p.total, "monotonic and never over the total");
        *l = (p.done, p.total);
    })
    .unwrap();
    assert_eq!(*last.lock().unwrap(), (254, 254));
    assert_eq!(result_sentence(&r), "Found 1 computer.");
    let none = ScanReport { found: vec![], probed: 254, cancelled: false };
    assert!(result_sentence(&none).starts_with("None found") && result_sentence(&none).contains("VPN"));
    let two = ScanReport { found: vec![r.found[0].clone(), r.found[0].clone()], probed: 1, cancelled: false };
    assert_eq!(result_sentence(&two), "Found 2 computers.");
    let stopped = ScanReport { found: vec![], probed: 10, cancelled: true };
    assert!(result_sentence(&stopped).contains("Stopped"));
}

#[test]
fn the_ranges_to_look_at_come_from_the_phones_own_private_addresses_as_slash_24s_and_never_a_public_one() {
    let cidrs = ranges_of_addresses(&[ip("192.168.68.66"), ip("10.8.0.5"), ip("8.8.4.4"), ip("127.0.0.1"), ip("192.168.68.99"), ip("172.20.1.2"), ip("169.254.3.3")]);
    let text: Vec<String> = cidrs.iter().map(|c| c.to_string()).collect();
    assert_eq!(text, ["192.168.68.0/24", "10.8.0.0/24", "172.20.1.0/24"], "one per private network, in the order given");
    assert!(ranges_of_addresses(&[]).is_empty());
    assert_eq!(parse_cidr("192.168.68.5/24").unwrap().to_string(), "192.168.68.0/24");
}

#[test]
fn the_request_asks_for_one_plain_path_and_carries_no_cookie_credential_or_body() {
    let r = request("192.168.68.20:8443");
    assert!(r.starts_with("GET /.well-known/iyakki HTTP/1.1\r\n"), "{r}");
    assert!(r.contains("Host: 192.168.68.20:8443\r\n") && r.ends_with("\r\n\r\n"));
    let lower = r.to_ascii_lowercase();
    for banned in ["cookie", "authorization", "token", "password", "content-length", "x-"] {
        assert!(!lower.contains(banned), "the request must not carry {banned}: {r}");
    }
    assert_eq!(PATH, "/.well-known/iyakki");
}

// ---- the default range: one /24 of the phone's own address, .2 to .254 (owner 2026-12-06) ----

#[test]
fn the_default_range_is_the_one_24_of_the_phones_own_address_from_dot_2_to_dot_254() {
    for (addr, text) in [("192.168.68.64", "192.168.68.2 to 192.168.68.254"), ("192.168.68.1", "192.168.68.2 to 192.168.68.254"), ("10.8.0.5", "10.8.0.2 to 10.8.0.254"), ("172.20.3.255", "172.20.3.2 to 172.20.3.254")] {
        let s = default_span(ip(addr)).unwrap();
        assert_eq!(s.to_string(), text, "{addr}");
        let h = s.hosts(None).unwrap();
        assert_eq!((h.len(), h[0], *h.last().unwrap()), (253, s.from(), s.to()), "network, gateway and broadcast are not looked at");
    }
    // the phone's own address is left out when it is inside the range
    let own = ip("192.168.68.64");
    let h = default_span(own).unwrap().hosts(Some(own)).unwrap();
    assert_eq!(h.len(), 252);
    assert!(!h.contains(&own) && !h.contains(&ip("192.168.68.1")) && !h.contains(&ip("192.168.68.0")) && !h.contains(&ip("192.168.68.255")));
    for public in ["8.8.8.8", "100.64.0.5", "127.0.0.1", "169.254.1.1"] {
        assert_eq!(default_span(ip(public)).unwrap_err(), DiscoverError::NotPrivate, "{public}");
    }
}

#[test]
fn a_typed_from_and_to_follow_the_same_rules_private_only_ordered_and_at_most_1022_hosts() {
    let s = parse_span("192.168.68.10", "192.168.68.20").unwrap();
    assert_eq!((s.hosts(None).unwrap().len(), s.to_string()), (11, "192.168.68.10 to 192.168.68.20".to_string()));
    assert_eq!(parse_span("192.168.68.5", "192.168.68.5").unwrap().hosts(None).unwrap(), vec![ip("192.168.68.5")]);
    assert_eq!(parse_span("192.168.68.20", "192.168.68.10").unwrap_err(), DiscoverError::BadRange, "From after To");
    for (a, b) in [("8.8.8.1", "8.8.8.9"), ("192.168.68.1", "8.8.8.9"), ("100.64.0.1", "100.64.0.9"), ("172.15.255.250", "172.16.0.5")] {
        assert_eq!(parse_span(a, b).unwrap_err(), DiscoverError::NotPrivate, "{a} {b}");
    }
    // a span may not run from one private block into another through the public internet
    assert_eq!(parse_span("10.255.255.1", "172.16.0.5").unwrap_err(), DiscoverError::NotPrivate);
    for bad in [("", "10.0.0.5"), ("10.0.0.5", ""), ("10.0.0", "10.0.0.5"), ("10.0.0.5", "ten"), ("10.0.0.5 ", "10.0.0.9"), ("10.0.0.256", "10.0.1.9")] {
        assert_eq!(parse_span(bad.0, bad.1).unwrap_err(), DiscoverError::BadRange, "{bad:?}");
    }
    assert_eq!(parse_span("10.0.0.1", "10.0.3.254").unwrap().hosts(None).unwrap().len(), 1022);
    assert_eq!(parse_span("10.0.0.1", "10.0.4.1").unwrap().hosts(None).unwrap_err(), DiscoverError::TooBig, "1025 hosts");
    assert_eq!(parse_span("10.0.0.0", "10.0.3.255").unwrap().hosts(None).unwrap().len(), 1024, "1024 exactly is the bound");
    assert_eq!(parse_span("10.0.0.0", "10.0.4.0").unwrap().hosts(None).unwrap_err(), DiscoverError::TooBig);
}

#[test]
fn a_scan_of_a_host_list_keeps_every_bound_and_never_asks_a_public_or_too_long_list() {
    let net = Fake::new(vec![(ip("192.168.68.20"), 8443, answer("Desk"))]);
    let cancel = AtomicBool::new(false);
    let hs = default_span(ip("192.168.68.64")).unwrap().hosts(Some(ip("192.168.68.64"))).unwrap();
    let r = scan_hosts(&net, &hs, &[8443], &cancel, &|_| {}).unwrap();
    assert_eq!((r.probed, r.found.len()), (252, 1));
    assert!(net.peak.load(Ordering::SeqCst) <= PARALLEL);
    let n2 = Fake::new(vec![]);
    assert_eq!(scan_hosts(&n2, &[ip("8.8.8.8")], &[8443], &cancel, &|_| {}).unwrap_err(), DiscoverError::NotPrivate);
    let long: Vec<Ipv4Addr> = (0..1025u32).map(|i| Ipv4Addr::from(0x0a00_0001 + i)).collect();
    assert_eq!(scan_hosts(&n2, &long, &[8443], &cancel, &|_| {}).unwrap_err(), DiscoverError::TooBig);
    assert!(scan_hosts(&n2, &[], &[8443], &cancel, &|_| {}).is_err());
    assert!(n2.asked.lock().unwrap().is_empty());
}

// ---- which range is chosen first: saved computers, VPN routes, Wi-Fi, the tunnel (owner 2026-12-06) ----

fn net(t: &str) -> (Ipv4Addr, u8) {
    let c = parse_cidr(t).unwrap();
    (c.network(), c.prefix())
}

fn first(c: &[Candidate]) -> String {
    c[0].span.to_string()
}

#[test]
fn the_order_is_a_saved_computers_24_then_a_route_the_vpn_pushed_then_the_wifi_24_then_the_tunnels_24() {
    let saved = [ip("192.168.68.102")];
    let routes = [net("192.168.68.0/22"), net("10.9.0.0/24")];
    let wifi = [ip("192.168.1.40")];
    let tunnel = [ip("10.8.0.6")];
    let all = candidates(&Sources { saved: &saved, routes: &routes, wifi: &wifi, tunnel: &tunnel });
    let spans: Vec<String> = all.iter().map(|c| format!("{:?}:{}", c.why, c.span)).collect();
    assert_eq!(spans, ["Saved:192.168.68.2 to 192.168.68.254", "Route:10.9.0.2 to 10.9.0.254", "Wifi:192.168.1.2 to 192.168.1.254", "Tunnel:10.8.0.2 to 10.8.0.254"], "the route 192.168.68.0/22 gives the same /24 as the saved computer: listed once, under the first reason");
    assert!(all[0].words.contains("192.168.68.102") && all[1].words.to_lowercase().contains("vpn"), "{:?}", all.iter().map(|c| &c.words).collect::<Vec<_>>());
    // without saved computers the VPN's route comes first: a /22 route gives its first /24
    let r = candidates(&Sources { saved: &[], routes: &[net("192.168.68.0/22")], wifi: &wifi, tunnel: &tunnel });
    assert_eq!((first(&r), r[0].why), ("192.168.68.2 to 192.168.68.254".to_string(), Why::Route));
    // no saved computer, no route: the Wi-Fi, then the tunnel
    let w = candidates(&Sources { saved: &[], routes: &[], wifi: &wifi, tunnel: &tunnel });
    assert_eq!((first(&w), w[0].why, w.len()), ("192.168.1.2 to 192.168.1.254".to_string(), Why::Wifi, 2));
    let t = candidates(&Sources { saved: &[], routes: &[], wifi: &[], tunnel: &tunnel });
    assert_eq!((first(&t), t[0].why), ("10.8.0.2 to 10.8.0.254".to_string(), Why::Tunnel));
}

#[test]
fn a_route_is_used_only_when_it_is_private_and_not_the_default_and_a_saved_address_inside_it_wins() {
    let bad = [net("0.0.0.0/0"), net("8.8.8.0/24"), net("100.64.0.0/10"), net("192.168.0.0/16"), net("10.0.0.0/8")];
    // too wide routes are still private networks: their first /24 is not where the person's computers are; only /22 to /30 routes count
    let c = candidates(&Sources { saved: &[], routes: &bad, wifi: &[ip("192.168.68.64")], tunnel: &[] });
    assert_eq!(c.len(), 1, "{:?}", c.iter().map(|c| c.span.to_string()).collect::<Vec<_>>());
    assert_eq!((first(&c), c[0].why), ("192.168.68.2 to 192.168.68.254".to_string(), Why::Wifi));
    // a saved computer inside a route /22: the /24 around the computer, not the route's first /24
    let c2 = candidates(&Sources { saved: &[ip("192.168.70.5")], routes: &[net("192.168.68.0/22")], wifi: &[], tunnel: &[] });
    assert_eq!(c2[0].span.to_string(), "192.168.70.2 to 192.168.70.254");
    assert_eq!(c2[1].span.to_string(), "192.168.68.2 to 192.168.68.254", "and the route's own first /24 is still offered");
    // a public saved address or phone address is ignored; nothing at all gives an empty list
    assert!(candidates(&Sources { saved: &[ip("8.8.8.8")], routes: &[], wifi: &[ip("127.0.0.1")], tunnel: &[ip("100.64.1.1")] }).is_empty());
    // doubles are listed once, saved computers keep their order and are at most 4
    let many: Vec<Ipv4Addr> = (1..=9).map(|i| ip(&format!("10.1.{i}.5"))).collect();
    let c3 = candidates(&Sources { saved: &many, routes: &[], wifi: &[], tunnel: &[] });
    assert_eq!(c3.len(), MAX_CANDIDATES);
    assert_eq!(first(&c3), "10.1.1.2 to 10.1.1.254");
}
