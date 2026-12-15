//! Find computers (F-MOB-60, EXPERIMENTAL): the pure rules of looking for IYAKKI computers on a private network, for the phone's "Find computers on
//! this network" (when a VPN to home is on), the `iyakki dev discover` command and the chat tool `find_computers`.
//!
//! A computer answers `GET /.well-known/iyakki` with five facts and nothing else (product, version, its name, the SHA-256 of its certificate, whether
//! client connections are on). A look sends that one plain request, no cookie, no credential, no body, and reads at most [`MAX_ANSWER`] bytes; the
//! certificate is accepted ONLY to read that answer and its fingerprint (the caller's job): whether the computer is the person's own is decided
//! afterwards by the person, by comparing the fingerprint, and a computer not paired yet still needs its one-time code.
//!
//! Bounds (all enforced here, tested): only private IPv4 ranges (10/8, 172.16/12, 192.168/16: addresses of a home network or a VPN's inside, never the
//! internet); at most [`MAX_HOSTS`] hosts in all (a /22); at most [`PARALLEL`] looks at once; a timeout of [`TIMEOUT_MS`] for each; and a cancel flag that is
//! looked at before every look. The network is a trait with a fake in the tests.

use std::fmt;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// The path a computer answers on.
pub const PATH: &str = "/.well-known/iyakki";
/// The most hosts one scan looks at, all ranges together.
pub const MAX_HOSTS: usize = 1024;
/// Looks at the same time.
pub const PARALLEL: usize = 32;
/// The time one look may take, in milliseconds (connect, handshake and answer).
pub const TIMEOUT_MS: u64 = 1500;
/// The most bytes of an answer that are read.
pub const MAX_ANSWER: usize = 2048;
/// The longest name or version that is kept.
pub const MAX_NAME: usize = 40;
/// The port computers listen on unless the person set another.
pub const DEFAULT_PORT: u16 = 8443;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoverError {
    /// Not an `a.b.c.d/n` range.
    BadRange,
    /// A range outside the private ones: it is never looked at.
    NotPrivate,
    /// More than [`MAX_HOSTS`] hosts.
    TooBig,
    /// No range, or no port, or a port that is not one.
    Nothing,
    /// Not an answer of an IYAKKI computer.
    BadAnswer,
}

impl DiscoverError {
    /// The sentence a screen shows.
    pub fn sentence(self) -> &'static str {
        match self {
            DiscoverError::BadRange => "That is not a network range. Write it like 192.168.1.0/24.",
            DiscoverError::NotPrivate => "Only private networks are looked at (10.x.x.x, 172.16.x.x to 172.31.x.x, 192.168.x.x): never the internet.",
            DiscoverError::TooBig => "That is too many addresses to look at (the most is 1022: a /22 or smaller).",
            DiscoverError::Nothing => "There is no network or port to look at.",
            DiscoverError::BadAnswer => "That was not the answer of an IYAKKI computer.",
        }
    }
}

/// A private IPv4 address: 10/8, 172.16/12 or 192.168/16.
pub fn is_private(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

/// An IPv4 range as the network address and the prefix length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    net: u32,
    prefix: u8,
}

impl Cidr {
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    pub fn network(&self) -> Ipv4Addr {
        Ipv4Addr::from(self.net)
    }
}

impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", Ipv4Addr::from(self.net), self.prefix)
    }
}

/// Read `a.b.c.d/n` (no spaces, no other form). Host bits are cleared: `192.168.1.77/24` is `192.168.1.0/24`.
pub fn parse_cidr(text: &str) -> Result<Cidr, DiscoverError> {
    let (a, n) = text.split_once('/').ok_or(DiscoverError::BadRange)?;
    if n.is_empty() || n.len() > 2 || !n.bytes().all(|b| b.is_ascii_digit()) || a.is_empty() || !a.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(DiscoverError::BadRange);
    }
    let prefix: u8 = n.parse().map_err(|_| DiscoverError::BadRange)?;
    let ip: Ipv4Addr = a.parse().map_err(|_| DiscoverError::BadRange)?;
    if prefix > 32 {
        return Err(DiscoverError::BadRange);
    }
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    Ok(Cidr { net: u32::from(ip) & mask, prefix })
}

