//! The leaf picture decoder (F-SDK-7705, owner decision D-1202-3): no UI toolkit, no agent, no files, no policy. It exists so the web service can draw the pictures of
//! a saved lesson for the browser tile while the UI crates keep using the same decoder (`iyakki_chatview::pixmap` re-exports [`pixmap`]).
//! To remove: move `pixmap.rs` and `lesson.rs` back into `iyakki-chatview`; the web service then answers no lesson picture again.

pub mod lesson;
pub mod pixmap;
