//! A WireGuard peer over a real UDP socket on the loopback, for the interop test with the phone's Java engine (dist/mobile/test/wg-loopback.sh).
//! Uses the throwaway keys of tests/data/wg-vectors.txt. Prints `READY <port>`, answers the first handshake, echoes the first IP packet back, prints
//! `PACKET <hex>` for each packet, then `DONE` after the first IPv4 one. Gives up after 20 seconds (60 with IYAKKI_PEER_SECONDS). IYAKKI_PEER_BIND=0.0.0.0:PORT listens for an emulator; IYAKKI_PEER_KEEP=1 keeps it answering after the first IPv4 packet. Not part of any image.
use iyakki_wg_engine::{Clock, Config, Engine, Rng, Sink};
use std::collections::HashMap;
use std::io::Read;
use std::net::UdpSocket;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Real(Instant);
impl Clock for Real {
    fn mono_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64 + 1
    }
    fn unix(&self) -> (u64, u32) {
        let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        (d.as_secs(), d.subsec_nanos())
    }
}
struct Urandom;
impl Rng for Urandom {
    fn fill(&mut self, buf: &mut [u8]) {
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).expect("random bytes");
    }
}
#[derive(Default)]
struct Out {
    net: Vec<Vec<u8>>,
    tun: Vec<Vec<u8>>,
}
impl Sink for Out {
    fn network(&mut self, d: &[u8]) {
        self.net.push(d.to_vec());
    }
    fn tun(&mut self, p: &[u8]) {
        self.tun.push(p.to_vec());
    }
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
fn main() {
    let path = std::env::args().nth(1).expect("path of wg-vectors.txt");
    let v: HashMap<String, Vec<u8>> = std::fs::read_to_string(path).unwrap().lines().filter_map(|l| l.split_once('=')).map(|(k, x)| (k.to_string(), unhex(x))).collect();
    let arr = |k: &str| -> [u8; 32] { v[k].clone().try_into().unwrap() };
    let cfg = Config {
        private_key: iyakki_wg_engine::Key(arr("responder_private")),
        peer_public: arr("initiator_public"),
        preshared: Some(iyakki_wg_engine::Key(arr("preshared"))),
        keepalive_secs: 0,
    };
    let mut e = Engine::new(cfg, Box::new(Real(Instant::now())), Box::new(Urandom));
    let sock = UdpSocket::bind(std::env::var("IYAKKI_PEER_BIND").unwrap_or_else(|_| "127.0.0.1:0".to_string())).unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
    println!("READY {}", sock.local_addr().unwrap().port());
    let start = Instant::now();
    let mut buf = [0u8; 2048];
    let mut peer = None;
    while start.elapsed() < Duration::from_secs(std::env::var("IYAKKI_PEER_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20)) {
        let mut out = Out::default();
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => {
                peer = Some(from);
                e.receive(from.to_string().as_bytes(), &buf[..n], &mut out);
            }
            Err(_) => e.tick(&mut out),
        }
        for p in std::mem::take(&mut out.tun) {
            println!("PACKET {}", p.iter().map(|b| format!("{b:02x}")).collect::<String>());
            e.send(&p, &mut out);
            for d in &out.net {
                sock.send_to(d, peer.unwrap()).unwrap();
            }
            out.net.clear();
            // an emulator sends IPv6 chatter first: go on until an IPv4 packet has been echoed
            if p.first().is_some_and(|b| b >> 4 == 4) {
                println!("DONE");
                // IYAKKI_PEER_KEEP=1: stay and keep answering (the emulator test starts the tunnel more than once)
                if std::env::var("IYAKKI_PEER_KEEP").is_err() {
                    return;
                }
            }
        }
        for d in &out.net {
            if let Some(p) = peer {
                sock.send_to(d, p).unwrap();
            }
        }
    }
    println!("TIMEOUT");
    std::process::exit(1);
}
