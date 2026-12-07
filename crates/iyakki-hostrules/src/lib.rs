use std::net::{Ipv4Addr, Ipv6Addr};



/// A loopback, private-range or cluster-local host. Names (`localhost`, `.local`, `.svc`, ...), IPv4 in every form a browser or `inet_aton` accepts
/// (`127.1`, `2130706433`, `0x7f000001`, `0177.0.0.1`), IPv6 (`::1`, `fe80::/10`, `fc00::/7`, IPv4-mapped, 6to4 and NAT64 forms of a private IPv4),
/// a trailing dot and the `[::1]` brackets. Anything else is public.
pub fn is_private_host(h: &str) -> bool {
    let h = h.trim().to_ascii_lowercase();
    let h = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(&h);
    let h = h.strip_suffix('.').unwrap_or(h);
    if h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") || h.ends_with(".svc") || h.ends_with(".cluster.local") || h.ends_with(".internal") {
        return true;
    }
    if let Ok(v6) = h.split('%').next().unwrap_or(h).parse::<Ipv6Addr>() {
        return private_v6(v6);
    }
    parse_v4(h).is_some_and(private_v4)
}

fn private_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    o[0] == 0 || o[0] == 127 || o[0] == 10 || (o[0] == 192 && o[1] == 168) || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 169 && o[1] == 254)
}

fn private_v6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    if a.is_loopback() || a.is_unspecified() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    let v4 = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
    // ::ffff:a.b.c.d (mapped), ::a.b.c.d (compatible), 64:ff9b::a.b.c.d (NAT64), 2002:aabb:ccdd:: (6to4)
    if s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) {
        return private_v4(v4(s[6], s[7]));
    }
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0; 4] {
        return private_v4(v4(s[6], s[7]));
    }
    s[0] == 0x2002 && private_v4(v4(s[1], s[2]))
}

/// An IPv4 address as `inet_aton` reads it: one to four parts, each decimal, `0x` hex or `0` octal; the last part fills the remaining bytes.
fn parse_v4(h: &str) -> Option<Ipv4Addr> {
    let parts: Vec<&str> = h.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut n = Vec::new();
    for p in &parts {
        let v = if let Some(x) = p.strip_prefix("0x") {
            u64::from_str_radix(x, 16).ok()?
        } else if p.len() > 1 && p.starts_with('0') {
            u64::from_str_radix(&p[1..], 8).ok()?
        } else if !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) {
            p.parse().ok()?
        } else {
            return None;
        };
        n.push(v);
    }
    let last = n.pop()?;
    if n.iter().any(|v| *v > 255) || last >= 1u64 << (8 * (4 - n.len())) {
        return None;
    }
    let mut v = last;
    for (i, x) in n.iter().enumerate() {
        v |= x << (8 * (3 - i));
    }
    Some(Ipv4Addr::from(v as u32))
}

#[cfg(test)]
mod tests {
    use super::is_private_host;

    #[test]
    fn local_and_private_names_are_private() {
        for h in ["localhost", "a.localhost", "nas.local", "x.svc", "x.cluster.local", "db.internal", "127.0.0.1", "10.1.2.3", "192.168.1.9", "172.16.0.1", "172.31.255.1", "169.254.1.1"] {
            assert!(is_private_host(h), "{h}");
        }
    }

    #[test]
    fn public_names_and_near_misses_are_not() {
        for h in ["example.com", "8.8.8.8", "172.32.0.1", "172.15.0.1", "192.169.0.1", "10.1.2.3.4", "localhost.example.com"] {
            assert!(!is_private_host(h), "{h}");
        }
    }

    #[test]
    fn ipv6_and_numeric_forms_of_local_addresses_are_private() {
        for h in [
            "::1", "[::1]", "0:0:0:0:0:0:0:1", "fe80::1", "febf::1", "fc00::1", "fd12:3456::9", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::ffff:7f00:1", "::ffff:c0a8:101", "2002:7f00:1::", "2002:c0a8:101::1",
            "64:ff9b::10.0.0.1", "64:ff9b::a00:1", "2130706433", "0x7f000001", "0177.0.0.1", "127.1", "127.0.1", "10.1.2", "0x7f.1", "localhost.", "127.0.0.1.", "LOCALHOST", "[fe80::1%eth0]", "0.0.0.0", "::",
        ] {
            assert!(is_private_host(h), "{h}");
        }
    }

    #[test]
    fn public_v6_and_public_numeric_forms_stay_public() {
        for h in [
            "2001:4860:4860::8888", "2606:4700::1111", "[2606:4700::1111]", "::ffff:8.8.8.8", "::ffff:808:808", "2002:808:808::", "64:ff9b::8.8.8.8", "134744072", "0x08080808", "0100.0.0.1", "8.8", "1.1.1.1.",
            "256.1.1.1", "1.2.3.4.5", "4294967296", "0xzz", "fe00::1", "example.com.", "12abc", "",
        ] {
            assert!(!is_private_host(h), "{h}");
        }
    }
}
