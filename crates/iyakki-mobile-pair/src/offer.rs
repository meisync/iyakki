//! The pairing offer: what an instance shows as a QR code so a phone can find it, know it, and enrol once.
//!
//! An offer says where the instance answers (directly, and inside the home network for the VPN), the SHA-256 fingerprint of its
//! certificate, a one-time token and when it runs out, and it is signed with the instance's Ed25519 key. The phone checks the signature,
//! the time, and (for an instance it paired before) that the key is the same one.
//!
//! What the signature is for, and what it is not: the first time, the phone has nothing to check the key against; what it trusts is
//! that the person pointed the camera at the instance's own screen. From then on the key is remembered, so a later offer "from" that
//! instance with another key is refused ([`OfferError::KeyChanged`]), and an offer that was passed on as text cannot be altered on the
//! way (the addresses and the fingerprint are inside the signature).
//!
//! Two written forms of the same signed bytes: the bytes themselves in a QR code (at most [`SCANNER_MAX`] bytes when the in-house
//! reader must read it, see [`fits_scanner`]), and a link `https://HOST/connect/m#BASE64URL` for a phone's own camera app. In the link
//! the offer is in the fragment, so it never reaches a server log, and `HOST` is outside the signature and is not believed: the phone
//! connects only to the signed addresses.
//!
//! Layout (big-endian): `IYMP`, version (1), issued (4, seconds), lifetime (2, seconds), token (32), certificate fingerprint (32),
//! name (1 + up to 24 bytes), address count (1), the addresses, the signer's public key (32), the signature (64) over
//! `"IYAKKI mobile pairing offer v1\0"` followed by everything before the signature. An address: one byte (bit 0: through the VPN,
//! bit 1: a name, not an IPv4 address), then 4 address bytes or (1 + up to 48 bytes of name), then the port (2).

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use iyakki_mobile_proto::bytes::{b64url, b64url_decode, hex};
use iyakki_mobile_proto::route::{Instance, Via};
use sha2::{Digest, Sha256};

/// The longest an offer may live, in seconds (the client link's own limit, `clientlink::TOKEN_MAX_TTL_SECS`).
pub const TTL_MAX: u16 = 900;
/// How far the instance's clock may be ahead of the phone's before an offer counts as "not valid yet".
pub const SKEW_SECS: u64 = 120;
/// The longest instance name, in bytes.
pub const NAME_MAX: usize = 24;
/// The longest host name of an address, in bytes.
pub const HOST_MAX: usize = 48;
/// The most addresses in an offer.
pub const ADDRS_MAX: usize = 4;
/// The most bytes the in-house QR reader takes (version 10, level L).
pub const SCANNER_MAX: usize = 271;
/// The path of the link form.
pub const LINK_PATH: &str = "/connect/m";

const MAGIC: [u8; 4] = *b"IYMP";
const VERSION: u8 = 1;
const DOMAIN: &[u8] = b"IYAKKI mobile pairing offer v1\0";
const FIXED: usize = 4 + 1 + 4 + 2 + 32 + 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Host {
    V4([u8; 4]),
    Name(String),
}

/// One place the instance answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addr {
    pub via: Via,
    pub host: Host,
    pub port: u16,
}

fn host_name_ok(h: &str) -> bool {
    !h.is_empty() && h.len() <= HOST_MAX && !h.starts_with(['.', '-']) && !h.ends_with('-') && h.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-') && !h.contains("..") && h.bytes().any(|c| c.is_ascii_alphabetic())
}

impl Addr {
    /// `host:port` as text, for a connection and for the screen.
    pub fn text(&self) -> String {
        match &self.host {
            Host::V4(a) => format!("{}.{}.{}.{}:{}", a[0], a[1], a[2], a[3], self.port),
            Host::Name(n) => format!("{n}:{}", self.port),
        }
    }

