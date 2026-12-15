#![allow(dead_code)]
//! Helpers shared by the test files: a master, hosts that speak the raw messages, and short names.

use iyakki_work_model::*;

pub fn caps(slots: u32) -> HostCaps {
    HostCaps { slots, cpus: 8, mem_mb: 16_000, ..Default::default() }
}

pub fn hid(s: &str) -> HostId {
    HostId::new(s)
}

pub fn wid(s: &str) -> WorkId {
    WorkId::new(s)
}

pub fn digest(n: u8) -> Digest {
    Digest(format!("sha256:{}", format!("{n:02x}").repeat(32)))
}

pub fn result(n: u8) -> ResultRef {
    ResultRef { digest: digest(n), size: 10, summary: String::new() }
}

pub fn master() -> Master {
    Master::new(Config::default(), Limits::default(), 1, 0)
}

pub fn master_with(cfg: Config) -> Master {
    Master::new(cfg, Limits::default(), 1, 0)
}

pub fn send(m: &mut Master, host: &str, msg: HostMsg, now: Tick) -> Vec<(HostId, MasterMsg)> {
    let term = m.state().term;
    m.handle(FromHost { term, host: hid(host), msg }, now)
}

pub fn join(m: &mut Master, host: &str, slots: u32, now: Tick) {
    send(m, host, HostMsg::Hello { caps: caps(slots), versions: PROTOCOL_VERSIONS }, now);
}

pub fn join_caps(m: &mut Master, host: &str, c: HostCaps, now: Tick) {
    send(m, host, HostMsg::Hello { caps: c, versions: PROTOCOL_VERSIONS }, now);
}

/// The leases an `offer` in `outs` carries.
pub fn leases(outs: &[(HostId, MasterMsg)]) -> Vec<LeaseGrant> {
    outs.iter().flat_map(|(_, m)| if let MasterMsg::Offer { leases, .. } = m { leases.clone() } else { vec![] }).collect()
}

/// Ask for work with `free` free slots.
pub fn want(m: &mut Master, host: &str, free: u32, now: Tick) -> Vec<LeaseGrant> {
    let c = m.state().hosts.get(&hid(host)).map(|h| h.caps.clone()).unwrap_or_else(|| caps(free));
    leases(&send(m, host, HostMsg::WantWork { free_slots: free, caps: c }, now))
}

pub fn verdict(outs: &[(HostId, MasterMsg)]) -> Option<Verdict> {
    outs.iter().find_map(|(_, m)| if let MasterMsg::Ack { verdict, .. } = m { Some(*verdict) } else { None })
}

pub fn start(m: &mut Master, host: &str, g: &LeaseGrant, now: Tick) -> Option<Verdict> {
    verdict(&send(m, host, HostMsg::Start { work: g.work.clone(), fence: g.fence }, now))
}

pub fn complete(m: &mut Master, host: &str, g: &LeaseGrant, r: ResultRef, now: Tick) -> Option<Verdict> {
    verdict(&send(m, host, HostMsg::Complete { work: g.work.clone(), fence: g.fence, result: r }, now))
}

pub fn fail(m: &mut Master, host: &str, g: &LeaseGrant, retryable: bool, now: Tick) -> Option<Verdict> {
    verdict(&send(m, host, HostMsg::Fail { work: g.work.clone(), fence: g.fence, words: "the tests failed".into(), retryable }, now))
}

pub fn renew(m: &mut Master, host: &str, g: &[&LeaseGrant], now: Tick) -> Vec<(HostId, MasterMsg)> {
    send(m, host, HostMsg::Renew { leases: g.iter().map(|g| (g.work.clone(), g.fence)).collect() }, now)
}

pub fn state_of(m: &Master, id: &str) -> ItemState {
    m.state().items[&wid(id)].state
}

pub fn reason_of(m: &Master, id: &str) -> Reason {
    m.state().items[&wid(id)].reason.clone()
}

/// Lease `id` to `host`, start it, and give the grant back.
pub fn run(m: &mut Master, host: &str, id: &str, now: Tick) -> LeaseGrant {
    let g = want(m, host, 8, now).into_iter().find(|g| g.work == wid(id)).unwrap_or_else(|| panic!("{id} was not offered to {host}"));
    assert_eq!(start(m, host, &g, now), Some(Verdict::Accepted));
    g
}

/// Lease, start and complete `id` on `host`.
pub fn finish(m: &mut Master, host: &str, id: &str, now: Tick) {
    let g = run(m, host, id, now);
    assert_eq!(complete(m, host, &g, result(1), now), Some(Verdict::Accepted));
}
