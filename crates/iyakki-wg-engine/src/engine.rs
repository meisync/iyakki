//! The engine for one peer: handshake (initiator and responder), cookies, transport with a replay window, and the timers of the whitepaper.
use crate::crypto::*;
use crate::{Clock, Rng, Sink};

const CONSTRUCTION: &[u8] = b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s";
const IDENTIFIER: &[u8] = b"WireGuard v1 zx2c4 Jason@zx2c4.com";
const LABEL_MAC1: &[u8] = b"mac1----";
const LABEL_COOKIE: &[u8] = b"cookie--";

const REKEY_AFTER_MESSAGES: u64 = 1 << 60;
const REJECT_AFTER_MESSAGES: u64 = u64::MAX - (1 << 13);
const REKEY_AFTER_MS: u64 = 120_000;
const REJECT_AFTER_MS: u64 = 180_000;
const REKEY_ATTEMPT_MS: u64 = 90_000;
const REKEY_TIMEOUT_MS: u64 = 5_000;
const KEEPALIVE_TIMEOUT_MS: u64 = 10_000;
const COOKIE_LIFE_MS: u64 = 120_000;
const WINDOW: u64 = 2048;
const QUEUE_MAX: usize = 16;

const INIT_LEN: usize = 148;
const RESP_LEN: usize = 92;
const COOKIE_LEN: usize = 64;
const TRANSPORT_MIN: usize = 32;

/// A secret key; its `Debug` prints nothing of it.
#[derive(Clone)]
pub struct Key(pub [u8; 32]);
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(hidden)")
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub private_key: Key,
    pub peer_public: [u8; 32],
    pub preshared: Option<Key>,
    /// Seconds between keepalives when nothing else is sent (0: off).
    pub keepalive_secs: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No session and no handshake going on.
    Idle,
    /// A handshake was sent and no answer yet.
    Handshaking,
    /// A session can carry packets.
    Established,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Monotonic millisecond time of the last completed handshake.
    pub last_handshake_ms: Option<u64>,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
}

struct Window {
    last: u64,
    seen: bool,
    bits: [u64; (WINDOW / 64) as usize],
}
impl Window {
    fn new() -> Window {
        Window { last: 0, seen: false, bits: [0; (WINDOW / 64) as usize] }
    }
    fn bit(c: u64) -> (usize, u64) {
        (((c % WINDOW) / 64) as usize, 1u64 << (c % 64))
    }
    /// True and marked when the counter is new and not too old.
    fn accept(&mut self, c: u64) -> bool {
        if !self.seen {
            self.seen = true;
            self.last = c;
            let (i, m) = Window::bit(c);
            self.bits[i] |= m;
            return true;
        }
        if c > self.last {
            let d = c - self.last;
            if d >= WINDOW {
                self.bits = [0; (WINDOW / 64) as usize];
            } else {
                for n in self.last + 1..=c {
                    let (i, m) = Window::bit(n);
                    self.bits[i] &= !m;
                }
            }
            self.last = c;
            let (i, m) = Window::bit(c);
            self.bits[i] |= m;
            return true;
        }
        if self.last - c >= WINDOW {
            return false;
        }
        let (i, m) = Window::bit(c);
        if self.bits[i] & m != 0 {
            return false;
        }
        self.bits[i] |= m;
        true
    }
}

struct Keypair {
    send: [u8; 32],
    recv: [u8; 32],
    local: u32,
    remote: u32,
    counter: u64,
    window: Window,
    born_ms: u64,
    initiator: bool,
}

struct Handshake {
    eph: [u8; 32],
    chain: [u8; 32],
    hash: [u8; 32],
    index: u32,
    first_ms: u64,
    last_ms: u64,
    message: Vec<u8>,
}

pub struct Engine {
    cfg: Config,
    public: [u8; 32],
    clock: Box<dyn Clock>,
    rng: Box<dyn Rng>,
    mac1_key: [u8; 32],
    peer_mac1_key: [u8; 32],
    cookie_key: [u8; 32],
    peer_cookie_key: [u8; 32],
    current: Option<Keypair>,
    previous: Option<Keypair>,
    next: Option<Keypair>,
    hs: Option<Handshake>,
    queue: Vec<Vec<u8>>,
    last_mac1_sent: Option<[u8; 16]>,
    cookie: Option<([u8; 16], u64)>,
    last_timestamp: [u8; 12],
    secret: Option<([u8; 32], u64)>,
    under_load: bool,
    last_handshake_ms: Option<u64>,
    last_sent_ms: u64,
    keepalive_due_ms: Option<u64>,
    last_attempt_ms: Option<u64>,
    tx: u64,
    rx: u64,
}

