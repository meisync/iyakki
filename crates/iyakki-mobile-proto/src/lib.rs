//! The mobile client's wire formats and pure rules (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md).
//!
//! Both ends use this crate: the phone (built for wasm32 inside the app, or natively) and the IYAKKI instance. Nothing in here opens a
//! socket, reads a file or asks the clock: bytes and the time are handed in, so every rule runs in a unit test with no device.
//! * [`clip`]: the two-way clipboard: what may travel, how big, and why a copied text never bounces between the two ends.
//! * [`radio`]: the sound frames of the RADIO app's stream to the phone and the buffer that puts them back in order.
//! * [`route`]: which way to an instance: through the VPN to home, or directly, and what is said when neither works.
//! * [`qrparts`]: a text or a small file cut into several QR frames and put together again in any order.
//! * [`vpnconf`]: a look at a VPN profile the person imported, with nothing secret in the answer.
//! * [`bytes`]: base64url, CRC-32 and a small content hash, written here so the crate needs nothing else.
//!
//! To remove the mobile client: delete the `iyakki-mobile-*` crates, their workspace lines, their line in
//! `dist/scripts/crate-layers.txt` and the test `the_mobile_client_crates_stay_small_leaves` in `iyakki-core/tests/dependency_ratchet.rs`.
pub mod bytes;
pub mod clip;
pub mod discover;
pub mod qrparts;
pub mod radio;
pub mod route;
pub mod vpnconf;
pub mod vpnuse;
