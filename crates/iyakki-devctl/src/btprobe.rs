//! The diagnostic for a real phone (row F-NET-37): `iyakki dev phone probe`. Looks up what the phone offers and tries the first message of
//! each profile, READ ONLY: the message list (MAP), the phone book size (PBAP), the service-level connection and the call list (HFP). It never
//! dials, answers, hangs up or sends, and prints counts and technical numbers only: no message text, no name, no phone number.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.
// SPDX-License-Identifier: Apache-2.0

use crate::btchan::check_addr;
use crate::btlink::LinkManager;
use crate::btsdp::{profile_name, Offer, Service};
use crate::phonewire::{MapClient, PbapClient};

/// The lines of one probe and its tally.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<String>,
    pub worked: usize,
    pub failed: usize,
}

impl Report {
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

fn version(v: u16) -> String {
    format!("{}.{}", v >> 8, v & 0xff)
}

fn types(t: u8) -> String {
    let mut v = Vec::new();
    if t & 0x01 != 0 {
        v.push("email");
    }
    if t & 0x06 != 0 {
        v.push("SMS");
    }
    if t & 0x08 != 0 {
        v.push("MMS");
    }
    if t & 0x10 != 0 {
        v.push("chat");
    }
    v.join(", ")
}

fn describe(label: &str, s: &Service) -> String {
    let mut o = format!("  {label}: ");
    match s.rfcomm {
        Some(c) => o.push_str(&format!("RFCOMM channel {c}")),
        None => o.push_str("no RFCOMM channel"),
    }
    if let Some((u, v)) = s.profiles.first() {
        o.push_str(&format!(", profile 0x{u:04x} version {}", version(*v)));
    }
    if !s.name.is_empty() {
        o.push_str(&format!(", name \"{}\"", s.name));
    }
    if let Some(t) = s.message_types {
        o.push_str(&format!(", message types: {}", types(t)));
    }
    if let Some(p) = s.goep_psm {
        o.push_str(&format!(", OBEX over L2CAP PSM 0x{p:04x}"));
    }
    o
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn list(r: &mut Report, label: &str, v: &[Service]) {
    if v.is_empty() {
        r.lines.push(format!("  {label}: not offered"));
    }
    for s in v {
        r.lines.push(describe(label, s));
    }
}

/// Runs the probe for the phone at `addr` through the manager (the same code path as the phone feature).
pub fn probe(m: &LinkManager, name: &str, addr: &str) -> Report {
    let mut r = Report::default();
    r.lines.push(format!("Phone: {name} ({addr})"));
    if let Err(e) = check_addr(addr) {
        r.lines.push(format!("{e}."));
        r.lines.push("Result: 0 profiles could be tried.".into());
        r.failed = 1;
        return r;
    }
    m.select(addr, name);
    let offer: Offer = match m.offer() {
        Ok(o) => o,
        Err(e) => {
            r.lines.push(format!("Service lookup: FAILED. {e}"));
            r.lines.push("Result: 0 profiles could be tried.".into());
            r.failed = 1;
            m.note(&format!("phone probe: service lookup failed: {e}"));
            return r;
        }
    };
    r.lines.push("Services the phone offers:".into());
    list(&mut r, &profile_name(0x1134), &offer.mas);
    list(&mut r, &profile_name(0x111e), &offer.hfp);
    list(&mut r, &profile_name(0x1130), &offer.pbap);
    let mut offered = 0usize;
    let fail = |r: &mut Report, what: &str, e: String| {
        r.lines.push(format!("{what}: FAILED. {e}"));
        r.failed += 1;
        m.note(&format!("phone probe: {what} failed: {e}"));
    };

    // MAP: the first message is the inbox listing
    if offer.map_service().is_none() {
        r.lines.push("MAP: not offered by this phone (an iPhone does not share messages with a computer)".into());
    } else {
        offered += 1;
        let res = (|| {
            let mut c = MapClient::new(m.map_channel()?);
            c.connect()?;
            c.list_messages("inbox", 50)
        })();
        match res {
            Ok(l) => {
                r.worked += 1;
                r.lines.push(format!("MAP: worked. The inbox lists {}.", plural(l.len(), "message", "messages")));
            }
            Err(e) => fail(&mut r, "MAP", e),
        }
    }

    // PBAP: the phone book size
    if offer.pbap_service().is_none() {
        r.lines.push("PBAP: not offered by this phone".into());
    } else {
        offered += 1;
        let res = (|| {
            let mut c = PbapClient::new(m.pbap_channel()?);
            c.connect()?;
            c.size()
        })();
        match res {
            Ok(n) => {
                r.worked += 1;
                r.lines.push(format!("PBAP: worked. The phone book holds {}.", plural(n as usize, "entry", "entries")));
            }
            Err(e) => fail(&mut r, "PBAP", e),
        }
    }

    // HFP: the service-level connection, the call state and the call list
    if offer.hfp_service().is_none() {
        r.lines.push("HFP: not offered by this phone".into());
    } else {
        offered += 1;
        let res = m.hfp().and_then(|h| {
            let mut g = h.lock().unwrap_or_else(|e| e.into_inner());
            let n = g.calls()?.len();
            Ok((g.features, g.call_state(), n))
        });
        match res {
            Ok((f, state, n)) => {
                r.worked += 1;
                r.lines.push(format!("HFP: worked. The phone's features are 0x{f:x}. Call state: {state}. Calls listed: {n}."));
            }
            Err(e) => fail(&mut r, "HFP", e),
        }
    }

    let all = offered == 3;
    r.lines.push(match (offered, all) {
        (0, _) => "Result: 0 profiles could be tried.".to_string(),
        (n, true) => format!("Result: {} of {n} profiles worked.", r.worked),
        (n, false) => format!("Result: {} of {n} offered profiles worked.", r.worked),
    });
    m.note(&format!("phone probe: {} of {offered} offered profiles worked", r.worked));
    r
}

#[cfg(test)]
#[path = "btprobe_tests.rs"]
mod tests;
