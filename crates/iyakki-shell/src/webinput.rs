//! What a browser tab sent (`iyakki_websession::RawInput`: key NAMES, coordinates, pasted text) turned into the shell's own input events.
//!
//! This is the mapping the core's `iyakki-remote` used to do (`input.rs`, F-SDK-1361): it lives with the shell now, so the core links no shell to
//! understand a key (F-SDK-1420). The core only checks the sizes and ranges of what the page sent and passes the names on; the program `iyakki-ui`
//! maps them here.

use crate::ui::{Event, Key, Nav};
use iyakki_websession::RawInput;

fn key(name: &str, ctrl: bool, shift: bool) -> Option<Key> {
    let nav = |n: Nav, plain: Key| if ctrl || shift { Key::Nav { nav: n, shift, ctrl } } else { plain };
    Some(match name {
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Tab" if shift => Key::BackTab,
        "Tab" => Key::Tab,
        "Escape" => Key::Esc,
        "ArrowUp" => nav(Nav::Up, Key::Up),
        "ArrowDown" => nav(Nav::Down, Key::Down),
        "ArrowLeft" => nav(Nav::Left, Key::Left),
        "ArrowRight" => nav(Nav::Right, Key::Right),
        "Home" => nav(Nav::Home, Key::Home),
        "End" => nav(Nav::End, Key::End),
        "PageUp" => nav(Nav::PageUp, Key::PageUp),
        "PageDown" => nav(Nav::PageDown, Key::PageDown),
        f if f.len() >= 2 && f.starts_with('F') => match f[1..].parse::<u8>() {
            Ok(n) if (1..=12).contains(&n) => Key::F(n),
            _ => return None,
        },
        s => {
            let mut it = s.chars();
            let (Some(c), None) = (it.next(), it.next()) else { return None };
            if ctrl {
                if !c.is_ascii_alphabetic() {
                    return None;
                }
                // Ctrl+Shift+letter is the uppercase letter
                Key::Ctrl(if shift { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() })
            } else if c.is_control() {
                return None;
            } else {
                Key::Char(c)
            }
        }
    })
}