/// The hosts of a range, lowest first, without the network and broadcast addresses (a /32 is its one host). Refused when the range is not private
/// from its first to its last address, or holds more than [`MAX_HOSTS`] hosts.
pub fn hosts(c: &Cidr) -> Result<Vec<Ipv4Addr>, DiscoverError> {
    let size: u64 = 1u64 << (32 - c.prefix as u32);
    let last = c.net as u64 + size - 1;
    if !is_private(c.network()) || !is_private(Ipv4Addr::from(last as u32)) {
        return Err(DiscoverError::NotPrivate);
    }
    let (first, count) = if c.prefix >= 31 { (c.net as u64, size) } else { (c.net as u64 + 1, size - 2) };
    if count as usize > MAX_HOSTS {
        return Err(DiscoverError::TooBig);
    }
    Ok((first..first + count).map(|n| Ipv4Addr::from(n as u32)).collect())
}

/// A range of hosts typed or derived as From and To (both included): the owner's way to say "192.168.68.2 to 192.168.68.254".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    from: u32,
    to: u32,
}

impl Span {
    pub fn from(&self) -> Ipv4Addr {
        Ipv4Addr::from(self.from)
    }

    pub fn to(&self) -> Ipv4Addr {
        Ipv4Addr::from(self.to)
    }

    /// The hosts, lowest first, `skip` (the asker's own address) left out. More than [`MAX_HOSTS`] is [`DiscoverError::TooBig`].
    pub fn hosts(&self, skip: Option<Ipv4Addr>) -> Result<Vec<Ipv4Addr>, DiscoverError> {
        if (self.to - self.from) as usize >= MAX_HOSTS {
            return Err(DiscoverError::TooBig);
        }
        Ok((self.from..=self.to).map(Ipv4Addr::from).filter(|h| Some(*h) != skip).collect())
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} to {}", self.from(), self.to())
    }
}

/// The private block (10/8, 172.16/12, 192.168/16) an address is in: 1, 2 or 3.
fn block(n: u32) -> Option<u8> {
    let a = Ipv4Addr::from(n);
    if !is_private(a) {
        return None;
    }
    Some(match a.octets()[0] {
        10 => 1,
        172 => 2,
        _ => 3,
    })
}

/// A From and a To as typed: plain dotted addresses, both in the same private block, From not after To.
pub fn parse_span(from: &str, to: &str) -> Result<Span, DiscoverError> {
    let read = |t: &str| -> Result<u32, DiscoverError> {
        if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return Err(DiscoverError::BadRange);
        }
        t.parse::<Ipv4Addr>().map(u32::from).map_err(|_| DiscoverError::BadRange)
    };
    let (f, t) = (read(from)?, read(to)?);
    match (block(f), block(t)) {
        (Some(a), Some(b)) if a == b => {}
        _ => return Err(DiscoverError::NotPrivate),
    }
    if f > t {
        return Err(DiscoverError::BadRange);
    }
    Ok(Span { from: f, to: t })
}

/// The default range for a phone: the one /24 of its own address on the tunnel or the home Wi-Fi, from .2 to .254 (not the network address, the gateway
/// at .1 or the broadcast address).
pub fn default_span(own: Ipv4Addr) -> Result<Span, DiscoverError> {
    if !is_private(own) {
        return Err(DiscoverError::NotPrivate);
    }
    let net = u32::from(own) & 0xffff_ff00;
    Ok(Span { from: net + 2, to: net + 254 })
}

/// Why a range was offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The /24 of a computer already saved.
    Saved,
    /// A private route the VPN pushed.
    Route,
    /// The phone's own home Wi-Fi /24.
    Wifi,
    /// The VPN tunnel's own /24.
    Tunnel,
}

/// One range to offer, with the words that say where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub span: Span,
    pub why: Why,
    pub words: String,
}

/// What the ranges are worked out from: the addresses of saved computers, the private routes a VPN added (network and prefix), the phone's address on the
/// home Wi-Fi and its address on the VPN tunnel.
pub struct Sources<'a> {
    pub saved: &'a [Ipv4Addr],
    pub routes: &'a [(Ipv4Addr, u8)],
    pub wifi: &'a [Ipv4Addr],
    pub tunnel: &'a [Ipv4Addr],
}

