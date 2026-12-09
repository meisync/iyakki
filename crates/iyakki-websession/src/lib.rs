//! The browser sessions of the pixel-stream mode as data (F-SDK-1420, F-SDK-1421): the messages, the shared picture file and the core's broker.
//! No shell, no apps, no agent: both the core's `iyakki-remote` and the program `iyakki-ui` name this crate, so neither needs the other's code.

pub mod broker;
pub mod frame;
pub mod wire;

pub use broker::{global, Broker, OpenError, SendError, MIRROR_ACCOUNT, PER_MACHINE, PER_PERSON};
pub use wire::{session_size, SESSION_MIN_H, SESSION_MIN_W, AppReply, AppReq, Cmd, FrameReady, MediaAsk, Op, RawInput, Report};
