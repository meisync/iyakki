//! The IYAKKI client engine, picture mode (docs/development/CLIENT-SPLIT-DESIGN.md, step 4). EXPERIMENTAL.
//!
//! * [`engine`]: the state machine of the client session protocol (`iyakki_core_api::client`), no sockets, no clock.
//! * [`picture`]: the tile decoder (a wasm-safe copy of `iyakki_link::pixelcodec`'s, tested to agree).
//! * [`sign`]: the `IYAKKI-SIG` answer, and the fallback Ed25519 key.
//! * [`uidraw`]: the UI SDK's display list drawn into a framebuffer (shapes; text runs go to the page), the accessibility tree and the input lines.
//! * [`host`]: the JSON command layer; `ffi` (wasm32 only) is the plain `extern "C"` surface the page's glue calls.
//!
//! No policy lives here: the instance decides what a client may do. The engine holds no data and no devices.
#![deny(unsafe_code)]

pub mod engine;
pub mod host;
pub mod picture;
pub mod sign;
pub mod uidraw;

#[cfg(target_arch = "wasm32")]
mod ffi;

// the assets are for native hosts (the server that serves the page); the wasm module must not contain its own earlier build
#[cfg(not(target_arch = "wasm32"))]
/// The hand-written glue that loads the module and drives it from a page (browser); the window program reuses it in its web view.
pub const GLUE_JS: &str = include_str!("../js/engine.js");
#[cfg(not(target_arch = "wasm32"))]
/// The browser key store (WebCrypto Ed25519 with an IndexedDB fallback).
pub const KEYS_JS: &str = include_str!("../js/keys.js");
#[cfg(not(target_arch = "wasm32"))]
/// Draws an app's display list with the engine and makes its input lines; shared by the preview page and the page behind the one-time link.
pub const UIDISPLAY_JS: &str = include_str!("../js/uidisplay.js");
#[cfg(not(target_arch = "wasm32"))]
/// The media half of the page: the machine's sound, the clipboard on a button press, a machine camera, this device's camera and microphone.
pub const MEDIA_JS: &str = include_str!("../js/media.js");
#[cfg(not(target_arch = "wasm32"))]
/// The file transfer of the page: browse the home folder, download, upload.
pub const FILES_JS: &str = include_str!("../js/files.js");
#[cfg(not(target_arch = "wasm32"))]
/// The clipboard list of the page (F-MOB-10): the computer's recent copies beside this device's clipboard, send, take, use, and an optional keep-in-sync switch.
pub const CLIPSYNC_JS: &str = include_str!("../js/clipsync.js");
#[cfg(not(target_arch = "wasm32"))]
/// "Keep this phone signed in" (D-CONN-1): the resume ticket kept on the device, shown after the device key is proven, never the password.
pub const RESUME_JS: &str = include_str!("../js/resume.js");
#[cfg(not(target_arch = "wasm32"))]
/// The Mobile view of the page (F-MOB-49): SDK apps that run on the client as a module the machine serves, asking the machine through port calls.
pub const MOBILEVIEW_JS: &str = include_str!("../js/mobileview.js");
#[cfg(not(target_arch = "wasm32"))]
/// The phone's background watcher (F-MOB-122): the page the app's notification service keeps open, hidden, for a computer the person asked to watch.
pub const WATCH_JS: &str = include_str!("../js/watch.js");
#[cfg(not(target_arch = "wasm32"))]
/// The Mobile view's apps as a module (`dist/mobile/build-apps.sh`, built from `crates/iyakki-mobile-apps`), committed like the engine's own.
pub const MOBILE_APPS_WASM: &[u8] = include_bytes!("../assets/iyakki-mobile-apps.wasm");
#[cfg(not(target_arch = "wasm32"))]
/// The audio worklet (player and microphone capture); also holds the queue logic the node tests exercise.
pub const WORKLET_JS: &str = include_str!("../js/audio-worklet.js");
#[cfg(not(target_arch = "wasm32"))]
/// The built module (`dist/client-engine/build.sh`), committed; empty if the build script has never been run.
pub const WASM: &[u8] = include_bytes!("../assets/iyakki-client-engine.wasm");