    /// An address from `host:port`. IPv4 or a plain host name (letters, digits, dots, hyphens); the port is needed and not 0. IPv6 is
    /// not carried yet.
    pub fn parse(via: Via, text: &str) -> Result<Addr, OfferError> {
        let (host, port) = text.rsplit_once(':').ok_or(OfferError::BadAddress)?;
        let port: u16 = port.parse().ok().filter(|p| *p != 0 && !port.starts_with('+')).ok_or(OfferError::BadAddress)?;
        let quads: Vec<&str> = host.split('.').collect();
        if quads.len() == 4 && quads.iter().all(|q| !q.is_empty() && q.len() <= 3 && q.bytes().all(|c| c.is_ascii_digit())) {
            let mut a = [0u8; 4];
            for (slot, q) in a.iter_mut().zip(&quads) {
                *slot = q.parse().map_err(|_| OfferError::BadAddress)?;
            }
            return Ok(Addr { via, host: Host::V4(a), port });
        }
        if !host_name_ok(host) {
            return Err(OfferError::BadAddress);
        }
        Ok(Addr { via, host: Host::Name(host.to_ascii_lowercase()), port })
    }
}

/// What an instance offers. `token` is a secret until it is used: `Debug` never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct Offer {
    /// When it was made, seconds since 1970.
    pub issued: u32,
    /// How long it lives, seconds (1 to [`TTL_MAX`]).
    pub ttl: u16,
    /// The one-time token the phone enrols with.
    pub token: [u8; 32],
    /// SHA-256 of the instance's certificate.
    pub pin: [u8; 32],
    /// The instance's name as the person knows it.
    pub name: String,
    pub addrs: Vec<Addr>,
}

impl std::fmt::Debug for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Offer({:?}, issued {}, ttl {}, pin {}.., {} address(es), token hidden)", self.name, self.issued, self.ttl, hex(&self.pin[..4]), self.addrs.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfferError {
    /// Not an offer at all (another QR code or link).
    NotAnOffer,
    BadVersion(u8),
    /// Cut short, bytes left over, or a field that does not fit its place.
    Malformed,
    TtlOutOfRange,
    BadName,
    /// No address, or more than [`ADDRS_MAX`].
    AddressCount,
    BadAddress,
    BadKey,
    BadSignature,
    /// It ran out.
    Expired,
    /// It was made in the future by more than [`SKEW_SECS`]: one of the two clocks is wrong.
    NotYetValid,
    /// This instance was paired before with another key.
    KeyChanged,
}

impl OfferError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            OfferError::NotAnOffer => "This QR code is not an IYAKKI pairing code.".into(),
            OfferError::BadVersion(v) => format!("This pairing code is of a newer kind (version {v}). Update the app."),
            OfferError::Expired => "This pairing code has run out. Make a new one on the computer.".into(),
            OfferError::NotYetValid => "This pairing code is dated in the future. Check the date and time on the phone and on the computer.".into(),
            OfferError::KeyChanged => "This computer was paired before with a different key. Nothing was changed. If it was set up again, remove it on the phone first, then pair again.".into(),
            OfferError::BadSignature | OfferError::BadKey => "This pairing code is damaged or was altered. Nothing was changed.".into(),
            _ => "This pairing code could not be read. Make a new one on the computer.".into(),
        }
    }
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_MAX && !name.chars().any(|c| c.is_control())
}

fn body(offer: &Offer, public: &[u8; 32]) -> Result<Vec<u8>, OfferError> {
    if offer.ttl == 0 || offer.ttl > TTL_MAX {
        return Err(OfferError::TtlOutOfRange);
    }
    if !name_ok(&offer.name) {
        return Err(OfferError::BadName);
    }
    if offer.addrs.is_empty() || offer.addrs.len() > ADDRS_MAX {
        return Err(OfferError::AddressCount);
    }
    let mut out = Vec::with_capacity(FIXED + 160);
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&offer.issued.to_be_bytes());
    out.extend_from_slice(&offer.ttl.to_be_bytes());
    out.extend_from_slice(&offer.token);
    out.extend_from_slice(&offer.pin);
    out.push(offer.name.len() as u8);
    out.extend_from_slice(offer.name.as_bytes());
    out.push(offer.addrs.len() as u8);
    for a in &offer.addrs {
        let via = (a.via == Via::Vpn) as u8;
        match &a.host {
            Host::V4(ip) => {
                out.push(via);
                out.extend_from_slice(ip);
            }
            Host::Name(n) => {
                if !host_name_ok(n) {
                    return Err(OfferError::BadAddress);
                }
                out.push(via | 2);
                out.push(n.len() as u8);
                out.extend_from_slice(n.as_bytes());
            }
        }
        if a.port == 0 {
            return Err(OfferError::BadAddress);
        }
        out.extend_from_slice(&a.port.to_be_bytes());
    }
    out.extend_from_slice(public);
    Ok(out)
}

