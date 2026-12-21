//! MOBILE VIEW (EXPERIMENTAL; D-MOBILE-60, docs/development/MOBILE-CLIENT-PLAN.md section 16): the apps are drawn ON the phone by the UI
//! SDK and only small questions and answers cross the network, instead of pictures of the computer's screen.
//!
//! * [`scope`]: what a phone may ask of a computer (read the work, write to an agent, pause or stop one, answer an approval card), the
//!   default (read and write to an agent; nothing else), and which call needs which.
//! * [`wire`]: one call and one answer as text lines (no JSON, no dependency), with the agent inbox's own types written field by field.
//! * [`remote`]: the phone's side of the agent inbox port. A port call cannot wait for the network, so it asks, answers from what it last
//!   heard and says "asking the computer" until then; the page carries the lines.
//! * [`serve`]: the computer's side: the scope is checked BEFORE the real port is touched, every call is audited by names only.
//! * [`ide`]: the AI IDE at phone size over that port: the agent inbox (every run of every workspace, the workspace switcher with its
//!   progress, one agent's conversation with reply, pause, resume, stop and the answer in place).
//!
//! * [`browse`]: the workspace browser (F-MOB-176..180): folders, text previews and the runs of a workspace, read under `work.read`.
//! * [`features`]: the feature browser (F-MOB-183..187): the computer's feature matrix as pages of rows, one row's detail, and run or open where the core offers a call.
//! * [`ffi`]: the same as a WebAssembly module with a small C-style interface, served by the computer to its client page.
//! * [`view`]: the Mobile view of one computer as the page holds it: the AI IDE's phone app under the OS top bar over the link (F-MOB-49).
//!
//! The lines ride the client session as `port_call` and `port_answer` (F-MOB-48: `iyakki-remote` `clientsession/port.rs`, the scopes kept
//! per device in the approval book, the chat tools `mobile_view` and `mobile_scopes`). HOW TO REMOVE: delete this crate, its workspace and
//! layer lines, `iyakki-apps` `apps/mobile_view.rs` and the `port_call` of the session and the two screens.
pub mod actions;
pub mod browse;
pub mod browse_app;
pub mod features_app;
pub mod screens;
pub mod shell_app;
pub mod core_side;
pub mod features;
pub mod ffi;
pub mod ide;
pub mod inbox;
pub mod questions_app;
pub mod remote;
pub mod remote_browse;
pub mod scope;
pub mod serve;
pub mod view;
pub mod wire;
