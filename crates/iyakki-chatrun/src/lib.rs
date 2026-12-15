//! The assistant's run engine below the apps (F-SDK-1483, docs/development/UI-BOUNDARY.md): the context of an app ([`apps::RunCx`]), the account's chat tool
//! chain, the run starter the core serves over the UI socket ([`apps::core_run::CoreRunStarter`]) and the settings tools they call. It moved here from
//! `iyakki-apps` so the core program links the engine without the apps, the shell or any drawing. The apps re-export every module under its old path.
//! Rule: nothing here may depend on `iyakki-apps`, `iyakki-shell` or the tile crates (a cargo-tree test in `iyakki-core` holds the line).

/// The accounts live in their own crate; this keeps every `crate::accounts::...` path as it was in the apps.
pub mod accounts {
    pub use iyakki_accounts::*;
}
pub use iyakki_core_local::hostname;
pub use iyakki_uikit::safeclamp;

/// True in this crate's tests and wherever the `testing` feature is on (the apps' tests): code that must never reach the real machine or the network takes its made-up version.
pub const TESTING: bool = cfg!(any(test, feature = "testing"));

pub use iyakki_splash as splash;
pub use iyakki_uikit::{fx, gfx, ui};

pub mod apps;
pub mod camera;
pub mod display;
pub mod live_input;
pub mod memgate;
