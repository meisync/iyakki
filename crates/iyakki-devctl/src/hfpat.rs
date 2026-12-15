//! The AT commands of the Bluetooth Hands-Free Profile (HFP 1.7), computer side (the Hands-Free unit; the phone is the Audio Gateway), as pure
//! encoders and a line parser. No socket, no clock. The RFCOMM channel is owned by [`crate::phonewire`].
//!
//! Safety: [`dial`] accepts nothing but a plain number (`+` and 3 to 15 digits), so no text can add a second command (`;`, a carriage return) or a
//! network code (`*21*...#` call forwarding, `#31#`). Every line read is capped at [`MAX_LINE`] and a line that does not parse is [`Line::Other`], never a panic.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.

/// Longest line kept.
pub const MAX_LINE: usize = 256;

/// A number that may be dialled: optional `+`, then 3 to 15 digits.
pub fn plain_number(n: &str) -> bool {
    let d = n.strip_prefix('+').unwrap_or(n);
    (3..=15).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())
}

pub fn dial(number: &str) -> Result<Vec<u8>, String> {
    if !plain_number(number) {
        return Err("only a plain phone number can be dialled".into());
    }
    Ok(format!("ATD{number};\r").into_bytes())
}

pub fn answer() -> Vec<u8> {
    b"ATA\r".to_vec()
}

pub fn hangup() -> Vec<u8> {
    b"AT+CHUP\r".to_vec()
}

pub fn list_calls() -> Vec<u8> {
    b"AT+CLCC\r".to_vec()
}

/// Our supported features, sent as the first step of the service-level connection.
pub fn features(bits: u32) -> Vec<u8> {
    format!("AT+BRSF={bits}\r").into_bytes()
}

pub fn caller_id_on() -> Vec<u8> {
    b"AT+CLIP=1\r".to_vec()
}

/// Service-level connection step: ask which indicators the phone has (`+CIND: ("service",(0,1)),...`).
pub fn indicators_help() -> Vec<u8> {
    b"AT+CIND=?\r".to_vec()
}

/// Service-level connection step: read the indicator values now (`+CIND: 1,0,0,...`).
pub fn indicators() -> Vec<u8> {
    b"AT+CIND?\r".to_vec()
}

/// Service-level connection step: switch indicator reporting on (`+CIEV` lines arrive by themselves).
pub fn event_reporting() -> Vec<u8> {
    b"AT+CMER=3,0,0,1\r".to_vec()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallStatus {
    Active,
    Held,
    Dialing,
    Alerting,
    Incoming,
    Waiting,
}

impl CallStatus {
    pub fn from_code(n: u32) -> Option<CallStatus> {
        Some(match n {
            0 => CallStatus::Active,
            1 => CallStatus::Held,
            2 => CallStatus::Dialing,
            3 => CallStatus::Alerting,
            4 => CallStatus::Incoming,
            5 => CallStatus::Waiting,
            _ => return None,
        })
    }
    pub fn word(self) -> &'static str {
        match self {
            CallStatus::Active => "in a call",
            CallStatus::Held => "on hold",
            CallStatus::Dialing => "dialling",
            CallStatus::Alerting => "ringing at the other end",
            CallStatus::Incoming => "incoming",
            CallStatus::Waiting => "waiting",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallEntry {
    pub index: u32,
    pub incoming: bool,
    pub status: CallStatus,
    /// Empty when the phone gave none.
    pub number: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Ok,
    Error,
    NoCarrier,
    Ring,
    Clip { number: String },
    Brsf(u32),
    Ciev { indicator: u32, value: u32 },
    /// `+CIND: ("service",(0,1)),("call",(0,1)),...`: the indicator names, in the order of their numbers (the first is number 1).
    CindNames(Vec<String>),
    /// `+CIND: 1,0,0,...`: the indicator values now, in the same order.
    Cind(Vec<u32>),
    Clcc(CallEntry),
    Other(String),
}

/// Cut complete lines (ended by CR or LF, empty ones dropped) out of what arrived; the unfinished end is returned to be kept for the next read.
pub fn split_lines(buf: &[u8]) -> (Vec<String>, Vec<u8>) {
    let mut lines = Vec::new();
    let mut cur = Vec::new();
    let mut last_end = 0;
    for (i, b) in buf.iter().enumerate() {
        if *b == b'\r' || *b == b'\n' {
            if !cur.is_empty() {
                lines.push(String::from_utf8_lossy(&cur).to_string());
                cur.clear();
            }
            last_end = i + 1;
        } else {
            cur.push(*b);
        }
    }
    (lines, buf[last_end..].to_vec())
}

fn nums(s: &str) -> Vec<&str> {
    s.split(',').map(str::trim).collect()
}

pub fn parse_line(l: &str) -> Line {
    let l = l.trim();
    if l.len() > MAX_LINE {
        return Line::Other(l.chars().take(MAX_LINE).collect());
    }
    let other = || Line::Other(l.to_string());
    match l {
        "OK" => return Line::Ok,
        "ERROR" | "BUSY" | "NO ANSWER" | "NO DIALTONE" => return Line::Error,
        "NO CARRIER" => return Line::NoCarrier,
        "RING" => return Line::Ring,
        _ => {}
    }
    if l.starts_with("+CME ERROR") || l.starts_with("+CMS ERROR") {
        return Line::Error;
    }
    if let Some(r) = l.strip_prefix("+CLIP:") {
        let r = r.trim();
        return match r.strip_prefix('"').and_then(|x| x.split_once('"')) {
            Some((n, _)) => Line::Clip { number: n.to_string() },
            None => other(),
        };
    }
    if let Some(r) = l.strip_prefix("+BRSF:") {
        return r.trim().parse().map(Line::Brsf).unwrap_or_else(|_| other());
    }
    if let Some(r) = l.strip_prefix("+CIND:") {
        if r.contains('(') {
            let names: Vec<String> = r.split("(\"").skip(1).filter_map(|p| p.split_once('"').map(|(n, _)| n.to_string())).take(32).collect();
            return if names.is_empty() { other() } else { Line::CindNames(names) };
        }
        let v: Vec<u32> = r.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        return if v.is_empty() || v.len() != r.split(',').count() || v.len() > 32 { other() } else { Line::Cind(v) };
    }
    if let Some(r) = l.strip_prefix("+CIEV:") {
        let p = nums(r);
        return match (p.first().and_then(|x| x.parse().ok()), p.get(1).and_then(|x| x.parse().ok())) {
            (Some(indicator), Some(value)) if p.len() == 2 => Line::Ciev { indicator, value },
            _ => other(),
        };
    }
    if let Some(r) = l.strip_prefix("+CLCC:") {
        let p = nums(r);
        if p.len() >= 5 {
            let idx = p[0].parse().ok();
            let dir = p[1].parse::<u32>().ok();
            let st = p[2].parse().ok().and_then(CallStatus::from_code);
            if let (Some(index), Some(dir), Some(status)) = (idx, dir, st) {
                let number = p.get(5).map(|n| n.trim_matches('"').to_string()).unwrap_or_default();
                return Line::Clcc(CallEntry { index, incoming: dir == 1, status, number });
            }
        }
    }
    other()
}

#[cfg(test)]
#[path = "hfpat_tests.rs"]
mod tests;
