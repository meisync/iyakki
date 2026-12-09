//! Tests of the WireGuard engine: the primitives against independent values, the bytes of a whole handshake and a transport packet against the
//! reference in dist/mobile/test/wg_reference.py (written separately with Python's hashlib and `cryptography`), a loopback between two engines,
//! replay, tampering, cookies, and the timers on a fake clock. All keys are throwaway ones made here.
use crate::crypto::*;
use crate::engine::{Config, Engine, Key, State};
use crate::{Clock, Rng, Sink};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn arr<const N: usize>(v: &[u8]) -> [u8; N] {
    v.try_into().unwrap()
}
fn vectors() -> HashMap<String, Vec<u8>> {
    include_str!("../tests/data/wg-vectors.txt").lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), hex(v))).collect()
}

#[derive(Clone)]
struct FakeClock(Arc<AtomicU64>, u64);
impl FakeClock {
    fn new() -> FakeClock {
        FakeClock(Arc::new(AtomicU64::new(1_000)), 1_700_000_000)
    }
    fn advance_ms(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
    fn advance(&self, secs: u64) {
        self.advance_ms(secs * 1000)
    }
}
impl Clock for FakeClock {
    fn mono_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    fn unix(&self) -> (u64, u32) {
        (self.1 + (self.0.load(Ordering::SeqCst) - 1_000) / 1000, 123456789)
    }
}

/// Returns the given chunks first (in order), then a counter pattern.
struct ScriptRng(Vec<Vec<u8>>, u8);
impl Rng for ScriptRng {
    fn fill(&mut self, buf: &mut [u8]) {
        if !self.0.is_empty() {
            let c = self.0.remove(0);
            assert_eq!(c.len(), buf.len(), "the engine asked for a different number of random bytes than the script holds");
            buf.copy_from_slice(&c);
            return;
        }
        for b in buf.iter_mut() {
            self.1 = self.1.wrapping_mul(73).wrapping_add(41);
            *b = self.1;
        }
    }
}

#[derive(Default)]
struct Wire {
    net: Vec<Vec<u8>>,
    tun: Vec<Vec<u8>>,
}
impl Sink for Wire {
    fn network(&mut self, d: &[u8]) {
        self.net.push(d.to_vec());
    }
    fn tun(&mut self, p: &[u8]) {
        self.tun.push(p.to_vec());
    }
}

fn pair(clock: &FakeClock) -> (Engine, Engine) {
    let a = Config { private_key: Key(arr(&priv_of("a"))), peer_public: [0; 32], preshared: Some(Key(arr(&priv_of("psk")))), keepalive_secs: 0 };
    let b = Config { private_key: Key(arr(&priv_of("b"))), peer_public: [0; 32], preshared: Some(Key(arr(&priv_of("psk")))), keepalive_secs: 0 };
    let (pa, pb) = (public_of(&a.private_key.0), public_of(&b.private_key.0));
    let (a, b) = (Config { peer_public: pb, ..a }, Config { peer_public: pa, ..b });
    (
        Engine::new(a, Box::new(clock.clone()), Box::new(ScriptRng(vec![], 1))),
        Engine::new(b, Box::new(clock.clone()), Box::new(ScriptRng(vec![], 99))),
    )
}
fn priv_of(label: &str) -> Vec<u8> {
    hash(&[b"engine-test-", label.as_bytes()]).to_vec()
}
fn ip(len: usize, tag: u8) -> Vec<u8> {
    let mut p = vec![tag; len];
    p[0] = 0x45;
    p[1] = 0;
    p[2] = (len >> 8) as u8;
    p[3] = len as u8;
    p
}
/// Hands every datagram one side produced to the other, until nothing is left. Returns what came out at the end (tun packets of a, of b).
fn run(a: &mut Engine, b: &mut Engine, mut wa: Wire, mut wb: Wire) -> (Wire, Wire) {
    for _ in 0..10 {
        let to_b: Vec<_> = std::mem::take(&mut wa.net);
        let to_a: Vec<_> = std::mem::take(&mut wb.net);
        if to_b.is_empty() && to_a.is_empty() {
            break;
        }
        for d in to_b {
            b.receive(b"a", &d, &mut wb);
        }
        for d in to_a {
            a.receive(b"b", &d, &mut wa);
        }
    }
    (wa, wb)
}

#[test]
fn blake2s_of_abc_is_the_value_of_rfc_7693() {
    assert_eq!(hash(&[b"abc"]).to_vec(), hex("508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982"));
    assert_eq!(hash(&[b"a", b"bc"]), hash(&[b"abc"]), "parts are hashed as one string");
}

#[test]
fn the_construction_and_identifier_hashes_are_the_ones_every_wireguard_starts_with() {
    let c = hash(&[b"Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s"]);
    assert_eq!(c.to_vec(), hex("60e26daef327efc02ec335e2a025d2d016eb4206f87277f52d38d1988b78cd36"));
    let h = hash(&[&c, b"WireGuard v1 zx2c4 Jason@zx2c4.com"]);
    assert_eq!(h.to_vec(), hex("2211b361081ac566691243db458ad5322d9c6c662293e8b70ee19c65ba079ef3"));
}

#[test]
fn hmac_blake2s_matches_python_hmac() {
    // python3: hmac.new(bytes(range(32)), b"iyakki", 'blake2s').hexdigest()
    let key: Vec<u8> = (0..32).collect();
    assert_eq!(hmac(&key, b"iyakki").to_vec(), hex("9967eac6c73e9c1760c065f101ab9cfb313b841a075357ae5e7a06f9ae7be08c"));
}

#[test]
fn x25519_matches_rfc_7748() {
    let a = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    let b_pub = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    assert_eq!(public_of(&arr(&a)).to_vec(), hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"));
    let b = hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
    assert_eq!(public_of(&arr(&b)).to_vec(), b_pub.clone());
    let k = dh(&arr(&a), &arr(&b_pub));
    assert_eq!(k.to_vec(), hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742"));
}

#[test]
fn aead_round_trips_and_refuses_a_changed_byte_or_a_changed_counter() {
    let k = [7u8; 32];
    let s = aead_seal(&k, 5, b"hello", b"ad");
    assert_eq!(s.len(), 5 + 16);
    assert_eq!(aead_open(&k, 5, &s, b"ad").unwrap(), b"hello");
    assert!(aead_open(&k, 6, &s, b"ad").is_none());
    assert!(aead_open(&k, 5, &s, b"AD").is_none());
    let mut t = s.clone();
    t[0] ^= 1;
    assert!(aead_open(&k, 5, &t, b"ad").is_none());
    let n = [3u8; 24];
    let x = xaead_seal(&k, &n, b"cookie", b"mac1");
    assert_eq!(xaead_open(&k, &n, &x, b"mac1").unwrap(), b"cookie");
    assert!(xaead_open(&k, &n, &x, b"mac2").is_none());
}

fn scripted(v: &HashMap<String, Vec<u8>>, role: &str, clock: &FakeClock) -> Engine {
    let (me, peer) = if role == "initiator" { ("initiator", "responder") } else { ("responder", "initiator") };
    let cfg = Config {
        private_key: Key(arr(&v[&format!("{me}_private")])),
        peer_public: arr(&v[&format!("{peer}_public")]),
        preshared: Some(Key(arr(&v["preshared"]))),
        keepalive_secs: 0,
    };
    let rng = ScriptRng(vec![v[&format!("{me}_ephemeral_private")].clone(), v[&format!("{me}_index")].clone()], 0);
    // the index is drawn as 4 bytes, big endian in the file: the engine reads it little endian from the random bytes, so reverse it
    let mut rng = rng;
    rng.0[1].reverse();
    Engine::new(cfg, Box::new(clock.clone()), Box::new(rng))
}

#[test]
fn the_first_messages_and_a_transport_packet_are_the_bytes_of_the_reference() {
    let v = vectors();
    let clock = FakeClock::new();
    let (mut i, mut r) = (scripted(&v, "initiator", &clock), scripted(&v, "responder", &clock));
    let (mut wi, mut wr) = (Wire::default(), Wire::default());
    i.send(&v["packet"], &mut wi);
    assert_eq!(wi.net.len(), 1, "one handshake initiation goes out and the packet waits for the session");
    assert_eq!(wi.net[0], v["initiation"], "the initiation is the reference's, byte for byte");
    r.receive(b"i", &wi.net[0], &mut wr);
    assert_eq!(wr.net.len(), 1);
    assert_eq!(wr.net[0], v["response"], "the response is the reference's, byte for byte");
    i.receive(b"r", &wr.net[0], &mut wi);
    assert_eq!(i.state(), State::Established);
    assert_eq!(wi.net.len(), 2, "after the initiation, the queued packet goes out as transport data");
    assert_eq!(wi.net[1], v["transport_initiator_to_responder"], "the transport packet is the reference's, byte for byte");
    r.receive(b"i", &wi.net[1], &mut wr);
    assert_eq!(wr.tun, vec![v["packet"].clone()], "the padding is cut off by the packet's own length");
    // the responder answers with the second key
    r.send(&v["packet"], &mut wr);
    assert_eq!(wr.net.last().unwrap(), &v["transport_responder_to_initiator"]);
}

#[test]
fn two_engines_complete_a_handshake_and_carry_packets_both_ways() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    let (mut wa, wb) = (Wire::default(), Wire::default());
    a.send(&ip(60, 1), &mut wa);
    let (wa, wb) = run(&mut a, &mut b, wa, wb);
    assert_eq!(wb.tun, vec![ip(60, 1)]);
    assert_eq!(a.state(), State::Established);
    assert_eq!(b.state(), State::Established);
    let (mut wa, mut wb) = (wa, wb);
    b.send(&ip(100, 2), &mut wb);
    a.send(&ip(21, 3), &mut wa);
    let (wa, wb) = run(&mut a, &mut b, wa, wb);
    assert_eq!(wa.tun, vec![ip(100, 2)]);
    assert!(wb.tun.contains(&ip(21, 3)));
    assert!(a.stats().tx_bytes > 0 && a.stats().rx_bytes > 0 && a.stats().last_handshake_ms.is_some());
}

#[test]
fn a_replayed_or_altered_or_foreign_datagram_is_dropped() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    let (mut wa, mut wb) = (Wire::default(), Wire::default());
    a.send(&ip(40, 1), &mut wa);
    let (mut wa, mut wb) = run(&mut a, &mut b, std::mem::take(&mut wa), std::mem::take(&mut wb));
    wb.tun.clear();
    a.send(&ip(40, 9), &mut wa);
    let d = wa.net.pop().unwrap();
    b.receive(b"a", &d, &mut wb);
    assert_eq!(wb.tun.len(), 1);
    b.receive(b"a", &d, &mut wb);
    assert_eq!(wb.tun.len(), 1, "the same counter twice is a replay");
    let mut t = d.clone();
    let last = t.len() - 1;
    t[last] ^= 1;
    b.receive(b"a", &t, &mut wb);
    assert_eq!(wb.tun.len(), 1, "a changed byte fails the tag");
    b.receive(b"a", &[1, 2, 3], &mut wb);
    b.receive(b"a", &[], &mut wb);
    b.receive(b"a", &[4, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32], &mut wb);
    assert_eq!(wb.tun.len(), 1);
    // a stranger with another key cannot start a handshake: the first mac fails
    let clock2 = FakeClock::new();
    let (mut x, _) = pair(&clock2);
    let stranger = Config { private_key: Key([5; 32]), peer_public: public_of(&priv_of("b")[..].try_into().unwrap()), preshared: None, keepalive_secs: 0 };
    let _ = &mut x;
    let mut s = Engine::new(stranger, Box::new(clock2.clone()), Box::new(ScriptRng(vec![], 3)));
    let mut ws = Wire::default();
    s.send(&ip(30, 1), &mut ws);
    let mut wb2 = Wire::default();
    b.receive(b"s", &ws.net[0], &mut wb2);
    assert!(wb2.net.is_empty(), "an initiation from a key the engine does not know gets no answer");
}

#[test]
fn the_replay_window_accepts_late_packets_once_and_refuses_ones_far_behind() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    let (mut wa, mut wb) = (Wire::default(), Wire::default());
    a.send(&ip(40, 0), &mut wa);
    let (mut wa, mut wb) = run(&mut a, &mut b, std::mem::take(&mut wa), std::mem::take(&mut wb));
    wb.tun.clear();
    wa.net.clear();
    for n in 1..=3000u32 {
        a.send(&ip(30, (n % 200) as u8), &mut wa);
    }
    let all = std::mem::take(&mut wa.net);
    assert_eq!(all.len(), 3000);
    b.receive(b"a", &all[2999], &mut wb);
    assert_eq!(wb.tun.len(), 1);
    b.receive(b"a", &all[2500], &mut wb);
    assert_eq!(wb.tun.len(), 2, "a packet a few hundred behind the newest still counts, once");
    b.receive(b"a", &all[2500], &mut wb);
    assert_eq!(wb.tun.len(), 2);
    b.receive(b"a", &all[10], &mut wb);
    assert_eq!(wb.tun.len(), 2, "a packet more than the window behind is refused");
}

