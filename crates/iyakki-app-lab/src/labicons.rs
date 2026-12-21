//! Lane labcam (owner, 2026-12-16; KI-25100): which line icon a button of the Lab wears. The words of a button stay its name for the screen reader, for
//! `input click "LABEL"` and for the chat tools; only the drawn face gets the picture (`ButtonSpec.icon`, and `compact` where the words are a long list or a
//! second, rarer action). A button too narrow for its words and its picture is drawn as the picture alone by `button_flow`. The icons are the ones of
//! `iyakki_ui_sdk::icons` and `navicons`; nothing is drawn here.

use iyakki_ui_sdk::widgets::ButtonSpec;

/// The icon for a Lab button by its label, or `None` for a label with no picture (a chip of words, a look: it stays words). A label may carry a value after a colon
/// ("Model: x", "Compare with: y"); only the first words decide.
pub fn icon_for(label: &str) -> Option<&'static str> {
    let head = label.split(':').next().unwrap_or(label).trim();
    Some(match head {
        "From a file" => "folder",
        "Choose a video" => "video",
        "Camera" => "camera",
        "Screen" => "screen",
        "Clipboard" => "clipboard",
        "Ask" | "Ask about the frames" => "send",
        "Generate" => "spark",
        "Stop" => "stop",
        "Model" => "chip",
        "Compare with" => "compare",
        "Copy answer" | "Copy words" | "Copy log" => "copy",
        "Save picture" => "download",
        "Read model lists" => "refresh",
        "Options" => "sliders",
        "Frames" => "list",
        "Older" | "Earlier lines" => "chevron-left",
        "Newer" | "Later lines" => "chevron-right",
        "Clear log" => "trash",
        "Reuse seed" => "undo",
        "New seed" => "plus",
        _ => return None,
    })
}

/// The picture alone (no words drawn) for the buttons that are a small action beside the main ones.
pub fn compact_for(label: &str) -> bool {
    matches!(label, "Read model lists" | "Older" | "Newer" | "Earlier lines" | "Later lines" | "Clear log")
}

/// The button with its picture (and without its words where [`compact_for`] says so).
pub fn wear(b: ButtonSpec<'_>) -> ButtonSpec<'_> {
    let icon = icon_for(b.label);
    ButtonSpec { icon, compact: b.compact || (icon.is_some() && compact_for(b.label)), ..b }
}

/// The icons of the three tabs, in the order of the tabs.
pub const TAB_ICONS: [&str; 3] = ["picture", "eye", "video"];
