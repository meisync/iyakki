//! The two-way clipboard between a phone and an IYAKKI instance (EXPERIMENTAL): what may travel, how big it may be, and why one copied
//! text never bounces between the two ends.
//!
//! One [`ClipSync`] runs on each end. The platform tells it "the local clipboard changed" ([`ClipSync::local_changed`]) and hands it what
//! arrived from the other end ([`ClipSync::remote_arrived`]); it answers with the bytes to send, the item to put on the clipboard, or the
//! reason nothing happens. The transport (a message on the client session) and the approval (first use per device, on the instance, as
//! CLIENT-SPLIT-DESIGN.md section 7 asks) are not in here.
//!
//! Loop prevention: putting a received item on the clipboard makes the platform report a local change; that report is recognised (same
//! kind and content as the item just applied) and is not sent back. Three more guards: an item that carries this end's own id is dropped,
//! an item whose number is not newer than the last one seen from its sender is dropped (a replay), and automatic sends keep a gap of
//! [`MIN_GAP_MS`], so a fault elsewhere cannot become a storm.
//!
//! A clipboard may hold a password: an item marked sensitive is never sent by itself (only when the person presses the button,
//! [`ClipSync::send_confirmed`]), and `Debug` of an item prints its size, never its content.

use crate::bytes::fnv64;

/// The longest text, in bytes.
pub const MAX_TEXT: usize = 256 * 1024;
/// The longest address, in bytes.
pub const MAX_URL: usize = 2048;
/// The biggest picture (a PNG file), in bytes.
pub const MAX_PNG: usize = 2 * 1024 * 1024;
/// Automatic sends are at least this far apart.
pub const MIN_GAP_MS: u64 = 300;
/// Senders whose last number is remembered (the oldest is forgotten past this).
const MAX_ORIGINS: usize = 8;

const MAGIC: [u8; 3] = *b"IYC";
const VERSION: u8 = 1;
const HEAD: usize = 3 + 1 + 1 + 1 + 8 + 8 + 4;
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// What an item is. The numbers are the wire values and never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Text = 1,
    Url = 2,
    Png = 3,
}

impl ClipKind {
    /// The most bytes an item of this kind may have.
    pub fn max(self) -> usize {
        match self {
            ClipKind::Text => MAX_TEXT,
            ClipKind::Url => MAX_URL,
            ClipKind::Png => MAX_PNG,
        }
    }
}

/// One clipboard item on its way. `origin` is the id of the end that copied it, `seq` that end's running number.
#[derive(Clone, PartialEq, Eq)]
pub struct ClipItem {
    pub kind: ClipKind,
    pub origin: u64,
    pub seq: u64,
    pub sensitive: bool,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for ClipItem {
    // a clipboard may hold a password: the content is never printed
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClipItem({:?}, {} bytes, origin {:016x}, seq {}{})", self.kind, self.data.len(), self.origin, self.seq, if self.sensitive { ", sensitive" } else { "" })
    }
}

/// Why an item is not acceptable or a message cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipError {
    Short,
    BadMagic,
    BadVersion(u8),
    UnknownKind(u8),
    UnknownFlags(u8),
    Empty,
    TooBig { kind: ClipKind, len: usize, max: usize },
    /// Not UTF-8, or it holds a NUL.
    NotText,
    /// Not an `http://` or `https://` address without spaces or control characters.
    NotUrl,
    /// It does not start like a PNG file.
    NotPng,
    /// The length in the head and the bytes that follow disagree.
    Length,
}

impl ClipError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            ClipError::Empty => "There is nothing to send: the clipboard is empty.".into(),
            ClipError::TooBig { kind, len, max } => format!("This {} is too big to send ({len} bytes; the most is {max}).", match kind { ClipKind::Text => "text", ClipKind::Url => "address", ClipKind::Png => "picture" }),
            ClipError::NotText => "This is not plain text, so it is not sent.".into(),
            ClipError::NotUrl => "This is not a web address, so it is not sent as one.".into(),
            ClipError::NotPng => "This is not a PNG picture, so it is not sent.".into(),
            _ => "The clipboard message could not be read; nothing was changed.".into(),
        }
    }
}

