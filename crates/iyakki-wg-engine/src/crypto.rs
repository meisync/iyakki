//! The primitives of WireGuard: BLAKE2s hash, keyed MAC, HMAC, KDF, ChaCha20-Poly1305 with the counter nonce, XChaCha20-Poly1305 for cookies.
use blake2::digest::consts::U16;
use blake2::digest::{Digest, Mac};
use blake2::{Blake2s256, Blake2sMac};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, XChaCha20Poly1305};

pub fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Blake2s256::new();
    for p in parts {
        Digest::update(&mut h, p);
    }
    h.finalize().into()
}

/// BLAKE2s with a key and a 16-byte output (mac1, mac2 and cookies).
pub fn mac16(key: &[u8], data: &[&[u8]]) -> [u8; 16] {
    let mut m = <Blake2sMac<U16> as Mac>::new_from_slice(key).expect("a key of at most 32 bytes");
    for d in data {
        Mac::update(&mut m, d);
    }
    m.finalize().into_bytes().into()
}

/// HMAC with BLAKE2s (block size 64).
pub fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&hash(&[key]));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    hash(&[&opad, &hash(&[&ipad, data])])
}

pub fn kdf1(key: &[u8; 32], input: &[u8]) -> [u8; 32] {
    let t0 = hmac(key, input);
    hmac(&t0, &[1])
}
pub fn kdf2(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32]) {
    let t0 = hmac(key, input);
    let t1 = hmac(&t0, &[1]);
    let mut m = t1.to_vec();
    m.push(2);
    (t1, hmac(&t0, &m))
}
pub fn kdf3(key: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let t0 = hmac(key, input);
    let t1 = hmac(&t0, &[1]);
    let mut m = t1.to_vec();
    m.push(2);
    let t2 = hmac(&t0, &m);
    let mut m = t2.to_vec();
    m.push(3);
    (t1, t2, hmac(&t0, &m))
}

fn nonce12(counter: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    n
}
pub fn aead_seal(key: &[u8; 32], counter: u64, plain: &[u8], ad: &[u8]) -> Vec<u8> {
    let c = ChaCha20Poly1305::new(key.into());
    c.encrypt((&nonce12(counter)).into(), Payload { msg: plain, aad: ad }).expect("encryption of a short message")
}
pub fn aead_open(key: &[u8; 32], counter: u64, sealed: &[u8], ad: &[u8]) -> Option<Vec<u8>> {
    let c = ChaCha20Poly1305::new(key.into());
    c.decrypt((&nonce12(counter)).into(), Payload { msg: sealed, aad: ad }).ok()
}
pub fn xaead_seal(key: &[u8; 32], nonce: &[u8; 24], plain: &[u8], ad: &[u8]) -> Vec<u8> {
    let c = XChaCha20Poly1305::new(key.into());
    c.encrypt(nonce.into(), Payload { msg: plain, aad: ad }).expect("encryption of a short message")
}
pub fn xaead_open(key: &[u8; 32], nonce: &[u8; 24], sealed: &[u8], ad: &[u8]) -> Option<Vec<u8>> {
    let c = XChaCha20Poly1305::new(key.into());
    c.decrypt(nonce.into(), Payload { msg: sealed, aad: ad }).ok()
}

pub fn dh(private: &[u8; 32], public: &[u8; 32]) -> [u8; 32] {
    x25519_dalek::x25519(*private, *public)
}
pub fn public_of(private: &[u8; 32]) -> [u8; 32] {
    x25519_dalek::x25519(*private, x25519_dalek::X25519_BASEPOINT_BYTES)
}
