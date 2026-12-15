//! Shared by the pairing tests: a fixed instance key and a usual offer. The key is a test value, never a real one.
#![allow(dead_code)]
use iyakki_mobile_pair::offer::*;
use iyakki_mobile_proto::route::Via;

pub const SEED: [u8; 32] = [0x42; 32];
pub const NOW: u64 = 1_800_000_000;

pub fn usual() -> Offer {
    Offer {
        issued: NOW as u32,
        ttl: 300,
        token: core::array::from_fn(|i| 0xa0 ^ i as u8),
        pin: core::array::from_fn(|i| 0x30 + i as u8),
        name: "Study box".into(),
        addrs: vec![Addr::parse(Via::Direct, "192.168.1.20:8443").unwrap(), Addr::parse(Via::Direct, "iyakki-30ed15.local:8443").unwrap(), Addr::parse(Via::Vpn, "10.77.0.2:8443").unwrap()],
    }
}

/// A symbol as a camera would see it head-on: `scale` pixels to a module, a quiet zone of four modules, 8-bit grey.
pub fn picture(q: &iyakki_qr::qr::Qr, scale: usize) -> (usize, usize, Vec<u8>) {
    let n = (q.size + 8) * scale;
    let mut gray = vec![255u8; n * n];
    for y in 0..q.size {
        for x in 0..q.size {
            if q.get(x, y) {
                for dy in 0..scale {
                    for dx in 0..scale {
                        gray[((y + 4) * scale + dy) * n + (x + 4) * scale + dx] = 0;
                    }
                }
            }
        }
    }
    (n, n, gray)
}
