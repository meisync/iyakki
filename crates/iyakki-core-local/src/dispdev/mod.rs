//! F-SDK-1381: the display code below the shell (KMS and the outputs plan), moved from `iyakki-chatrun/src/display/` so the core and the shell draw through the same module.
//! Behaviour is unchanged; the one difference is that the "never open the real card in tests" switch is this crate's `test-support` feature (see `kms::TESTING`).
//! To remove: move the folder back and restore the two `pub mod` lines of `iyakki-chatrun/src/display.rs`.
pub mod handover;
pub mod kms;
pub mod outputs;