#[test]
fn a_busy_responder_asks_for_a_cookie_and_the_initiator_answers_it() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    b.set_under_load(true);
    let (mut wa, mut wb) = (Wire::default(), Wire::default());
    a.send(&ip(50, 4), &mut wa);
    assert_eq!(wa.net.len(), 1);
    b.receive(b"a", &wa.net[0], &mut wb);
    assert_eq!(wb.net.len(), 1);
    assert_eq!(wb.net[0][0], 3, "a cookie reply, not a handshake response");
    assert_eq!(wb.net[0].len(), 64);
    let before = wa.net.len();
    a.receive(b"b", &wb.net[0], &mut wa);
    assert_eq!(wa.net.len(), before + 1, "the initiation goes out again with the cookie");
    let again = wa.net.last().unwrap().clone();
    assert_ne!(&again[132..148], &[0u8; 16], "the second mac is filled in now");
    wb.net.clear();
    b.receive(b"a", &again, &mut wb);
    assert_eq!(wb.net.len(), 1);
    assert_eq!(wb.net[0][0], 2, "now the responder answers");
    // a cookie from another address does not help
    let mut wb3 = Wire::default();
    b.receive(b"elsewhere", &again, &mut wb3);
    assert_eq!(wb3.net[0][0], 3);
    // a cookie reply nobody asked for is dropped
    let mut a2 = pair(&clock).0;
    let mut w2 = Wire::default();
    a2.receive(b"b", &wb.net[0].clone(), &mut w2);
    assert!(w2.net.is_empty());
}

