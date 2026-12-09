//! A WireGuard engine for one peer, EXPERIMENTAL (F-MOB-19, docs/development/MOBILE-CLIENT-PLAN.md section 6).
//!
//! Pure: no sockets, no threads, no clock and no random source of its own. The caller gives the engine a [`Clock`] and an [`Rng`], feeds it
//! the packets of the tunnel interface and the datagrams of the network, and receives what to send through a [`Sink`]. Keys are never
//! printed (the `Debug` of a key says only that it is one).
//! Protocol: the WireGuard whitepaper (Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s, mac1 and mac2 cookies, transport with a replay window,
//! the timers of section 6). The same message layout is written again in Java for the phone (`dist/mobile/android/src/.../WgEngine.java`)
//! because no Android NDK is installed; `tests/data/wg-vectors.txt` is produced here and checked by that Java code.

mod crypto;
mod engine;

pub use engine::{Config, Engine, Key, State, Stats};

/// Time as the engine needs it: a monotonic millisecond counter and the wall clock (for the timestamp of a handshake).
pub trait Clock: Send {
    fn mono_ms(&self) -> u64;
    /// Seconds and nanoseconds since 1970-01-01 UTC.
    fn unix(&self) -> (u64, u32);
}

/// Random bytes (the system's secure source on a phone; a counter in the tests).
pub trait Rng: Send {
    fn fill(&mut self, buf: &mut [u8]);
}

/// Where the engine puts what it produces.
pub trait Sink {
    /// A datagram for the peer's address.
    fn network(&mut self, datagram: &[u8]);
    /// An IP packet that arrived through the tunnel, for the phone's interface.
    fn tun(&mut self, packet: &[u8]);
}

#[cfg(test)]
mod engine_tests;
