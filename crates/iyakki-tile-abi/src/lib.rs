//! The tile ABI (docs/development/TILE-ABI.md): the types a WASM tile and its host share.
//!
//! A tile receives [`Event`]s and returns a [`DisplayList`]. Both have a compact binary encoding
//! (LEB128 varints, zigzag for signed values, colours as 4 bytes) written by hand here so the same
//! few hundred lines serve the guest (no_std), the device host and a browser host. Decoding hostile
//! or truncated bytes never panics and never allocates more than the limits below allow.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;

mod codec;
mod display;
mod event;
mod metrics;

pub use codec::DecodeError;
pub use display::{flags as access_flags, AccessNode, Color, DisplayList, Op, Rect, Role};
pub use event::{Event, EventBatch, MAX_PINCH_MILLI};
pub use metrics::{line_height, measure_text};

/// The ABI version a host and a tile must agree on exactly. A tile that reports another number is
/// refused at load time (see TILE-ABI.md, "Versioning").
pub const ABI_VERSION: u32 = 1;
/// ABI 2 adds the `Access` display-list operation and the `Pinch` and `PinchEnd` events (an event batch with one is written as version 2). A host loads tiles of 1 and 2 (a tile of 1 simply gives no `Access`); a list that has
/// no `Access` is still written as version 1.
pub const ABI_VERSION_ACCESS: u32 = 2;

/// ABI 3 adds the `App` event (the core's app events, F-SDK-202). A host loads tiles of 1, 2 and 3; it sends an `App` event only to a tile that
/// reported 3, in a batch written as version 3 (every other batch stays version 1).
pub const ABI_VERSION_EVENTS: u32 = 3;

/// Magic at the start of every encoded display list.
pub const LIST_MAGIC: [u8; 4] = *b"IYDL";
/// Magic at the start of every encoded event batch.
pub const EVENT_MAGIC: [u8; 4] = *b"IYEV";

/// Hard limits. Encoders refuse to exceed them and decoders reject anything larger.
pub mod limits {
    /// Operations in one display list.
    pub const MAX_OPS: usize = 8192;
    /// Encoded size of one display list, in bytes.
    pub const MAX_LIST_BYTES: usize = 256 * 1024;
    /// Bytes of one text run or one text-input event.
    pub const MAX_TEXT: usize = 1024;
    /// Absolute value of any coordinate or size, in logical pixels.
    pub const MAX_COORD: i32 = 32768;
    /// Nesting of clip pushes.
    pub const MAX_CLIP_DEPTH: usize = 16;
    /// Events in one batch.
    pub const MAX_EVENTS: usize = 256;
    /// Encoded size of one event batch, in bytes.
    pub const MAX_EVENT_BYTES: usize = 64 * 1024;
    /// Largest text size (logical pixels) a run may ask for.
    pub const MAX_FONT_SIZE: u32 = 512;
    /// `Access` operations in one display list.
    pub const MAX_ACCESS: usize = 256;
    /// Bytes of an app event's name and of its payload text.
    pub const MAX_APP_EVENT_NAME: usize = 64;
    pub const MAX_APP_EVENT_PAYLOAD: usize = 1024;
    /// Bytes of an access name or value.
    pub const MAX_ACCESS_TEXT: usize = 120;
    /// F-SDK-3800: the most open-another-app requests of one list, and the longest app id or item.
    pub const MAX_OPEN: usize = 2;
    pub const MAX_OPEN_TEXT: usize = 120;
}

#[cfg(test)]
mod tests;