/// The most ranges offered.
pub const MAX_CANDIDATES: usize = 4;

/// The ranges to offer, best first: (1) the /24 of a saved computer, (2) a private route the VPN pushed (a /22 to /30 route gives its first /24), (3) the
/// Wi-Fi's /24, (4) the tunnel's /24. Each /24 is listed once, under its first reason; public addresses and routes that are not private or are wider
/// than a /22 are ignored; at most [`MAX_CANDIDATES`].
pub fn candidates(src: &Sources<'_>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let mut add = |own: Ipv4Addr, why: Why, words: String| {
        if let Ok(span) = default_span(own) {
            if !out.iter().any(|c| c.span == span) && out.len() < MAX_CANDIDATES {
                out.push(Candidate { span, why, words });
            }
        }
    };
    for a in src.saved {
        add(*a, Why::Saved, format!("around your saved computer {a}"));
    }
    for (n, p) in src.routes {
        if (22..=30).contains(p) && is_private(*n) {
            add(*n, Why::Route, format!("the network {n}/{p} that the VPN adds"));
        }
    }
    for a in src.wifi {
        add(*a, Why::Wifi, format!("this phone's Wi-Fi network ({a})"));
    }
    for a in src.tunnel {
        add(*a, Why::Tunnel, format!("the VPN tunnel's own network ({a})"));
    }
    out
}

/// The /24 of each private address given (loopback, link-local, public and doubles are left out), in the order given.
pub fn ranges_of_addresses(addrs: &[Ipv4Addr]) -> Vec<Cidr> {
    let mut out: Vec<Cidr> = Vec::new();
    for a in addrs.iter().filter(|a| is_private(**a)) {
        let c = Cidr { net: u32::from(*a) & 0xffff_ff00, prefix: 24 };
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// What a computer says about itself.
#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    pub product: String,
    pub version: String,
    pub name: String,
    /// SHA-256 of its certificate, 64 lower-case hex digits.
    pub fingerprint: String,
    /// Client connections are on (a phone can be paired).
    pub clients: bool,
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Answer({}, {}, {}, clients {})", self.name, self.version, short_fingerprint(&self.fingerprint), self.clients)
    }
}

/// Make a text safe to show: only printable characters, no markup, blanks folded, at most [`MAX_NAME`] characters.
fn plain(s: &str) -> String {
    let cleaned: String = s.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | '&' | '"' | '\'') { ' ' } else { c }).collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect()
}

/// Read an answer: the five facts, a fingerprint of exactly 64 lower-case hex digits, product `IYAKKI`, a name that is not empty. Unknown fields are
/// ignored.
pub fn parse_answer(body: &[u8]) -> Result<Answer, DiscoverError> {
    if body.is_empty() || body.len() > MAX_ANSWER {
        return Err(DiscoverError::BadAnswer);
    }
    let v: serde_like::Value = serde_like::parse(std::str::from_utf8(body).map_err(|_| DiscoverError::BadAnswer)?).ok_or(DiscoverError::BadAnswer)?;
    let product = v.str("product").ok_or(DiscoverError::BadAnswer)?;
    let fp = v.str("fingerprint").ok_or(DiscoverError::BadAnswer)?;
    let name = plain(&v.str("name").ok_or(DiscoverError::BadAnswer)?);
    if product != "IYAKKI" || name.is_empty() || fp.len() != 64 || !fp.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err(DiscoverError::BadAnswer);
    }
    Ok(Answer { product, version: plain(&v.str("version").unwrap_or_default()), name, fingerprint: fp, clients: v.bool("clients").unwrap_or(false) })
}

/// The first six bytes of a fingerprint as `01:23:45:67:89:ab`, to compare by eye; empty for a text that is not one.
pub fn short_fingerprint(fp: &str) -> String {
    if fp.len() != 64 || !fp.bytes().all(|b| b.is_ascii_hexdigit()) {
        return String::new();
    }
    (0..6).map(|i| fp[i * 2..i * 2 + 2].to_ascii_lowercase()).collect::<Vec<_>>().join(":")
}

