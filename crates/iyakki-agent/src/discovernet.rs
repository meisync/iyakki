//! Find computers, the asking side that has a network (F-MOB-60): `iyakki dev discover` and the chat tool `find_computers`. The rules (private ranges
//! only, the bounds, the cancel flag, the words) are `iyakki_mobile_proto::discover`'s; this file only makes the one real look at one host: a TLS
//! connection that accepts ANY certificate because it only reads the discovery answer and the certificate's fingerprint, sends the one plain request
//! of [`discover::request`] (no cookie, no credential, no body), reads at most a few KB and hangs up. Whether the computer is the person's own is for the
//! person to decide afterwards (the fingerprint is shown; pairing still needs the computer's one-time code or pairing code).
//!
//! An answer whose fingerprint is not the fingerprint of the certificate that was really shown is dropped: a computer cannot claim to be another one.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_mobile_proto::discover::{self, Answer, Cidr, DiscoverError, Network, ScanReport};
use rustls::pki_types::ServerName;

use crate::devmode::auth;

/// The real network: one TLS look at one host.
pub struct TlsNet;

/// The bytes of the one answer in `reply` (an HTTP response read from the host): its body when the status is 200, else none.
pub fn body_of_200(reply: &[u8]) -> Option<&[u8]> {
    let head_end = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&reply[..head_end]).ok()?;
    let status = head.lines().next()?.split(' ').nth(1)?;
    (status == "200").then(|| &reply[head_end + 4..])
}

/// An answer is believed only when it names the certificate that was shown (`seen` is the fingerprint of that certificate, any notation).
pub fn names_the_shown_certificate(answer: &Answer, seen: &str) -> bool {
    auth::norm_fp(seen) == auth::norm_fp(&answer.fingerprint)
}

/// Send the one request over `stream` and read the reply, at most [`discover::MAX_ANSWER`] bytes of body and a small head.
pub fn exchange<S: Read + Write>(stream: &mut S, host_port: &str, deadline: Instant) -> Option<Vec<u8>> {
    stream.write_all(discover::request(host_port).as_bytes()).ok()?;
    stream.flush().ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while buf.len() < discover::MAX_ANSWER + 1024 && Instant::now() < deadline {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            // a close without the TLS goodbye after the answer is still an answer
            Err(_) => break,
        }
    }
    (!buf.is_empty()).then_some(buf)
}

impl Network for TlsNet {
    fn probe(&self, host: Ipv4Addr, port: u16, timeout_ms: u64) -> Option<Answer> {
        let timeout = Duration::from_millis(timeout_ms);
        let deadline = Instant::now() + timeout;
        let sock = TcpStream::connect_timeout(&SocketAddr::from((host, port)), timeout).ok()?;
        let _ = sock.set_read_timeout(Some(timeout));
        let _ = sock.set_write_timeout(Some(timeout));
        let seen = Arc::new(Mutex::new(None));
        // `None`: any certificate is accepted, ON PURPOSE, to read the answer; the fingerprint seen is kept and compared with the answer
        let cfg = crate::devmode::client::pinned_client_config(None, seen.clone()).ok()?;
        let conn = rustls::ClientConnection::new(cfg, ServerName::try_from("iyakki-device").ok()?).ok()?;
        let mut tls = rustls::StreamOwned::new(conn, sock);
        let reply = exchange(&mut tls, &format!("{host}:{port}"), deadline)?;
        let answer = discover::parse_answer(body_of_200(&reply)?).ok()?;
        let shown = seen.lock().ok().and_then(|s| s.clone())?;
        names_the_shown_certificate(&answer, &shown).then_some(answer)
    }
}

/// The ranges of this computer's own private addresses (`/24` each), for a scan with no range given.
pub fn own_ranges() -> Vec<Cidr> {
    let addrs: Vec<Ipv4Addr> = iyakki_shared::webaccess::local_ips().iter().filter_map(|s| s.parse().ok()).collect();
    discover::ranges_of_addresses(&addrs)
}

/// Read the ranges the person typed (`10.8.0.0/24,192.168.1.0/24`); none typed: this computer's own.
pub fn ranges_from(text: Option<&str>) -> Result<Vec<Cidr>, DiscoverError> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.split(',').map(|p| discover::parse_cidr(p.trim())).collect(),
        None => Ok(own_ranges()),
    }
}

/// What a scan will look at and how it is said to the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub hosts: Vec<Ipv4Addr>,
    pub words: String,
}