#[test]
fn an_unanswered_handshake_is_sent_again_every_five_seconds_and_given_up_after_ninety() {
    let clock = FakeClock::new();
    let (mut a, _b) = pair(&clock);
    let mut w = Wire::default();
    a.send(&ip(40, 1), &mut w);
    assert_eq!((w.net.len(), a.state()), (1, State::Handshaking));
    clock.advance(4);
    a.tick(&mut w);
    assert_eq!(w.net.len(), 1, "not yet");
    clock.advance(1);
    a.tick(&mut w);
    assert_eq!(w.net.len(), 2, "after five seconds");
    for _ in 0..30 {
        clock.advance(5);
        a.tick(&mut w);
    }
    let sent = w.net.len();
    assert!((17..=20).contains(&sent), "about eighteen tries in ninety seconds, got {sent}");
    clock.advance(10);
    a.tick(&mut w);
    assert_eq!(w.net.len(), sent, "no more after ninety seconds");
    assert_eq!(a.state(), State::Idle);
}

#[test]
fn a_session_is_renewed_after_two_minutes_and_dies_after_three() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    let (mut wa, mut wb) = (Wire::default(), Wire::default());
    a.send(&ip(40, 1), &mut wa);
    let (mut wa, mut wb) = run(&mut a, &mut b, std::mem::take(&mut wa), std::mem::take(&mut wb));
    let first = a.stats().last_handshake_ms.unwrap();
    wb.tun.clear();
    clock.advance(119);
    a.send(&ip(40, 2), &mut wa);
    assert!(wa.net.iter().all(|d| d[0] == 4), "before two minutes it is only data");
    clock.advance(2);
    a.send(&ip(40, 3), &mut wa);
    assert!(wa.net.iter().any(|d| d[0] == 1), "after two minutes the sender starts a new handshake");
    let (_wa, _wb) = run(&mut a, &mut b, std::mem::take(&mut wa), std::mem::take(&mut wb));
    assert!(a.stats().last_handshake_ms.unwrap() > first);
    // nothing answers for three minutes: no packet is sent with the old keys
    let mut w = Wire::default();
    clock.advance(181);
    a.send(&ip(40, 4), &mut w);
    assert!(w.net.iter().all(|d| d[0] == 1), "keys older than 180 s are not used: only a handshake goes out");
    assert_ne!(a.state(), State::Established);
}