/// The one request of a look: a plain GET, nothing that identifies or authenticates the asker.
pub fn request(host_port: &str) -> String {
    format!("GET {PATH} HTTP/1.1\r\nHost: {host_port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n")
}

/// The network of a scan: one look at one host and port, `None` when nothing (or not an IYAKKI computer) answered within `timeout_ms`.
pub trait Network: Sync {
    fn probe(&self, host: Ipv4Addr, port: u16, timeout_ms: u64) -> Option<Answer>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// `host:port`.
    pub addr: String,
    pub answer: Answer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub found: Vec<Found>,
    /// Looks made.
    pub probed: usize,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Look at every host of `ranges` on every port of `ports`, at most [`PARALLEL`] at a time, stopping soon after `cancel` is set. Nothing is sent when a
/// range is refused. `progress` is called after each look (from any worker).
pub fn scan(net: &dyn Network, ranges: &[Cidr], ports: &[u16], cancel: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Result<ScanReport, DiscoverError> {
    if ranges.is_empty() || ports.is_empty() || ports.contains(&0) {
        return Err(DiscoverError::Nothing);
    }
    let mut all: Vec<Ipv4Addr> = Vec::new();
    for r in ranges {
        for h in hosts(r)? {
            if !all.contains(&h) {
                all.push(h);
            }
        }
        if all.len() > MAX_HOSTS {
            return Err(DiscoverError::TooBig);
        }
    }
    scan_hosts(net, &all, ports, cancel, progress)
}

/// Like [`scan`] for a list of hosts already worked out (a [`Span`]'s): every host must be private, there may be at most [`MAX_HOSTS`], and there must
/// be one.
pub fn scan_hosts(net: &dyn Network, all: &[Ipv4Addr], ports: &[u16], cancel: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Result<ScanReport, DiscoverError> {
    if all.is_empty() || ports.is_empty() || ports.contains(&0) {
        return Err(DiscoverError::Nothing);
    }
    if all.iter().any(|h| !is_private(*h)) {
        return Err(DiscoverError::NotPrivate);
    }
    if all.len() > MAX_HOSTS {
        return Err(DiscoverError::TooBig);
    }
    let jobs: Vec<(Ipv4Addr, u16)> = all.iter().flat_map(|h| ports.iter().map(move |p| (*h, *p))).collect();
    let total = jobs.len();
    let next = AtomicUsize::new(0);
    // looks finished; the lock also makes the progress calls come one at a time with rising numbers
    let done = Mutex::new(0usize);
    let found: Mutex<Vec<Found>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..PARALLEL.min(total.max(1)) {
            s.spawn(|| loop {
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some((host, port)) = jobs.get(i).copied() else { return };
                if let Some(answer) = net.probe(host, port, TIMEOUT_MS) {
                    found.lock().unwrap_or_else(|e| e.into_inner()).push(Found { addr: format!("{host}:{port}"), answer });
                }
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                progress(Progress { done: *d, total });
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    found.sort_by_key(|f| {
        let (h, p) = f.addr.rsplit_once(':').unwrap_or((&f.addr, "0"));
        (h.parse::<Ipv4Addr>().map(u32::from).unwrap_or(0), p.parse::<u16>().unwrap_or(0))
    });
    let probed = *done.lock().unwrap_or_else(|e| e.into_inner());
    Ok(ScanReport { found, probed, cancelled: cancel.load(Ordering::SeqCst) && probed < total })
}

/// The plain sentence for the end of a scan.
pub fn result_sentence(r: &ScanReport) -> String {
    let n = r.found.len();
    let found = match n {
        0 => String::new(),
        1 => "Found 1 computer.".to_string(),
        n => format!("Found {n} computers."),
    };
    if r.cancelled {
        return if n == 0 { "Stopped. Nothing found yet.".into() } else { format!("Stopped. {found}") };
    }
    if n == 0 {
        "None found: is the VPN routing your home network? Check the address range, that the computer is on, and that Connect a client is switched on there.".into()
    } else {
        found
    }
}

/// A tiny reader for the flat JSON object of an answer (string and boolean members; nested values are skipped). Kept here so the crate keeps no
/// dependency; it reads only what [`parse_answer`] needs and refuses anything that is not a plain object.
mod serde_like {
    use std::collections::HashMap;

    pub enum Item {
        Str(String),
        Bool(bool),
        Other,
    }

    pub struct Value(HashMap<String, Item>);

    impl Value {
        pub fn str(&self, k: &str) -> Option<String> {
            match self.0.get(k) {
                Some(Item::Str(s)) => Some(s.clone()),
                _ => None,
            }
        }
        pub fn bool(&self, k: &str) -> Option<bool> {
            match self.0.get(k) {
                Some(Item::Bool(b)) => Some(*b),
                _ => None,
            }
        }
    }

    struct P<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
                self.i += 1;
            }
        }
        fn eat(&mut self, c: u8) -> Option<()> {
            self.ws();
            (self.b.get(self.i) == Some(&c)).then(|| self.i += 1)
        }
        fn string(&mut self) -> Option<String> {
            self.eat(b'"')?;
            let mut out: Vec<u8> = Vec::new();
            loop {
                let c = *self.b.get(self.i)?;
                self.i += 1;
                match c {
                    b'"' => return String::from_utf8(out).ok(),
                    b'\\' => {
                        let e = *self.b.get(self.i)?;
                        self.i += 1;
                        match e {
                            b'"' | b'\\' | b'/' => out.push(e),
                            b'n' => out.push(b'\n'),
                            b't' => out.push(b'\t'),
                            b'r' => out.push(b'\r'),
                            b'b' | b'f' => out.push(b' '),
                            b'u' => {
                                let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                                self.i += 4;
                                let ch = char::from_u32(u32::from_str_radix(h, 16).ok()?).unwrap_or(' ');
                                let mut buf = [0u8; 4];
                                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                            _ => return None,
                        }
                    }
                    c if c < 0x20 => return None,
                    c => out.push(c),
                }
            }
        }
        /// Skip one value of any kind (depth bounded).
        fn skip(&mut self, depth: u8) -> Option<()> {
            if depth > 4 {
                return None;
            }
            self.ws();
            match *self.b.get(self.i)? {
                b'"' => self.string().map(|_| ()),
                b'{' | b'[' => {
                    let (open, close) = if self.b[self.i] == b'{' { (b'{', b'}') } else { (b'[', b']') };
                    self.i += 1;
                    self.ws();
                    if self.b.get(self.i) == Some(&close) {
                        self.i += 1;
                        return Some(());
                    }
                    loop {
                        if open == b'{' {
                            self.string()?;
                            self.eat(b':')?;
                        }
                        self.skip(depth + 1)?;
                        self.ws();
                        match *self.b.get(self.i)? {
                            b',' => self.i += 1,
                            c if c == close => {
                                self.i += 1;
                                return Some(());
                            }
                            _ => return None,
                        }
                    }
                }
                _ => {
                    let start = self.i;
                    while self.i < self.b.len() && !matches!(self.b[self.i], b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t') {
                        self.i += 1;
                    }
                    (self.i > start).then_some(())
                }
            }
        }
    }

    pub fn parse(text: &str) -> Option<Value> {
        let mut p = P { b: text.as_bytes(), i: 0 };
        p.eat(b'{')?;
        let mut m = HashMap::new();
        p.ws();
        if p.b.get(p.i) == Some(&b'}') {
            return Some(Value(m));
        }
        loop {
            let k = p.string()?;
            p.eat(b':')?;
            p.ws();
            let item = match p.b.get(p.i)? {
                b'"' => Item::Str(p.string()?),
                b't' if p.b[p.i..].starts_with(b"true") => {
                    p.i += 4;
                    Item::Bool(true)
                }
                b'f' if p.b[p.i..].starts_with(b"false") => {
                    p.i += 5;
                    Item::Bool(false)
                }
                _ => {
                    p.skip(0)?;
                    Item::Other
                }
            };
            m.insert(k, item);
            p.ws();
            match *p.b.get(p.i)? {
                b',' => p.i += 1,
                b'}' => {
                    p.i += 1;
                    p.ws();
                    return (p.i == p.b.len()).then_some(Value(m));
                }
                _ => return None,
            }
        }
    }
}