fn rd32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

impl Engine {
    pub fn new(cfg: Config, clock: Box<dyn Clock>, rng: Box<dyn Rng>) -> Engine {
        let public = public_of(&cfg.private_key.0);
        Engine {
            mac1_key: hash(&[LABEL_MAC1, &public]),
            peer_mac1_key: hash(&[LABEL_MAC1, &cfg.peer_public]),
            cookie_key: hash(&[LABEL_COOKIE, &public]),
            peer_cookie_key: hash(&[LABEL_COOKIE, &cfg.peer_public]),
            public,
            cfg,
            clock,
            rng,
            current: None,
            previous: None,
            next: None,
            hs: None,
            queue: Vec::new(),
            last_mac1_sent: None,
            cookie: None,
            last_timestamp: [0; 12],
            secret: None,
            under_load: false,
            last_handshake_ms: None,
            last_sent_ms: 0,
            keepalive_due_ms: None,
            last_attempt_ms: None,
            tx: 0,
            rx: 0,
        }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    fn usable(&self, kp: &Keypair, now: u64) -> bool {
        now.saturating_sub(kp.born_ms) < REJECT_AFTER_MS && kp.counter < REJECT_AFTER_MESSAGES
    }

    pub fn state(&self) -> State {
        let now = self.clock.mono_ms();
        if self.current.as_ref().is_some_and(|k| self.usable(k, now)) {
            State::Established
        } else if self.hs.is_some() {
            State::Handshaking
        } else {
            State::Idle
        }
    }

    pub fn stats(&self) -> Stats {
        Stats { last_handshake_ms: self.last_handshake_ms, tx_bytes: self.tx, rx_bytes: self.rx }
    }

    /// The server side may ask a sender to prove its address with a cookie while it is busy.
    pub fn set_under_load(&mut self, on: bool) {
        self.under_load = on;
    }

    fn random<const N: usize>(&mut self) -> [u8; N] {
        let mut b = [0u8; N];
        self.rng.fill(&mut b);
        b
    }

    fn psk(&self) -> [u8; 32] {
        self.cfg.preshared.as_ref().map(|k| k.0).unwrap_or([0; 32])
    }

    // ---- handshake, initiator ----

    fn start_handshake(&mut self, sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        let eph: [u8; 32] = self.random();
        let index = u32::from_le_bytes(self.random::<4>());
        let e_pub = public_of(&eph);
        let mut c = hash(&[CONSTRUCTION]);
        let mut h = hash(&[&c, IDENTIFIER]);
        h = hash(&[&h, &self.cfg.peer_public]);
        c = kdf1(&c, &e_pub);
        h = hash(&[&h, &e_pub]);
        let shared = dh(&eph, &self.cfg.peer_public);
        let (c2, k) = kdf2(&c, &shared);
        c = c2;
        let enc_static = aead_seal(&k, 0, &self.public, &h);
        h = hash(&[&h, &enc_static]);
        let shared = dh(&self.cfg.private_key.0, &self.cfg.peer_public);
        let (c2, k) = kdf2(&c, &shared);
        c = c2;
        let (secs, nanos) = self.clock.unix();
        let mut ts = [0u8; 12];
        ts[..8].copy_from_slice(&(0x400000000000000au64 + secs).to_be_bytes());
        ts[8..].copy_from_slice(&nanos.to_be_bytes());
        let enc_ts = aead_seal(&k, 0, &ts, &h);
        h = hash(&[&h, &enc_ts]);
        let mut m = Vec::with_capacity(INIT_LEN);
        m.extend_from_slice(&1u32.to_le_bytes());
        m.extend_from_slice(&index.to_le_bytes());
        m.extend_from_slice(&e_pub);
        m.extend_from_slice(&enc_static);
        m.extend_from_slice(&enc_ts);
        let mac1 = mac16(&self.peer_mac1_key, &[&m]);
        m.extend_from_slice(&mac1);
        self.last_mac1_sent = Some(mac1);
        self.add_mac2(&mut m, now);
        let first = self.hs.as_ref().map(|x| x.first_ms).unwrap_or(now);
        self.hs = Some(Handshake { eph, chain: c, hash: h, index, first_ms: first, last_ms: now, message: m.clone() });
        self.last_attempt_ms = Some(now);
        self.last_sent_ms = now;
        sink.network(&m);
    }

    /// Fills in (or refreshes) the second mac of a message that ends with mac1 and mac2.
    fn add_mac2(&self, m: &mut Vec<u8>, now: u64) {
        let body = m.len().min(132);
        m.truncate(body);
        let mac2 = match self.cookie {
            Some((c, at)) if now.saturating_sub(at) < COOKIE_LIFE_MS => mac16(&c, &[&m[..body]]),
            _ => [0; 16],
        };
        m.extend_from_slice(&mac2);
    }

    fn handle_response(&mut self, d: &[u8], sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        if d.len() != RESP_LEN || mac16(&self.mac1_key, &[&d[..60]]) != d[60..76] {
            return;
        }
        let Some(hs) = self.hs.as_ref() else { return };
        if rd32(&d[8..]) != hs.index {
            return;
        }
        let remote = rd32(&d[4..]);
        let e_r: [u8; 32] = d[12..44].try_into().unwrap();
        let mut c = kdf1(&hs.chain, &e_r);
        let mut h = hash(&[&hs.hash, &e_r]);
        let s1 = dh(&hs.eph, &e_r);
        let s2 = dh(&self.cfg.private_key.0, &e_r);
        if s1 == [0; 32] || s2 == [0; 32] {
            return;
        }
        c = kdf1(&c, &s1);
        c = kdf1(&c, &s2);
        let (c3, tau, k) = kdf3(&c, &self.psk());
        h = hash(&[&h, &tau]);
        if aead_open(&k, 0, &d[44..60], &h) != Some(Vec::new()) {
            return;
        }
        let (t_send, t_recv) = kdf2(&c3, &[]);
        let local = hs.index;
        self.hs = None;
        self.last_mac1_sent = None;
        let kp = Keypair { send: t_send, recv: t_recv, local, remote, counter: 0, window: Window::new(), born_ms: now, initiator: true };
        self.previous = self.current.take();
        self.current = Some(kp);
        self.next = None;
        self.last_handshake_ms = Some(now);
        let queued = std::mem::take(&mut self.queue);
        if queued.is_empty() {
            self.send_transport(&[], sink);
        }
        for p in queued {
            self.send_transport(&p, sink);
        }
    }

    fn handle_cookie_reply(&mut self, d: &[u8], sink: &mut dyn Sink) {
        let (Some(mac1), Some(hs)) = (self.last_mac1_sent, self.hs.as_ref()) else { return };
        if d.len() != COOKIE_LEN || rd32(&d[4..]) != hs.index {
            return;
        }
        let nonce: [u8; 24] = d[8..32].try_into().unwrap();
        let Some(c) = xaead_open(&self.peer_cookie_key, &nonce, &d[32..64], &mac1) else { return };
        let Ok(c) = <[u8; 16]>::try_from(c.as_slice()) else { return };
        let now = self.clock.mono_ms();
        self.cookie = Some((c, now));
        let mut m = self.hs.as_ref().map(|x| x.message.clone()).unwrap_or_default();
        self.add_mac2(&mut m, now);
        if let Some(h) = self.hs.as_mut() {
            h.message = m.clone();
        }
        self.last_sent_ms = now;
        sink.network(&m);
    }

    // ---- handshake, responder ----

    fn cookie_for(&mut self, from: &[u8], now: u64) -> [u8; 16] {
        let fresh = matches!(self.secret, Some((_, at)) if now.saturating_sub(at) < COOKIE_LIFE_MS);
        if !fresh {
            let s: [u8; 32] = self.random();
            self.secret = Some((s, now));
        }
        let (s, _) = self.secret.unwrap();
        mac16(&s, &[from])
    }

    fn handle_initiation(&mut self, from: &[u8], d: &[u8], sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        if d.len() != INIT_LEN || mac16(&self.mac1_key, &[&d[..116]]) != d[116..132] {
            return;
        }
        if self.under_load {
            let cookie = self.cookie_for(from, now);
            if mac16(&cookie, &[&d[..132]]) != d[132..148] {
                let nonce: [u8; 24] = self.random();
                let sealed = xaead_seal(&self.cookie_key, &nonce, &cookie, &d[116..132]);
                let mut m = Vec::with_capacity(COOKIE_LEN);
                m.extend_from_slice(&3u32.to_le_bytes());
                m.extend_from_slice(&d[4..8]);
                m.extend_from_slice(&nonce);
                m.extend_from_slice(&sealed);
                sink.network(&m);
                return;
            }
        }
        let remote = rd32(&d[4..]);
        let e_i: [u8; 32] = d[8..40].try_into().unwrap();
        let mut c = hash(&[CONSTRUCTION]);
        let mut h = hash(&[&c, IDENTIFIER]);
        h = hash(&[&h, &self.public]);
        c = kdf1(&c, &e_i);
        h = hash(&[&h, &e_i]);
        let s = dh(&self.cfg.private_key.0, &e_i);
        if s == [0; 32] {
            return;
        }
        let (c2, k) = kdf2(&c, &s);
        c = c2;
        let Some(their) = aead_open(&k, 0, &d[40..88], &h) else { return };
        if their != self.cfg.peer_public {
            return;
        }
        h = hash(&[&h, &d[40..88]]);
        let s = dh(&self.cfg.private_key.0, &self.cfg.peer_public);
        let (c2, k) = kdf2(&c, &s);
        c = c2;
        let Some(ts) = aead_open(&k, 0, &d[88..116], &h) else { return };
        if ts.as_slice() <= &self.last_timestamp[..] {
            return;
        }
        self.last_timestamp.copy_from_slice(&ts);
        h = hash(&[&h, &d[88..116]]);
        // the response
        let eph: [u8; 32] = self.random();
        let index = u32::from_le_bytes(self.random::<4>());
        let e_r = public_of(&eph);
        c = kdf1(&c, &e_r);
        h = hash(&[&h, &e_r]);
        let s1 = dh(&eph, &e_i);
        let s2 = dh(&eph, &self.cfg.peer_public);
        c = kdf1(&c, &s1);
        c = kdf1(&c, &s2);
        let (c3, tau, k) = kdf3(&c, &self.psk());
        h = hash(&[&h, &tau]);
        let empty = aead_seal(&k, 0, &[], &h);
        let mut m = Vec::with_capacity(RESP_LEN);
        m.extend_from_slice(&2u32.to_le_bytes());
        m.extend_from_slice(&index.to_le_bytes());
        m.extend_from_slice(&remote.to_le_bytes());
        m.extend_from_slice(&e_r);
        m.extend_from_slice(&empty);
        let mac1 = mac16(&self.peer_mac1_key, &[&m]);
        m.extend_from_slice(&mac1);
        m.extend_from_slice(&[0; 16]);
        let (t_i_send, t_i_recv) = kdf2(&c3, &[]);
        self.next = Some(Keypair { send: t_i_recv, recv: t_i_send, local: index, remote, counter: 0, window: Window::new(), born_ms: now, initiator: false });
        self.last_handshake_ms = Some(now);
        self.last_sent_ms = now;
        sink.network(&m);
    }

    // ---- transport ----

    fn send_transport(&mut self, packet: &[u8], sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        let Some(kp) = self.current.as_mut() else { return };
        let counter = kp.counter;
        kp.counter += 1;
        let mut padded = packet.to_vec();
        if !packet.is_empty() {
            padded.resize(packet.len().div_ceil(16) * 16, 0);
        }
        let sealed = aead_seal(&kp.send, counter, &padded, &[]);
        let mut m = Vec::with_capacity(16 + sealed.len());
        m.extend_from_slice(&4u32.to_le_bytes());
        m.extend_from_slice(&kp.remote.to_le_bytes());
        m.extend_from_slice(&counter.to_le_bytes());
        m.extend_from_slice(&sealed);
        self.tx += m.len() as u64;
        self.last_sent_ms = now;
        self.keepalive_due_ms = None;
        sink.network(&m);
    }

    fn handle_transport(&mut self, d: &[u8], sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        if d.len() < TRANSPORT_MIN {
            return;
        }
        let receiver = rd32(&d[4..]);
        let counter = u64::from_le_bytes(d[8..16].try_into().unwrap());
        let slot = if self.current.as_ref().is_some_and(|k| k.local == receiver) {
            0
        } else if self.previous.as_ref().is_some_and(|k| k.local == receiver) {
            1
        } else if self.next.as_ref().is_some_and(|k| k.local == receiver) {
            2
        } else {
            return;
        };
        let kp = match slot {
            0 => self.current.as_mut(),
            1 => self.previous.as_mut(),
            _ => self.next.as_mut(),
        }
        .unwrap();
        if now.saturating_sub(kp.born_ms) >= REJECT_AFTER_MS || counter >= REJECT_AFTER_MESSAGES {
            return;
        }
        let Some(plain) = aead_open(&kp.recv, counter, &d[16..], &[]) else { return };
        if !kp.window.accept(counter) {
            return;
        }
        if slot == 2 {
            self.previous = self.current.take();
            self.current = self.next.take();
        }
        self.rx += d.len() as u64;
        if plain.is_empty() {
            return;
        }
        if self.keepalive_due_ms.is_none() {
            self.keepalive_due_ms = Some(now + KEEPALIVE_TIMEOUT_MS);
        }
        if let Some(n) = ip_len(&plain) {
            sink.tun(&plain[..n]);
        }
    }

    /// An IP packet from the phone's interface, to go to the peer.
    pub fn send(&mut self, packet: &[u8], sink: &mut dyn Sink) {
        if packet.is_empty() {
            return;
        }
        let now = self.clock.mono_ms();
        let usable = self.current.as_ref().is_some_and(|k| self.usable(k, now));
        if usable {
            let rekey = self.current.as_ref().is_some_and(|k| k.initiator && (now - k.born_ms >= REKEY_AFTER_MS || k.counter >= REKEY_AFTER_MESSAGES));
            self.send_transport(packet, sink);
            if rekey && self.hs.is_none() && self.attempt_allowed(now) {
                self.start_handshake(sink);
            }
            return;
        }
        if self.queue.len() >= QUEUE_MAX {
            self.queue.remove(0);
        }
        self.queue.push(packet.to_vec());
        if self.hs.is_none() && self.attempt_allowed(now) {
            self.start_handshake(sink);
        }
    }

    fn attempt_allowed(&self, now: u64) -> bool {
        self.last_attempt_ms.is_none_or(|t| now.saturating_sub(t) >= REKEY_TIMEOUT_MS)
    }

    /// A datagram from the network; `from` names where it came from (any bytes that are the same for the same address and port).
    pub fn receive(&mut self, from: &[u8], datagram: &[u8], sink: &mut dyn Sink) {
        if datagram.len() < 4 || datagram[1..4] != [0, 0, 0] {
            return;
        }
        match datagram[0] {
            1 => self.handle_initiation(from, datagram, sink),
            2 => self.handle_response(datagram, sink),
            3 => self.handle_cookie_reply(datagram, sink),
            4 => self.handle_transport(datagram, sink),
            _ => {}
        }
    }

    /// Call about every 250 ms and after a long sleep: retries, rekeys, keepalives, expiry.
    pub fn tick(&mut self, sink: &mut dyn Sink) {
        let now = self.clock.mono_ms();
        if let Some(hs) = self.hs.as_ref() {
            if now.saturating_sub(hs.first_ms) >= REKEY_ATTEMPT_MS {
                self.hs = None;
                self.queue.clear();
                self.last_mac1_sent = None;
            } else if now.saturating_sub(hs.last_ms) >= REKEY_TIMEOUT_MS {
                self.start_handshake(sink);
            }
            return;
        }
        let established = self.current.as_ref().is_some_and(|k| self.usable(k, now));
        if !established {
            if self.cfg.keepalive_secs > 0 && self.attempt_allowed(now) {
                self.start_handshake(sink);
            }
            return;
        }
        if self.keepalive_due_ms.is_some_and(|t| now >= t) {
            self.send_transport(&[], sink);
        } else if self.cfg.keepalive_secs > 0 && now.saturating_sub(self.last_sent_ms) >= self.cfg.keepalive_secs as u64 * 1000 {
            self.send_transport(&[], sink);
        }
        let rekey = self.current.as_ref().is_some_and(|k| k.initiator && now - k.born_ms >= REKEY_AFTER_MS);
        if rekey && self.attempt_allowed(now) {
            self.start_handshake(sink);
        }
    }
}

/// The length an IP header gives its packet (IPv4 total length, IPv6 payload length plus 40), if it fits in what was decrypted.
fn ip_len(p: &[u8]) -> Option<usize> {
    let n = match p.first()? >> 4 {
        4 if p.len() >= 20 => u16::from_be_bytes([p[2], p[3]]) as usize,
        6 if p.len() >= 40 => 40 + u16::from_be_bytes([p[4], p[5]]) as usize,
        _ => return None,
    };
    (n >= 20 && n <= p.len()).then_some(n)
}
