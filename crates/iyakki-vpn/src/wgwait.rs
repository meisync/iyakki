//! What to say when a WireGuard server does not answer. WireGuard is silent by design: a server that does not know the key in
//! the handshake, or that never gets the packet, sends nothing back, so "no answer" is all the kernel can report. This module
//! turns that into the checks a person can do, in words (pure text; nothing here touches the network).
//!
//! Found on real hardware (2026-12-05): a provider file named a whole city of servers in `Endpoint` (one name, a different
//! server address on every look-up) while the peer key in the file belonged to one server only. Every handshake went to a
//! server with another key and was dropped without a word. Hence the third check and the note about a name that moved.

use std::net::{IpAddr, SocketAddr};

/// Seconds without a first handshake after which the status says so. The kernel retries its handshake every 5 seconds, so this
/// is four unanswered tries.
pub const NO_ANSWER_AFTER: u64 = 20;

/// The facts at the moment the wait ran out.
#[derive(Clone, Debug)]
pub struct NoAnswer<'a> {
    /// Seconds waited so far.
    pub waited: u64,
    /// The `Endpoint` host as written in the profile (a name or an address).
    pub host: &'a str,
    pub port: u16,
    /// The address the kernel sends the handshake to (what the name gave when the tunnel was built).
    pub tried: Option<SocketAddr>,
    /// Every address the name has given for this profile since the program started, oldest first.
    pub seen: &'a [IpAddr],
}

/// The status sentence (shown on the VPN page under the profile).
pub fn no_answer_text(n: &NoAnswer) -> String {
    let tried = n.tried.map(|a| format!(" (tried {a})")).unwrap_or_default();
    let mut t = format!("no answer from the server in {} seconds{tried}: check that UDP port {} is not blocked and that this key is not in use on another device", n.waited, n.port);
    if n.host.parse::<IpAddr>().is_ok() || n.host.is_empty() {
        return t;
    }
    if n.seen.len() > 1 {
        let last: Vec<String> = n.seen[n.seen.len().saturating_sub(SHOWN)..].iter().map(|i| i.to_string()).collect();
        t.push_str(&format!(
            ". The name {} has given {} different addresses ({}): it stands for a group of servers, and the server key in a profile belongs to only one of them. Put that server's own name or address in the Endpoint line and import the profile again.",
            n.host,
            n.seen.len(),
            last.join(", ")
        ));
    } else {
        t.push_str(&format!(". If the name {} stands for a group of servers, put one server's own name or address in the Endpoint line: the server key in a profile belongs to one server.", n.host));
    }
    t
}

/// How many of the addresses a name has given are listed in the sentence (the newest ones).
const SHOWN: usize = 4;
/// How many are remembered per profile.
pub const SEEN_MAX: usize = 16;

/// Remember an address the name gave (no duplicates, oldest dropped past [`SEEN_MAX`]).
pub fn remember(seen: &mut Vec<IpAddr>, ip: IpAddr) {
    if !seen.contains(&ip) {
        seen.push(ip);
        if seen.len() > SEEN_MAX {
            seen.remove(0);
        }
    }
}

/// The line for the connection log: no address in it (the log never carries one).
pub fn no_answer_log(waited: u64) -> String {
    format!("No answer from the server in {waited} seconds: see the status line for what to check.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips(v: &[&str]) -> Vec<IpAddr> {
        v.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn the_sentence_names_the_time_the_address_tried_the_port_and_the_checks() {
        let seen = ips(&["203.0.113.9"]);
        let t = no_answer_text(&NoAnswer { waited: 20, host: "203.0.113.9", port: 51820, tried: Some("203.0.113.9:51820".parse().unwrap()), seen: &seen });
        assert_eq!(t, "no answer from the server in 20 seconds (tried 203.0.113.9:51820): check that UDP port 51820 is not blocked and that this key is not in use on another device");
        // later it counts on, in whole seconds
        let t = no_answer_text(&NoAnswer { waited: 95, host: "203.0.113.9", port: 51820, tried: None, seen: &seen });
        assert!(t.starts_with("no answer from the server in 95 seconds: check that UDP port 51820"), "{t}");
    }

    #[test]
    fn a_server_name_gets_the_group_of_servers_check() {
        let seen = ips(&["203.0.113.9"]);
        let t = no_answer_text(&NoAnswer { waited: 21, host: "city.vpn.example.com", port: 51820, tried: Some("203.0.113.9:51820".parse().unwrap()), seen: &seen });
        assert!(t.starts_with("no answer from the server in 21 seconds (tried 203.0.113.9:51820): check that UDP port 51820 is not blocked and that this key is not in use on another device"), "{t}");
        assert!(t.ends_with("If the name city.vpn.example.com stands for a group of servers, put one server's own name or address in the Endpoint line: the server key in a profile belongs to one server."), "{t}");
    }

    #[test]
    fn a_name_that_gave_different_addresses_is_called_a_group_with_the_addresses() {
        let seen = ips(&["203.0.113.9", "203.0.113.10", "203.0.113.11", "203.0.113.12", "203.0.113.13"]);
        let t = no_answer_text(&NoAnswer { waited: 20, host: "city.vpn.example.com", port: 51820, tried: Some("203.0.113.13:51820".parse().unwrap()), seen: &seen });
        assert!(t.contains("(tried 203.0.113.13:51820)"), "{t}");
        // the last four at most, so the sentence stays short
        assert!(
            t.ends_with("The name city.vpn.example.com has given 5 different addresses (203.0.113.10, 203.0.113.11, 203.0.113.12, 203.0.113.13): it stands for a group of servers, and the server key in a profile belongs to only one of them. Put that server's own name or address in the Endpoint line and import the profile again."),
            "{t}"
        );
        assert!(!t.contains("If the name"), "{t}");
    }

    #[test]
    fn remembered_addresses_have_no_duplicates_and_a_bound() {
        let mut v = Vec::new();
        for i in 0..40u8 {
            remember(&mut v, IpAddr::from([203, 0, 113, i]));
            remember(&mut v, IpAddr::from([203, 0, 113, i]));
        }
        assert_eq!(v.len(), SEEN_MAX);
        assert_eq!(v.last().unwrap().to_string(), "203.0.113.39");
        assert_eq!(v[0].to_string(), "203.0.113.24");
    }

    #[test]
    fn the_log_line_has_no_address() {
        assert_eq!(no_answer_log(20), "No answer from the server in 20 seconds: see the status line for what to check.");
    }
}
