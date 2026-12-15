//! Handing a saved download to the tile that suits it (F-BROX-01), for the Downloads list of the browser and for the assistant.
//!
//! [`resolve`] is the one check both use: a plain file name in the person's Downloads folder, a kind a tile opens, the file there, and
//! the account's file rules letting them read it. [`item_for`] turns the answer into the item the tile receives (`play:<path>` for MEDIA,
//! the path for EDIT and DATA). When the assistant asks, the request waits in [`queue_chat`] until the shell takes it on its next beat
//! ([`take_chat`]); the shell then keeps the screen the person is on aside, so Back returns to it, exactly as for a click in the list.


pub use iyakki_chatrun::apps::download_open::{describe, queue_chat, resolve, take_chat};

/// The item the tile gets. For DATA this also tells the table tile to start on the file, so call it on the shell's own thread.
pub fn item_for(tile: &str, path: &str) -> String {
    match tile {
        "media" => format!("play:{path}"),
        "data" => {
            super::data::request_open(path, None);
            path.to_string()
        }
        _ => path.to_string(),
    }
}

