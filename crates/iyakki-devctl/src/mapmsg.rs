//! The bodies of the Bluetooth Message Access Profile (MAP 1.2), as pure text codecs: the message listing the phone sends (a small XML), the
//! bMessage it sends for one message, and the bMessage this computer pushes to have the phone send an SMS. No socket and no clock here.
//!
//! Everything read is untrusted: the XML is scanned for `<msg .../>` elements only (no entities beyond the five, no nesting, no doctype), the list is
//! cut at [`MAX_LISTING`], and a bMessage is read by its fixed layout so a text that contains `BEGIN:VCARD` stays text. Sending is SMS only (MMS is read
//! as text, never sent: docs/development/BT-PHONE-PLAN.md).
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.

/// Most entries read from one listing.
pub const MAX_LISTING: usize = 200;
/// Most characters of one SMS this computer pushes (160 single, 10 joined messages of 153).
pub const MAX_SMS_CHARS: usize = 1530;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgKind {
    Sms,
    Mms,
    Email,
    Other,
}

impl MsgKind {
    fn from_type(t: &str) -> MsgKind {
        match t {
            "SMS_GSM" | "SMS_CDMA" => MsgKind::Sms,
            "MMS" => MsgKind::Mms,
            "EMAIL" => MsgKind::Email,
            _ => MsgKind::Other,
        }
    }
}

/// One line of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgEntry {
    pub handle: String,
    pub subject: String,
    pub datetime: String,
    pub sender_name: String,
    pub sender_number: String,
    pub kind: MsgKind,
    pub read: bool,
    pub sent: bool,
    pub attachment_size: u64,
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The attributes of one element's opening text, `name="value"` pairs.
fn attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && !(b[i].is_alphanumeric() || b[i] == '_') {
            i += 1;
        }
        let st = i;
        while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
            i += 1;
        }
        let name: String = b[st..i].iter().collect();
        if i + 1 < b.len() && b[i] == '=' && b[i + 1] == '"' {
            let vs = i + 2;
            let mut j = vs;
            while j < b.len() && b[j] != '"' {
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            out.push((name, unescape(&b[vs..j].iter().collect::<String>())));
            i = j + 1;
        }
    }
    out
}

pub fn parse_messages_listing(xml: &str) -> Result<Vec<MsgEntry>, String> {
    if !xml.contains("<MAP-msg-listing") {
        return Err("this is not a message listing".into());
    }
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(p) = rest.find("<msg ") {
        let after = &rest[p + 5..];
        let end = after.find('>').unwrap_or(after.len());
        let a = attrs(&after[..end]);
        let get = |k: &str| a.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        out.push(MsgEntry {
            handle: get("handle"),
            subject: get("subject"),
            datetime: get("datetime"),
            sender_name: get("sender_name"),
            sender_number: get("sender_addressing"),
            kind: MsgKind::from_type(&get("type")),
            read: get("read") == "yes",
            sent: get("sent") == "yes",
            attachment_size: get("attachment_size").parse().unwrap_or(0),
        });
        if out.len() >= MAX_LISTING {
            break;
        }
        rest = &after[end..];
    }
    Ok(out)
}

/// Most events read from one event report.
pub const MAX_EVENTS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    NewMessage,
    Other,
}

/// One event of the report the phone pushes over the MAP notification service (MNS, F-NET-38).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgEvent {
    pub kind: EventKind,
    pub handle: String,
    pub folder: String,
    pub msg_kind: MsgKind,
}

/// The events of an MNS event report. Read like the listing: scanned for `<event .../>` elements only; an event whose handle is not hexadecimal (1 to 16
/// digits) is dropped, so nothing odd reaches a message call; at most [`MAX_EVENTS`].
pub fn parse_event_report(xml: &str) -> Result<Vec<MsgEvent>, String> {
    if !xml.contains("<MAP-event-report") {
        return Err("this is not an event report".into());
    }
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(p) = rest.find("<event ") {
        let after = &rest[p + 7..];
        let end = after.find('>').unwrap_or(after.len());
        let a = attrs(&after[..end]);
        let get = |k: &str| a.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let handle = get("handle");
        if !handle.is_empty() && handle.len() <= 16 && handle.chars().all(|c| c.is_ascii_hexdigit()) {
            out.push(MsgEvent {
                kind: if get("type") == "NewMessage" { EventKind::NewMessage } else { EventKind::Other },
                handle,
                folder: get("folder").chars().take(120).collect(),
                msg_kind: MsgKind::from_type(&get("msg_type")),
            });
            if out.len() >= MAX_EVENTS {
                break;
            }
        }
        rest = &after[end..];
    }
    Ok(out)
}

/// The bMessage that makes the phone send `text` to `to` (the number is checked here as well: digits and a leading plus, nothing that could add a line).
pub fn encode_bmessage_sms(to: &str, text: &str) -> Result<String, String> {
    if to.len() < 3 || to.len() > 16 || !to.chars().enumerate().all(|(i, c)| c.is_ascii_digit() || (i == 0 && c == '+')) {
        return Err("the number is not a plain phone number".into());
    }
    if text.is_empty() {
        return Err("the message is empty".into());
    }
    if text.chars().count() > MAX_SMS_CHARS {
        return Err(format!("the message is longer than {MAX_SMS_CHARS} characters"));
    }
    if text.lines().any(|l| l.trim().starts_with("END:") || l.trim().starts_with("BEGIN:")) {
        return Err("a line that starts with BEGIN: or END: cannot be sent".into());
    }
    let msg = format!("BEGIN:MSG\r\n{text}\r\nEND:MSG\r\n");
    Ok(format!(
        "BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:UNREAD\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/outbox\r\nBEGIN:BENV\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nN:\r\nTEL:{to}\r\nEND:VCARD\r\nBEGIN:BBODY\r\nCHARSET:UTF-8\r\nLENGTH:{}\r\n{msg}END:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n",
        msg.len()
    ))
}

/// One message read from the phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BMsg {
    pub read: bool,
    pub kind: MsgKind,
    pub folder: String,
    /// (name, number) of each vCard before the body (sender or receivers).
    pub parties: Vec<(String, String)>,
    pub text: String,
}

pub fn parse_bmessage(s: &str) -> Result<BMsg, String> {
    if !s.trim_start().starts_with("BEGIN:BMSG") {
        return Err("this is not a message".into());
    }
    let (head, body) = match (s.find("BEGIN:MSG"), s.rfind("END:MSG")) {
        (Some(a), Some(b)) if a < b => (&s[..a], s[a + "BEGIN:MSG".len()..b].trim_matches(|c| c == '\r' || c == '\n').to_string()),
        _ => return Err("the message has no body".into()),
    };
    let field = |k: &str| head.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
    let mut parties = Vec::new();
    let mut name = String::new();
    let mut tel = String::new();
    let mut inside = false;
    for l in head.lines().map(str::trim) {
        if l == "BEGIN:VCARD" {
            inside = true;
            name.clear();
            tel.clear();
        } else if l == "END:VCARD" {
            if inside {
                parties.push((name.clone(), tel.clone()));
            }
            inside = false;
        } else if inside {
            if let Some(v) = l.strip_prefix("N:") {
                name = v.trim().to_string();
            } else if let Some(v) = l.strip_prefix("TEL:") {
                tel = v.trim().to_string();
            }
        }
    }
    Ok(BMsg { read: field("STATUS:") == "READ", kind: MsgKind::from_type(&field("TYPE:")), folder: field("FOLDER:"), parties, text: body })
}

#[cfg(test)]
#[path = "mapmsg_tests.rs"]
mod tests;