#[test]
fn a_keepalive_goes_out_when_a_packet_was_received_and_nothing_sent_and_by_the_persistent_interval() {
    let clock = FakeClock::new();
    let (mut a, mut b) = pair(&clock);
    let (mut wa, mut wb) = (Wire::default(), Wire::default());
    a.send(&ip(40, 1), &mut wa);
    let (mut wa, mut wb) = run(&mut a, &mut b, std::mem::take(&mut wa), std::mem::take(&mut wb));
    wa.tun.clear();
    wb.net.clear();
    // b received data and has nothing to answer: after ten seconds it sends an empty packet
    clock.advance(9);
    b.tick(&mut wb);
    assert!(wb.net.is_empty());
    clock.advance(2);
    b.tick(&mut wb);
    assert_eq!(wb.net.len(), 1);
    assert_eq!(wb.net[0].len(), 32, "an empty transport packet is 32 bytes");
    a.receive(b"b", &wb.net[0], &mut wa);
    assert!(wa.tun.is_empty(), "a keepalive carries no packet");
    // the persistent keepalive of a
    let cfg = Config { private_key: Key(arr(&priv_of("a"))), peer_public: public_of(&arr(&priv_of("b"))), preshared: Some(Key(arr(&priv_of("psk")))), keepalive_secs: 25 };
    let mut p = Engine::new(cfg, Box::new(clock.clone()), Box::new(ScriptRng(vec![], 7)));
    let mut wp = Wire::default();
    p.tick(&mut wp);
    assert_eq!(wp.net.len(), 1, "with a persistent keepalive the first thing is a handshake, so the peer knows the address");
    assert_eq!(wp.net[0][0], 1);
}

#[test]
fn a_key_never_shows_in_debug_output_and_odd_input_never_panics() {
    let k = Key([0xAB; 32]);
    assert!(!format!("{k:?}").contains("ab") && !format!("{k:?}").contains("171"));
    let clock = FakeClock::new();
    let (mut a, _) = pair(&clock);
    let mut w = Wire::default();
    for n in 0..200usize {
        let d: Vec<u8> = (0..n).map(|i| (i * 31 + n) as u8).collect();
        a.receive(b"x", &d, &mut w);
        for t in 1..=4u8 {
            let mut e = d.clone();
            if !e.is_empty() {
                e[0] = t;
            }
            a.receive(b"x", &e, &mut w);
        }
    }
    a.send(&[], &mut w);
    a.send(&[0x45], &mut w);
    a.tick(&mut w);
    assert!(w.tun.is_empty());
}
