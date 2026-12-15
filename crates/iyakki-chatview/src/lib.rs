//! The chat transcript view and its pictures (UI layer). `iyakki-apps` re-exports both modules under their old paths.
pub mod chat_view;
pub mod chatpic;
pub mod model_picker;
/// Re-export of the leaf decoder `iyakki-picdecode` (F-SDK-7705): the old path keeps working. To remove: use the leaf crate directly.
pub mod pixmap {
    pub use iyakki_picdecode::pixmap::*;
}