/// The rules for the content of an item, the same on both ends and in both directions.
pub fn check(kind: ClipKind, data: &[u8]) -> Result<(), ClipError> {
    if data.is_empty() {
        return Err(ClipError::Empty);
    }
    if data.len() > kind.max() {
        return Err(ClipError::TooBig { kind, len: data.len(), max: kind.max() });
    }
    match kind {
        ClipKind::Text => match std::str::from_utf8(data) {
            Ok(t) if !t.contains('\0') => Ok(()),
            _ => Err(ClipError::NotText),
        },
        ClipKind::Url => match std::str::from_utf8(data) {
            Ok(t) if t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).is_some_and(|rest| !rest.is_empty()) && !t.chars().any(|c| c.is_control() || c.is_whitespace()) => Ok(()),
            _ => Err(ClipError::NotUrl),
        },
        ClipKind::Png => {
            if data.starts_with(PNG_SIGNATURE) {
                Ok(())
            } else {
                Err(ClipError::NotPng)
            }
        }
    }
}

/// The message for an item: `IYC`, version, kind, flags (bit 0: sensitive), origin, seq, length (all big-endian), then the content.
pub fn encode(item: &ClipItem) -> Result<Vec<u8>, ClipError> {
    check(item.kind, &item.data)?;
    let mut out = Vec::with_capacity(HEAD + item.data.len());
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.push(item.kind as u8);
    out.push(item.sensitive as u8);
    out.extend_from_slice(&item.origin.to_be_bytes());
    out.extend_from_slice(&item.seq.to_be_bytes());
    out.extend_from_slice(&(item.data.len() as u32).to_be_bytes());
    out.extend_from_slice(&item.data);
    Ok(out)
}

/// The item of a message; every rule of [`check`] applies, and the length must be exact.
pub fn decode(bytes: &[u8]) -> Result<ClipItem, ClipError> {
    if bytes.len() < HEAD {
        return Err(ClipError::Short);
    }
    if bytes[..3] != MAGIC {
        return Err(ClipError::BadMagic);
    }
    if bytes[3] != VERSION {
        return Err(ClipError::BadVersion(bytes[3]));
    }
    let kind = match bytes[4] {
        1 => ClipKind::Text,
        2 => ClipKind::Url,
        3 => ClipKind::Png,
        k => return Err(ClipError::UnknownKind(k)),
    };
    if bytes[5] > 1 {
        return Err(ClipError::UnknownFlags(bytes[5]));
    }
    let origin = u64::from_be_bytes(bytes[6..14].try_into().unwrap_or_default());
    let seq = u64::from_be_bytes(bytes[14..22].try_into().unwrap_or_default());
    let len = u32::from_be_bytes(bytes[22..26].try_into().unwrap_or_default()) as usize;
    // the limit is checked on the claimed length before anything is copied
    if len > kind.max() {
        return Err(ClipError::TooBig { kind, len, max: kind.max() });
    }
    if bytes.len() - HEAD != len {
        return Err(ClipError::Length);
    }
    let data = bytes[HEAD..].to_vec();
    check(kind, &data)?;
    Ok(ClipItem { kind, origin, seq, sensitive: bytes[5] == 1, data })
}

/// What this end allows. Both directions are off until the person turns them on; pictures are a separate switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClipPolicy {
    pub send: bool,
    pub receive: bool,
    pub pictures: bool,
}

/// Why nothing happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    /// Sending is switched off on this end.
    SendOff,
    /// Receiving is switched off on this end.
    ReceiveOff,
    /// Pictures are switched off on this end.
    PicturesOff,
    /// The local change is the item that was just received: sending it back would start a loop.
    Echo,
    /// The same content as the last item sent or applied.
    Same,
    /// Marked sensitive (a password manager's copy): only the person's button sends it.
    Sensitive,
    /// An automatic send came less than [`MIN_GAP_MS`] after the last one; the caller may try again after the gap.
    TooFast,
    /// The item carries this end's own id: a reflection.
    OwnItem,
    /// The item's number is not newer than the last one from its sender.
    Replay,
    /// The content or the message breaks a rule.
    Refused(ClipError),
}

/// The answer to a local change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outgoing {
    /// Send these bytes to the other end.
    Send(Vec<u8>),
    Skip(Skip),
}

/// The answer to a message from the other end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// Put this on the local clipboard.
    Apply(ClipItem),
    Skip(Skip),
}

/// The clipboard rules of one end. See the module text.
#[derive(Debug)]
pub struct ClipSync {
    me: u64,
    policy: ClipPolicy,
    next_seq: u64,
    /// What the local clipboard holds as far as this end knows: the last item sent or applied, and whether it was applied (came from
    /// the other end). One value, not two: after "a" was sent and "b" applied, a new copy of "a" is a real change and is sent.
    current: Option<((ClipKind, usize, u64), bool)>,
    last_send_ms: Option<u64>,
    seen: Vec<(u64, u64)>,
}

