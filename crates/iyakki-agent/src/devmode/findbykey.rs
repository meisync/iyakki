//! Finding a paired device again by looking at the local network when its saved address went stale and the multicast lookup (mDNS `fp=`)
//! found nothing, which is what a Wi-Fi that blocks multicast does. The sweep reads each private address of the /24 of the saved address
//! and of this computer on the service port (8443) and the dev port, the way `dev discover` does (one read-only TLS look, no credential
//! sent), and keeps an address only when the certificate it showed is the fingerprint saved for this device. A different certificate is
//! never trusted, nothing is paired, and the call that follows still goes through the pinned-certificate check.
//!
//! The sweep is bounded ([`BUDGET`], parallel looks), private ranges only, and the caller runs it only for a call that failed.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use iyakki_mobile_proto::discover::{self, Network};

use super::auth;
use super::client::{Device, Home};

/// The longest a sweep takes.
pub const BUDGET: Duration = Duration::from_secs(10);
/// Looks at the same time.
const WORKERS: usize = 128;
/// The time one look may take, in milliseconds.
const LOOK_MS: u64 = 800;

/// What a sweep found: the addresses that showed the saved certificate, and a sentence for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sweep {
    pub addrs: Vec<String>,
    pub said: String,
}

/// The private addresses to look at: the /24 of the saved address and of each own address (`.1` to `.254`), without the saved address (it
/// was tried already) and without this computer's own. A public or non-IPv4 saved address adds no range, a public own address neither.
pub fn plan_hosts(saved: &str, own: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut nets: BTreeSet<[u8; 3]> = BTreeSet::new();
    let saved_ip = saved.parse::<Ipv4Addr>().ok();
    for a in saved_ip.iter().chain(own.iter()).filter(|a| discover::is_private(**a)) {
        let o = a.octets();
        nets.insert([o[0], o[1], o[2]]);
    }
    let mut hosts = Vec::new();
    for n in nets {
        for last in 1..=254u8 {
            let h = Ipv4Addr::new(n[0], n[1], n[2], last);
            if Some(h) != saved_ip && !own.contains(&h) {
                hosts.push(h);
            }
        }
    }
    hosts
}

/// Look for `d` by its certificate on the private ranges of its saved address and of `own`, for at most `budget`.
pub fn sweep_with(net: &dyn Network, d: &Device, own: &[Ipv4Addr], budget: Duration) -> Sweep {
    let hosts = plan_hosts(d.last_address(), own);
    // never anything that is not private, whatever the plan said
    let hosts: Vec<Ipv4Addr> = hosts.into_iter().filter(|h| discover::is_private(*h)).collect();
    if hosts.is_empty() {
        return Sweep { addrs: vec![], said: "no private network to look at (the saved address is not on one, and this computer has none)".into() };
    }
    let mut ports = vec![discover::DEFAULT_PORT];
    if d.port != 0 && d.port != discover::DEFAULT_PORT {
        ports.push(d.port);
    }
    let jobs: Vec<(Ipv4Addr, u16)> = hosts.iter().flat_map(|h| ports.iter().map(move |p| (*h, *p))).collect();
    let want = auth::norm_fp(&d.fingerprint);
    let deadline = Instant::now() + budget;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let found = std::sync::Mutex::new(Vec::<Ipv4Addr>::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(jobs.len()) {
            s.spawn(|| loop {
                if Instant::now() >= deadline {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((h, p)) = jobs.get(i) else { break };
                let hit = net.probe(*h, *p, LOOK_MS).is_some_and(|a| auth::norm_fp(&a.fingerprint) == want);
                done.fetch_add(1, Ordering::Relaxed);
                if hit {
                    if let Ok(mut f) = found.lock() {
                        if !f.contains(h) {
                            f.push(*h);
                        }
                    }
                }
            });
        }
    });
    let mut addrs: Vec<Ipv4Addr> = found.into_inner().unwrap_or_default();
    addrs.sort();
    let nets: BTreeSet<String> = hosts.iter().map(|h| format!("{}.{}.{}.0/24", h.octets()[0], h.octets()[1], h.octets()[2])).collect();
    let nets = nets.into_iter().collect::<Vec<_>>().join(", ");
    let cut = done.load(Ordering::Relaxed) < jobs.len();
    let said = match (addrs.is_empty(), cut) {
        (false, _) => format!("looked at {nets} and found it at {}", addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
        (true, false) => format!("looked at {nets} and none answered with this device's certificate"),
        (true, true) => format!("looked at {nets} but ran out of time ({} of {} looks); none answered with this device's certificate so far", done.load(Ordering::Relaxed), jobs.len()),
    };
    Sweep { addrs: addrs.iter().map(|a| a.to_string()).collect(), said }
}

/// The real sweep: this computer's network, the real TLS look.
pub fn sweep(d: &Device) -> Sweep {
    sweep_with(&crate::discovernet::TlsNet, d, &crate::discovernet::own_addresses(), BUDGET)
}

// ------------------------------------------------------------------------------------------ the mark in `dev devices`

const MARKS_FILE: &str = "swept-moves.json";

fn read_marks(home: &Home) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(home.dir().join(MARKS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Remember that `name`'s address was updated by a sweep (`from` to `to`, at `at` unix seconds).
pub fn record_move(home: &Home, name: &str, from: &str, to: &str, at: i64) {
    let mut m = read_marks(home);
    m.insert(name.to_string(), serde_json::json!({ "from": from, "to": to, "at": at }));
    if let Ok(t) = serde_json::to_string_pretty(&m) {
        let _ = super::write_private(&home.dir().join(MARKS_FILE), t.as_bytes());
    }
}

/// The words for `dev devices` when the saved address of `d` came from a sweep and is still that address.
pub fn mark(home: &Home, d: &Device, now: i64) -> Option<String> {
    let m = read_marks(home);
    let e = m.get(&d.name)?;
    (e["to"].as_str()? == d.last_address()).then(|| format!("ADDRESS UPDATED by looking at the network, {} (was {})", super::cli_devices::ago(now, e["at"].as_i64().unwrap_or(0)), e["from"].as_str().unwrap_or("?")))
}
