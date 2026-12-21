//! The top-bar microphone menu (Dictate, Read aloud, My IYAKKI): the names of the three choices and the two request slots between the
//! shell's menu, the chat tool `voice_mic_menu_run` and the Voice tile.
//!
//! * The TILE slot: the shell (after the person's tap, or after the tool's approved request) leaves what the Voice tile should do when it
//!   opens; the tile takes it once (`wake_take_mic_request`), the same way it takes the wake phrase's session request.
//! * The TOOL slot: the chat tool, once the person approved its card, leaves the choice; the shell takes it on its heartbeat
//!   (`wake_take_tool_mic_request`) and runs it through the same path as the tap, so the audit line, the voice right and the consent
//!   card are the same. Nothing here opens a microphone.

use std::sync::Mutex;

pub use iyakki_shared::micmenu::MicAction;

static TILE: Mutex<Option<(MicAction, String)>> = Mutex::new(None);
static TOOL: Mutex<Option<MicAction>> = Mutex::new(None);

/// Leave what the Voice tile should do when it opens (`text` is what Read aloud reads; empty for the others).
pub fn request_for_tile(a: MicAction, text: &str) {
    *TILE.lock().unwrap_or_else(|e| e.into_inner()) = Some((a, text.to_string()));
}
/// True once per [`request_for_tile`].
pub fn take_tile_request() -> Option<(MicAction, String)> {
    TILE.lock().unwrap_or_else(|e| e.into_inner()).take()
}
/// The chat tool's approved request for the shell.
pub fn request_from_tool(a: MicAction) {
    *TOOL.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
}
pub fn take_tool_request() -> Option<MicAction> {
    TOOL.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_actions_have_names_that_parse_back_and_nothing_else_parses() {
        for a in [MicAction::Dictate, MicAction::Read, MicAction::MyIyakki] {
            assert_eq!(MicAction::parse(a.name()), Some(a));
            assert!(!a.label().is_empty());
        }
        assert_eq!(MicAction::parse("my_iyakki"), Some(MicAction::MyIyakki));
        assert_eq!(MicAction::parse("shout"), None);
        assert_eq!(MicAction::parse(""), None);
    }

    #[test]
    fn a_tile_request_is_taken_once_and_a_tool_request_is_a_separate_slot() {
        // one test owns both slots: they are process wide
        assert!(take_tile_request().is_none() && take_tool_request().is_none());
        request_for_tile(MicAction::Read, "Hello there");
        assert_eq!(take_tool_request(), None, "the slots do not mix");
        assert_eq!(take_tile_request(), Some((MicAction::Read, "Hello there".to_string())));
        assert_eq!(take_tile_request(), None, "taken once");
        request_from_tool(MicAction::Dictate);
        assert_eq!(take_tile_request(), None);
        assert_eq!(take_tool_request(), Some(MicAction::Dictate));
        assert_eq!(take_tool_request(), None);
    }
}
