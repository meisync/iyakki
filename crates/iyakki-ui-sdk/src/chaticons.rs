//! Lane chaticons (owner, 2026-12-16; KI-24500): which line icon a button of the Chat screen wears. The words of the button stay its name for the screen
//! reader and for `input click "LABEL"`; only the drawn face gets the picture (`ButtonSpec.icon`, and `compact` where the row has no room for the words).
//! The icons are the ones of [`crate::icons`] and [`crate::navicons`]; nothing is drawn here.

/// The icon for a Chat button by its label, or `None` for a label with no picture (it stays words). A label may carry a value after a colon ("Model: x")
/// or a number ("Edit 2"); only the first word decides. "search" is kept for the search bar of the Chat view (lane chatselect).
pub fn icon_for(label: &str) -> Option<&'static str> {
    let first = label.split([':', ' ']).find(|w| !w.is_empty() && *w != "+")?;
    Some(match first {
        "New" => "plus",
        "Hide" => "chevron-left",
        "Send" => "send",
        "Stop" => "stop",
        "Copy" => "copy",
        "Copied" => "check",
        "File" => "folder",
        "No" => "close",
        "Edit" => "edit",
        "Earlier" => "clock",
        "Close" => "close",
        "Delete" => "trash",
        "Drop" => "trash",
        "Tools" => "settings",
        "Model" => "chip",
        "Role" => "users",
        "Strategy" => "flows",
        "Resume" => "play",
        "Search" => "search",
        _ => return None,
    })
}
