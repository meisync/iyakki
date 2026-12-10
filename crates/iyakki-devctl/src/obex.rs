//! OBEX (the object exchange of IrDA, used by the Bluetooth message, phone book and file profiles) as pure packets: no socket here.
//! The channel (RFCOMM or L2CAP) is owned by the layer above, which feeds whole packets in and sends what comes out ([`crate::phonewire`]).
//!
//! A packet is `opcode (1) | length (2, big endian, the whole packet) | body`; a Connect also has four bytes (version, flags, max packet) before the
//! headers. A header is `id (1) | value`, the top two bits of the id say the form: 00 text (UTF-16BE, null ended, length-prefixed), 01 bytes
//! (length-prefixed), 10 one byte, 11 four bytes. Everything read from the phone is bounds-checked: a wrong length is an error, never a read past the end.
//!
//! Written from the OBEX 1.5 and MAP/PBAP specifications; no third-party code. To remove: delete this file, `mapmsg`, `pbap`, `phonewire` and their lines in `lib.rs`.

/// The MAP message access service's Target UUID (bb582b40-420c-11db-b0de-0800200c9a66).
pub const MAP_MAS_TARGET: [u8; 16] = [0xbb, 0x58, 0x2b, 0x40, 0x42, 0x0c, 0x11, 0xdb, 0xb0, 0xde, 0x08, 0x00, 0x20, 0x0c, 0x9a, 0x66];

/// The most bytes one assembled object may have (a listing or a phone book); more is refused.
pub const MAX_OBJECT: usize = 1 << 20;

/// What a request asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Connect,
    Disconnect,
    Put,
    PutFinal,
    Get,
    GetFinal,
    SetPath,
}

impl Op {
    pub fn code(self) -> u8 {
        match self {
            Op::Connect => 0x80,
            Op::Disconnect => 0x81,
            Op::Put => 0x02,
            Op::PutFinal => 0x82,
            Op::Get => 0x03,
            Op::GetFinal => 0x83,
            Op::SetPath => 0x85,
        }
    }
}

/// One header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    Name(String),
    Type(Vec<u8>),
    Length(u32),
    Target(Vec<u8>),
    ConnectionId(u32),
    AppParams(Vec<u8>),
    Body(Vec<u8>),
    EndOfBody(Vec<u8>),
    /// A header this module does not know: id and raw value (kept so nothing is lost; never acted on).
    Other(u8, Vec<u8>),
}

pub fn encode_headers(hs: &[Header]) -> Vec<u8> {
    let mut o = Vec::new();
    for h in hs {
        match h {
            Header::Name(s) => {
                let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
                v.extend([0, 0]);
                text(&mut o, 0x01, &v);
            }
            Header::Type(b) => {
                let mut v = b.clone();
                v.push(0);
                text(&mut o, 0x42, &v);
            }
            Header::Length(n) => four(&mut o, 0xC3, *n),
            Header::ConnectionId(n) => four(&mut o, 0xCB, *n),
            Header::Target(b) => text(&mut o, 0x46, b),
            Header::AppParams(b) => text(&mut o, 0x4C, b),
            Header::Body(b) => text(&mut o, 0x48, b),
            Header::EndOfBody(b) => text(&mut o, 0x49, b),
            Header::Other(id, b) => text(&mut o, *id, b),
        }
    }
    o
}

fn text(o: &mut Vec<u8>, id: u8, v: &[u8]) {
    o.push(id);
    o.extend(((v.len() + 3) as u16).to_be_bytes());
    o.extend(v);
}

fn four(o: &mut Vec<u8>, id: u8, n: u32) {
    o.push(id);
    o.extend(n.to_be_bytes());
}

pub fn parse_headers(b: &[u8]) -> Result<Vec<Header>, String> {
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let id = b[i];
        i += 1;
        match id >> 6 {
            0 | 1 => {
                if i + 2 > b.len() {
                    return Err("a header is cut short".into());
                }
                let len = u16::from_be_bytes([b[i], b[i + 1]]) as usize;
                if len < 3 || i - 1 + len > b.len() {
                    return Err("a header is longer than its packet".into());
                }
                let v = &b[i + 2..i - 1 + len];
                i = i - 1 + len;
                out.push(match id {
                    0x01 => {
                        if v.len() % 2 != 0 {
                            return Err("a name has an odd length".into());
                        }
                        let u: Vec<u16> = v.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
                        Header::Name(String::from_utf16_lossy(&u))
                    }
                    0x42 => Header::Type(v.strip_suffix(&[0]).unwrap_or(v).to_vec()),
                    0x46 => Header::Target(v.to_vec()),
                    0x4C => Header::AppParams(v.to_vec()),
                    0x48 => Header::Body(v.to_vec()),
                    0x49 => Header::EndOfBody(v.to_vec()),
                    _ => Header::Other(id, v.to_vec()),
                });
            }
            2 => {
                if i + 1 > b.len() {
                    return Err("a header is cut short".into());
                }
                out.push(Header::Other(id, vec![b[i]]));
                i += 1;
            }
            _ => {
                if i + 4 > b.len() {
                    return Err("a header is cut short".into());
                }
                let n = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
                i += 4;
                out.push(match id {
                    0xC3 => Header::Length(n),
                    0xCB => Header::ConnectionId(n),
                    _ => Header::Other(id, n.to_be_bytes().to_vec()),
                });
            }
        }
    }
    Ok(out)
}