fn mark(kind: ClipKind, data: &[u8]) -> (ClipKind, usize, u64) {
    (kind, data.len(), fnv64(data))
}

impl ClipSync {
    /// `me` is this end's id (a random number made once at pairing); the two ends must differ.
    pub fn new(me: u64, policy: ClipPolicy) -> ClipSync {
        ClipSync { me, policy, next_seq: 1, current: None, last_send_ms: None, seen: Vec::new() }
    }

    pub fn policy(&self) -> ClipPolicy {
        self.policy
    }

    /// A switch changed. Turning a direction off takes effect on the next call.
    pub fn set_policy(&mut self, policy: ClipPolicy) {
        self.policy = policy;
    }

    fn allowed_out(&self, kind: ClipKind, data: &[u8]) -> Result<(), Skip> {
        if !self.policy.send {
            return Err(Skip::SendOff);
        }
        if kind == ClipKind::Png && !self.policy.pictures {
            return Err(Skip::PicturesOff);
        }
        check(kind, data).map_err(Skip::Refused)
    }

    fn send(&mut self, kind: ClipKind, data: &[u8], sensitive: bool, now_ms: u64) -> Outgoing {
        let item = ClipItem { kind, origin: self.me, seq: self.next_seq, sensitive, data: data.to_vec() };
        match encode(&item) {
            Ok(bytes) => {
                self.next_seq += 1;
                self.current = Some((mark(kind, data), false));
                self.last_send_ms = Some(now_ms);
                Outgoing::Send(bytes)
            }
            Err(e) => Outgoing::Skip(Skip::Refused(e)),
        }
    }

    /// The platform saw the local clipboard change by itself (a copy in some app, or this end applying a received item).
    pub fn local_changed(&mut self, kind: ClipKind, data: &[u8], sensitive: bool, now_ms: u64) -> Outgoing {
        if let Err(s) = self.allowed_out(kind, data) {
            return Outgoing::Skip(s);
        }
        let m = mark(kind, data);
        match self.current {
            Some((c, true)) if c == m => return Outgoing::Skip(Skip::Echo),
            Some((c, false)) if c == m => return Outgoing::Skip(Skip::Same),
            _ => {}
        }
        if sensitive {
            return Outgoing::Skip(Skip::Sensitive);
        }
        if self.last_send_ms.is_some_and(|t| now_ms.saturating_sub(t) < MIN_GAP_MS) {
            return Outgoing::Skip(Skip::TooFast);
        }
        self.send(kind, data, false, now_ms)
    }

    /// The person pressed "send the clipboard" for this one item: a sensitive item and a repeat are sent too. The switches and the content
    /// rules still hold.
    pub fn send_confirmed(&mut self, kind: ClipKind, data: &[u8], sensitive: bool, now_ms: u64) -> Outgoing {
        if let Err(s) = self.allowed_out(kind, data) {
            return Outgoing::Skip(s);
        }
        self.send(kind, data, sensitive, now_ms)
    }

    /// A clipboard message came from the other end.
    pub fn remote_arrived(&mut self, bytes: &[u8]) -> Incoming {
        if !self.policy.receive {
            return Incoming::Skip(Skip::ReceiveOff);
        }
        let item = match decode(bytes) {
            Ok(i) => i,
            Err(e) => return Incoming::Skip(Skip::Refused(e)),
        };
        if item.origin == self.me {
            return Incoming::Skip(Skip::OwnItem);
        }
        if item.kind == ClipKind::Png && !self.policy.pictures {
            return Incoming::Skip(Skip::PicturesOff);
        }
        match self.seen.iter_mut().find(|(o, _)| *o == item.origin) {
            Some((_, last)) if item.seq <= *last => return Incoming::Skip(Skip::Replay),
            Some((_, last)) => *last = item.seq,
            None => {
                if self.seen.len() >= MAX_ORIGINS {
                    self.seen.remove(0);
                }
                self.seen.push((item.origin, item.seq));
            }
        }
        let m = mark(item.kind, &item.data);
        if self.current.is_some_and(|(c, _)| c == m) {
            // the clipboard holds this already: nothing to put there
            return Incoming::Skip(Skip::Same);
        }
        self.current = Some((m, true));
        Incoming::Apply(item)
    }
}