fn signed_text(body: &[u8]) -> Vec<u8> {
    [DOMAIN, body].concat()
}

/// The public key of an instance's signing seed.
pub fn public_of(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

/// The signed bytes of an offer. `seed` is the instance's Ed25519 seed (the caller keeps it; nothing is stored here).
pub fn sign(offer: &Offer, seed: &[u8; 32]) -> Result<Vec<u8>, OfferError> {
    let key = SigningKey::from_bytes(seed);
    let mut out = body(offer, &key.verifying_key().to_bytes())?;
    let sig = key.sign(&signed_text(&out)).to_bytes();
    out.extend_from_slice(&sig);
    Ok(out)
}

/// Whether the in-house QR reader can read these bytes as one symbol.
pub fn fits_scanner(signed: &[u8]) -> bool {
    signed.len() <= SCANNER_MAX
}

/// The link form of signed bytes. `host` (`name:port`) is where a phone's browser is sent; it is not signed and not believed.
pub fn to_link(signed: &[u8], host: &str) -> String {
    format!("https://{host}{LINK_PATH}#{}", b64url(signed))
}

/// An offer whose form and signature were checked. The time and the key history are checked by [`Checked::accept`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub offer: Offer,
    /// The instance's public key (the one that signed).
    pub signer: [u8; 32],
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], OfferError> {
        if self.0.len() < n {
            return Err(OfferError::Malformed);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, OfferError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, OfferError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn arr32(&mut self) -> Result<[u8; 32], OfferError> {
        self.take(32)?.try_into().map_err(|_| OfferError::Malformed)
    }
}

/// Read signed bytes: the form and every limit first, then the signature. Nothing of an offer that fails is handed out.
pub fn parse(signed: &[u8]) -> Result<Checked, OfferError> {
    if signed.len() < 4 || signed[..4] != MAGIC {
        return Err(OfferError::NotAnOffer);
    }
    let mut r = Reader(&signed[4..]);
    let version = r.u8()?;
    if version != VERSION {
        return Err(OfferError::BadVersion(version));
    }
    let b = r.take(4)?;
    let issued = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let ttl = r.u16()?;
    if ttl == 0 || ttl > TTL_MAX {
        return Err(OfferError::TtlOutOfRange);
    }
    let token = r.arr32()?;
    let pin = r.arr32()?;
    let n = r.u8()? as usize;
    let name = std::str::from_utf8(r.take(n)?).map_err(|_| OfferError::BadName)?.to_string();
    if !name_ok(&name) {
        return Err(OfferError::BadName);
    }
    let count = r.u8()? as usize;
    if count == 0 || count > ADDRS_MAX {
        return Err(OfferError::AddressCount);
    }
    let mut addrs = Vec::with_capacity(count);
    for _ in 0..count {
        let tag = r.u8()?;
        if tag > 3 {
            return Err(OfferError::BadAddress);
        }
        let via = if tag & 1 == 1 { Via::Vpn } else { Via::Direct };
        let host = if tag & 2 == 0 {
            let b = r.take(4)?;
            Host::V4([b[0], b[1], b[2], b[3]])
        } else {
            let n = r.u8()? as usize;
            let h = std::str::from_utf8(r.take(n)?).map_err(|_| OfferError::BadAddress)?;
            // exactly the form `Addr::parse` makes, so one offer has one byte string
            if !host_name_ok(h) || h != h.to_ascii_lowercase() {
                return Err(OfferError::BadAddress);
            }
            Host::Name(h.to_string())
        };
        let port = r.u16()?;
        if port == 0 {
            return Err(OfferError::BadAddress);
        }
        addrs.push(Addr { via, host, port });
    }
    let signer = r.arr32()?;
    let sig: [u8; 64] = r.take(64)?.try_into().map_err(|_| OfferError::Malformed)?;
    if !r.0.is_empty() {
        return Err(OfferError::Malformed);
    }
    let key = VerifyingKey::from_bytes(&signer).map_err(|_| OfferError::BadKey)?;
    key.verify_strict(&signed_text(&signed[..signed.len() - 64]), &Signature::from_bytes(&sig)).map_err(|_| OfferError::BadSignature)?;
    Ok(Checked { offer: Offer { issued, ttl, token, pin, name, addrs }, signer })
}

/// Read what a camera gave: the signed bytes themselves, or the link form (the part after `#` of a link whose path is [`LINK_PATH`]).
pub fn from_scan(scanned: &[u8]) -> Result<Checked, OfferError> {
    if scanned.starts_with(&MAGIC) {
        return parse(scanned);
    }
    let text = std::str::from_utf8(scanned).map_err(|_| OfferError::NotAnOffer)?.trim();
    let (before, fragment) = text.split_once('#').ok_or(OfferError::NotAnOffer)?;
    let rest = before.strip_prefix("https://").ok_or(OfferError::NotAnOffer)?;
    let path = rest.find('/').map_or("", |i| &rest[i..]);
    if path != LINK_PATH {
        return Err(OfferError::NotAnOffer);
    }
    parse(&b64url_decode(fragment).ok_or(OfferError::NotAnOffer)?)
}

impl Checked {
    /// The short id of the instance: the first 8 bytes of the SHA-256 of its public key.
    pub fn instance_id(&self) -> [u8; 8] {
        let d = Sha256::digest(self.signer);
        let mut id = [0u8; 8];
        id.copy_from_slice(&d[..8]);
        id
    }

    /// The checks that need the phone's state: the time (`now`, seconds since 1970) and, when this instance was paired before, the key
    /// it had then (`known`).
    pub fn accept(&self, now: u64, known: Option<&[u8; 32]>) -> Result<(), OfferError> {
        if known.is_some_and(|k| *k != self.signer) {
            return Err(OfferError::KeyChanged);
        }
        let issued = self.offer.issued as u64;
        if issued > now + SKEW_SECS {
            return Err(OfferError::NotYetValid);
        }
        if now >= issued + self.offer.ttl as u64 {
            return Err(OfferError::Expired);
        }
        Ok(())
    }

    /// Seconds until it runs out (0 when it has).
    pub fn seconds_left(&self, now: u64) -> u64 {
        (self.offer.issued as u64 + self.offer.ttl as u64).saturating_sub(now)
    }

    /// The token as the instance's client link expects it (lower-case hex).
    pub fn token_hex(&self) -> String {
        hex(&self.offer.token)
    }

    /// The instance's existing one-time client link for an address of this offer (`https://ADDR/connect?pin=HEX#TOKEN`, as
    /// `clientlink::link_url_pinned` writes it). `addr` must be one of the signed addresses, else `None`.
    pub fn connect_link(&self, addr: &str) -> Option<String> {
        self.offer.addrs.iter().any(|a| a.text() == addr).then(|| format!("https://{addr}/connect?pin={}#{}", hex(&self.offer.pin), self.token_hex()))
    }

    /// What the phone remembers of the instance for choosing the way to it later.
    pub fn to_instance(&self) -> Instance {
        let of = |via: Via| self.offer.addrs.iter().filter(|a| a.via == via).map(Addr::text).collect();
        Instance { id: self.instance_id(), name: self.offer.name.clone(), pin: self.offer.pin, direct: of(Via::Direct), vpn: of(Via::Vpn) }
    }
}