fn finish(mut p: Vec<u8>) -> Vec<u8> {
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

/// A Connect request (OBEX 1.0, no flags) with an optional Target.
pub fn connect_request(target: Option<&[u8]>, max_packet: u16) -> Vec<u8> {
    let mut p = vec![0x80, 0, 0, 0x10, 0x00];
    p.extend(max_packet.to_be_bytes());
    if let Some(t) = target {
        p.extend(encode_headers(&[Header::Target(t.to_vec())]));
    }
    finish(p)
}

/// Any request but Connect and SetPath.
pub fn request(op: Op, headers: &[Header]) -> Vec<u8> {
    let mut p = vec![op.code(), 0, 0];
    p.extend(encode_headers(headers));
    finish(p)
}

/// SetPath into the child folder `name` (flags: do not create), or to the root when `name` is empty (an empty Name header, flags 2 as the spec says).
pub fn set_path_request(conn: Option<u32>, name: &str) -> Vec<u8> {
    let mut p = vec![0x85, 0, 0, 0x02, 0x00];
    let mut hs = Vec::new();
    if let Some(c) = conn {
        hs.push(Header::ConnectionId(c));
    }
    hs.push(Header::Name(name.to_string()));
    p.extend(encode_headers(&hs));
    finish(p)
}

/// What came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub code: u8,
    pub headers: Vec<Header>,
    /// For a Connect answer: the biggest packet the phone takes.
    pub max_packet: Option<u16>,
}

impl Response {
    pub fn is_ok(&self) -> bool {
        self.code & 0x7F == 0x20
    }
    pub fn is_continue(&self) -> bool {
        self.code & 0x7F == 0x10
    }
    pub fn connection_id(&self) -> Option<u32> {
        self.headers.iter().find_map(|h| if let Header::ConnectionId(n) = h { Some(*n) } else { None })
    }
    pub fn body(&self) -> Vec<u8> {
        self.headers.iter().filter_map(|h| match h { Header::Body(b) | Header::EndOfBody(b) => Some(b.clone()), _ => None }).flatten().collect()
    }
    /// The refusal in words.
    pub fn words(&self) -> &'static str {
        match self.code & 0x7F {
            0x20 | 0x10 => "accepted",
            0x40 => "the phone did not understand the request",
            0x41 => "the phone wants a password",
            0x43 => "the phone says this is not allowed (allow message or contact access on the phone)",
            0x44 => "the phone has no such folder or message",
            0x53 => "the phone is busy or the service is not available",
            _ => "the phone refused the request",
        }
    }
}

pub fn parse_response(b: &[u8], connect: bool) -> Result<Response, String> {
    if b.len() < 3 {
        return Err("the answer is too short".into());
    }
    if u16::from_be_bytes([b[1], b[2]]) as usize != b.len() {
        return Err("the answer's length does not match its bytes".into());
    }
    let mut at = 3;
    let mut max_packet = None;
    if connect && b[0] & 0x7F == 0x20 {
        if b.len() < 7 {
            return Err("the connect answer is too short".into());
        }
        max_packet = Some(u16::from_be_bytes([b[5], b[6]]));
        at = 7;
    }
    Ok(Response { code: b[0], headers: parse_headers(&b[at..])?, max_packet })
}

/// Application parameters (tag, length, value), the form MAP and PBAP use for counts, offsets and filters.
pub fn app_params(items: &[(u8, Vec<u8>)]) -> Vec<u8> {
    items.iter().flat_map(|(t, v)| [vec![*t, v.len().min(255) as u8], v.iter().take(255).copied().collect()].concat()).collect()
}

pub fn parse_app_params(b: &[u8]) -> Result<Vec<(u8, Vec<u8>)>, String> {
    let mut i = 0;
    let mut o = Vec::new();
    while i < b.len() {
        if i + 2 > b.len() || i + 2 + b[i + 1] as usize > b.len() {
            return Err("an application parameter is cut short".into());
        }
        let n = b[i + 1] as usize;
        o.push((b[i], b[i + 2..i + 2 + n].to_vec()));
        i += 2 + n;
    }
    Ok(o)
}

#[cfg(test)]
#[path = "obex_tests.rs"]
mod tests;
