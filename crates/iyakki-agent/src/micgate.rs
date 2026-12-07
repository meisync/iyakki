//! F-SDK-9949: the lock of the one microphone lives in `iyakki_shared::micgate` (the core's agent and the screen program's apps use the same one, also across programs); this
//! module keeps the old path. HOW to remove: delete this file and its `mod` line and name `iyakki_shared::micgate` where it is used.

pub use iyakki_shared::micgate::*;
