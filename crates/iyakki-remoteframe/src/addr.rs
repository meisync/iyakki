//! Which hosts a frame may fetch: never this machine's own services or the private network, unless an administrator allowed that host.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// An IPv4 address that is not on the public internet.
pub fn private_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_unspecified()
        || a.is_broadcast()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1])) // carrier-grade NAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 224 // multicast and reserved
}

pub fn private_v6(a: Ipv6Addr) -> bool {
    if let Some(v4) = a.to_ipv4_mapped() {
        return private_v4(v4);
    }
    let s = a.segments();
    a.is_loopback() || a.is_unspecified() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xff00) == 0xff00 || (s[0] == 0x2001 && s[1] == 0xdb8)
}

pub fn private_ip(a: IpAddr) -> bool {
    match a {
        IpAddr::V4(v) => private_v4(v),
        IpAddr::V6(v) => private_v6(v),
    }
}

/// The address a host text names when it is a literal (`127.0.0.1`, `[::1]`, and the odd spellings `0x7f.1` and `2130706433` that a browser also
/// accepts).
pub fn literal(host: &str) -> Option<IpAddr> {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(a) = h.parse::<IpAddr>() {
        return Some(a);
    }
    let parts: Vec<&str> = h.split('.').collect();
    if parts.is_empty() || parts.len() > 4 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let num = |p: &str| -> Option<u64> {
        if let Some(x) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            u64::from_str_radix(x, 16).ok()
        } else if p.len() > 1 && p.starts_with('0') {
            u64::from_str_radix(&p[1..], 8).ok()
        } else {
            p.parse().ok()
        }
    };
    let vals: Vec<u64> = parts.iter().map(|p| num(p)).collect::<Option<Vec<u64>>>()?;
    let (last, head) = vals.split_last()?;
    let room = 8 * (4 - head.len() as u32);
    if head.iter().any(|v| *v > 255) || *last >= (1u64 << room) {
        return None;
    }
    let mut v: u64 = *last;
    for (i, p) in head.iter().enumerate() {
        v |= p << (8 * (3 - i as u32));
    }
    Some(IpAddr::V4(Ipv4Addr::from(v as u32)))
}

/// A name that is local by its look: no dots, or a suffix only local networks use.
pub fn local_name(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    !h.contains('.') || [".local", ".localhost", ".internal", ".lan", ".home", ".home.arpa", ".intranet", ".corp", ".private"].iter().any(|s| h.ends_with(s))
}

/// Is `host` private or local by what it says (not by what it resolves to: [`crate::FrameEnv::resolve`] adds that)?
pub fn looks_private(host: &str) -> bool {
    match literal(host) {
        Some(ip) => private_ip(ip),
        None => local_name(host),
    }
}