/// The shell's event for one piece of the browser's input, or `None` when it is no input the shell understands (it is ignored, never guessed).
pub fn to_event(i: &RawInput) -> Option<Event> {
    Some(match i {
        RawInput::MouseMove(x, y) => Event::MouseMove(*x, *y),
        RawInput::MouseDown(x, y) => Event::MouseDown(*x, *y),
        RawInput::MouseRight(x, y) => Event::MouseRight(*x, *y),
        RawInput::MouseUp(x, y) => Event::MouseUp(*x, *y),
        RawInput::Scroll(d) => Event::Scroll((*d).clamp(-20, 20)),
        RawInput::Key { key: k, code, ctrl, alt, shift } => {
            // Ctrl+Alt chords for panes and displays travel by the physical key (`code`), so a layout with AltGr still works
            if *ctrl && *alt {
                if let Some(c) = code.as_deref().and_then(|c| crate::panes::chord_from_name(c, *shift)) {
                    return Some(Event::Layout(c));
                }
            }
            Event::Key(key(k, *ctrl, *shift)?)
        }
        RawInput::Paste(t) => Event::Paste(t.chars().take(200_000).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(key: &str, code: Option<&str>, ctrl: bool, alt: bool, shift: bool) -> Option<Event> {
        to_event(&RawInput::Key { key: key.into(), code: code.map(str::to_string), ctrl, alt, shift })
    }

    #[test]
    fn pointer_input_becomes_mouse_events_and_a_huge_scroll_is_capped() {
        assert_eq!(to_event(&RawInput::MouseMove(10, 20)), Some(Event::MouseMove(10, 20)));
        assert_eq!(to_event(&RawInput::MouseDown(5, 6)), Some(Event::MouseDown(5, 6)));
        assert_eq!(to_event(&RawInput::MouseRight(1, 2)), Some(Event::MouseRight(1, 2)), "the right button opens the context menu");
        assert_eq!(to_event(&RawInput::MouseUp(1, 2)), Some(Event::MouseUp(1, 2)));
        assert_eq!(to_event(&RawInput::Scroll(-3)), Some(Event::Scroll(-3)));
        assert_eq!(to_event(&RawInput::Scroll(9999)), Some(Event::Scroll(20)));
    }

    #[test]
    fn keys_map_the_way_the_shell_expects() {
        assert_eq!(k("a", None, false, false, false), Some(Event::Key(Key::Char('a'))));
        assert_eq!(k("é", None, false, false, false), Some(Event::Key(Key::Char('é'))));
        assert_eq!(k(" ", None, false, false, false), Some(Event::Key(Key::Char(' '))));
        assert_eq!(k("Enter", None, false, false, false), Some(Event::Key(Key::Enter)));
        assert_eq!(k("Escape", None, false, false, false), Some(Event::Key(Key::Esc)));
        assert_eq!(k("Tab", None, false, false, true), Some(Event::Key(Key::BackTab)));
        assert_eq!(k("ArrowLeft", None, false, false, false), Some(Event::Key(Key::Left)));
        assert_eq!(k("ArrowLeft", None, true, false, true), Some(Event::Key(Key::Nav { nav: Nav::Left, shift: true, ctrl: true })));
        assert_eq!(k("c", None, true, false, false), Some(Event::Key(Key::Ctrl('c'))));
        assert_eq!(k("V", None, true, false, true), Some(Event::Key(Key::Ctrl('V'))));
        assert_eq!(k("F12", None, false, false, false), Some(Event::Key(Key::F(12))));
        assert_eq!(k("F13", None, false, false, false), None);
        assert_eq!(k("Shift", None, false, false, false), None, "modifier keys alone do nothing");
        assert_eq!(k("\u{7}", None, false, false, false), None, "control characters are not typed");
        assert_eq!(k("1", None, true, false, false), None);
    }

    #[test]
    fn ctrl_alt_chords_reach_the_shell_as_layout_events_by_physical_key() {
        use crate::panes::{LayoutKey, Side};
        assert_eq!(k("ArrowLeft", Some("ArrowLeft"), true, true, false), Some(Event::Layout(LayoutKey::Snap(Side::Left))));
        assert_eq!(k("\u{a1}", Some("Digit1"), true, true, false), Some(Event::Layout(LayoutKey::Apply(1))), "AltGr layouts send another character");
        assert_eq!(k("Tab", Some("Tab"), true, true, true), Some(Event::Layout(LayoutKey::Cycle { back: true })));
        assert_eq!(k("s", Some("KeyS"), true, true, false), Some(Event::Layout(LayoutKey::Machines)), "Control + Alt + S opens the Machines tile (F-FLEET-33)");
        assert_eq!(k("Home", Some("Home"), true, true, false), Some(Event::Layout(LayoutKey::MachinesBack)), "Control + Alt + Home comes back from the shown computer (KI-5995)");
        assert_eq!(k("Home", Some("Home"), true, false, false), Some(Event::Key(Key::Nav { nav: Nav::Home, shift: false, ctrl: true })), "without Alt it is Ctrl+Home as before");
        assert_eq!(k("ArrowRight", Some("ArrowRight"), true, true, true), Some(Event::Layout(LayoutKey::Nudge(Side::Right))));
        // without Alt the same keys are what they were
        assert_eq!(k("ArrowLeft", Some("ArrowLeft"), true, false, false), Some(Event::Key(Key::Nav { nav: Nav::Left, shift: false, ctrl: true })));
        // Ctrl+Alt with a key that is no chord is not turned into a layout event
        assert_eq!(k("x", Some("KeyX"), true, true, false), Some(Event::Key(Key::Ctrl('x'))));
    }

    #[test]
    fn pasted_text_is_cut_at_the_limit() {
        assert_eq!(to_event(&RawInput::Paste("héllo".into())), Some(Event::Paste("héllo".into())));
        let Some(Event::Paste(t)) = to_event(&RawInput::Paste("x".repeat(300_000))) else { panic!() };
        assert_eq!(t.chars().count(), 200_000);
    }
}
