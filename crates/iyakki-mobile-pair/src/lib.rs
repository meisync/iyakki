//! Pairing a phone with an IYAKKI instance by QR code (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md section 4).
//!
//! * [`offer`]: what the instance shows as a QR code: where it is, its certificate fingerprint, a one-time token and an expiry, signed
//!   with the instance's Ed25519 key; and the checks the phone makes before it believes one.
//! * [`link`]: the unsigned client link an instance shows today, so a phone can pair before the instance makes signed offers.
//! * [`manual`]: a computer added by typing its address, with the fingerprint compared by the person when none was typed.
//! * [`book`]: the instance's list of offers that are open: each can be used once, runs out by itself and can be cancelled.
//!
//! Enrolling the phone's own key, the list of paired devices and revoking one are the client family's existing code
//! (`iyakki-shared::clientlink`); this crate adds only what a phone needs on top. Nothing here reads the clock or makes random numbers.
pub mod book;
pub mod link;
pub mod manual;
pub mod offer;