/// Work out the hosts: `from` and `to` (both needed) win, then `subnet` ranges, else the default: the /24 of a saved computer's address, else of this
/// computer's own (`own`, which is left out of the hosts), from .2 to .254.
pub fn plan(subnet: Option<&str>, from: Option<&str>, to: Option<&str>, saved: &[Ipv4Addr], own: &[Ipv4Addr]) -> Result<Plan, DiscoverError> {
    let skip = |hs: Vec<Ipv4Addr>| hs.into_iter().filter(|h| !own.contains(h)).collect::<Vec<_>>();
    if from.is_some() || to.is_some() {
        let span = discover::parse_span(from.unwrap_or(""), to.unwrap_or(""))?;
        return Ok(Plan { hosts: skip(span.hosts(None)?), words: format!("Looking at {span}") });
    }
    if subnet.is_some_and(|t| !t.trim().is_empty()) {
        let ranges = ranges_from(subnet)?;
        let mut hosts = Vec::new();
        for r in &ranges {
            hosts.extend(discover::hosts(r)?);
        }
        if hosts.len() > discover::MAX_HOSTS {
            return Err(DiscoverError::TooBig);
        }
        return Ok(Plan { hosts: skip(hosts), words: format!("Looking at {}", ranges.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(", ")) });
    }
    let c = discover::candidates(&discover::Sources { saved, routes: &[], wifi: own, tunnel: &[] }).into_iter().next().ok_or(DiscoverError::Nothing)?;
    Ok(Plan { hosts: skip(c.span.hosts(None)?), words: format!("Looking at {}, {}", c.span, c.words) })
}

/// This computer's own private IPv4 addresses.
pub fn own_addresses() -> Vec<Ipv4Addr> {
    iyakki_shared::webaccess::local_ips().iter().filter_map(|s| s.parse().ok()).filter(|a: &Ipv4Addr| discover::is_private(*a)).collect()
}

/// Look at a list of hosts (a [`Plan`]'s) on the default port and `extra_port`.
pub fn run_hosts(net: &dyn Network, hosts: &[Ipv4Addr], extra_port: Option<u16>, cancel: &AtomicBool) -> Result<ScanReport, DiscoverError> {
    let mut ports = vec![discover::DEFAULT_PORT];
    if let Some(p) = extra_port.filter(|p| *p != discover::DEFAULT_PORT) {
        ports.push(p);
    }
    discover::scan_hosts(net, hosts, &ports, cancel, &|_| {})
}

/// Look at the ranges on the ports (the default port and `extra`), nothing is sent for a refused range.
pub fn run_scan(net: &dyn Network, ranges: &[Cidr], extra_port: Option<u16>, cancel: &AtomicBool) -> Result<ScanReport, DiscoverError> {
    let mut ports = vec![discover::DEFAULT_PORT];
    if let Some(p) = extra_port.filter(|p| *p != discover::DEFAULT_PORT) {
        ports.push(p);
    }
    discover::scan(net, ranges, &ports, cancel, &|_| {})
}

/// The lines a person reads (CLI and chat): name, address, the fingerprint start to compare by eye, whether a phone may be paired, and what comes next.
pub fn report_lines(r: &ScanReport) -> Vec<String> {
    let mut v = vec![discover::result_sentence(r)];
    for f in &r.found {
        v.push(format!("{:<24} {:<22} fingerprint {}  version {}  client connections {}", f.answer.name, f.addr, discover::short_fingerprint(&f.answer.fingerprint), f.answer.version, if f.answer.clients { "on" } else { "off" }));
    }
    if !r.found.is_empty() {
        v.push("Looking is not pairing: pairing needs the person at that computer (a pairing code from Settings, Developer mode: `iyakki dev pair ADDRESS`, or a one-time link for a phone). Check the fingerprint on that computer's screen first.".into());
    }
    v
}

/// The same as JSON, for scripts.
pub fn report_json(r: &ScanReport) -> String {
    let items: Vec<serde_json::Value> = r.found.iter().map(|f| serde_json::json!({ "name": f.answer.name, "address": f.addr, "fingerprint": f.answer.fingerprint, "version": f.answer.version, "clients": f.answer.clients })).collect();
    serde_json::to_string_pretty(&serde_json::json!({ "found": items, "probed": r.probed, "cancelled": r.cancelled })).unwrap_or_default()
}
