//! Parity with the older tile (`iyakki-tile-linuxwin`): the same keys become the same keysyms, the same geometry rules hold, the words are the old ones.
use iyakki_app_linuxwin::{key_for_program, key_syms, mem_text, terminal_like, wanted_size, HINT, HINT_RUNNING};
use iyakki_tile_linuxwin as old;
use iyakki_ui_sdk::event::{Mods, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_uikit::ui::{Key, Nav, R};

#[test]
fn the_same_keys_become_the_same_keysyms() {
    let pairs: Vec<(UiKey, Mods, Key)> = vec![
        (UiKey::Char('a'), Mods::NONE, Key::Char('a')),
        (UiKey::Char('Z'), Mods::NONE, Key::Char('Z')),
        (UiKey::Char('€'), Mods::NONE, Key::Char('€')),
        (UiKey::Char('c'), Mods::CTRL, Key::Ctrl('c')),
        (UiKey::Char('C'), Mods::CTRL, Key::Ctrl('C')),
        (UiKey::Char('f'), Mods::ALT, Key::Alt('f')),
        (UiKey::Char('F'), Mods::ALT, Key::Alt('F')),
        (UiKey::Enter, Mods::NONE, Key::Enter),
        (UiKey::Backspace, Mods::NONE, Key::Backspace),
        (UiKey::Delete, Mods::NONE, Key::Delete),
        (UiKey::Tab, Mods::NONE, Key::Tab),
        (UiKey::Tab, Mods::SHIFT, Key::BackTab),
        (UiKey::Esc, Mods::NONE, Key::Esc),
        (UiKey::Up, Mods::NONE, Key::Up),
        (UiKey::Down, Mods::NONE, Key::Down),
        (UiKey::Left, Mods::NONE, Key::Left),
        (UiKey::Right, Mods::NONE, Key::Right),
        (UiKey::Home, Mods::NONE, Key::Home),
        (UiKey::End, Mods::NONE, Key::End),
        (UiKey::PageUp, Mods::NONE, Key::PageUp),
        (UiKey::PageDown, Mods::NONE, Key::PageDown),
        (UiKey::F(5), Mods::NONE, Key::F(5)),
        (UiKey::F(12), Mods::NONE, Key::F(12)),
        (UiKey::Left, Mods { shift: true, ctrl: true, alt: false }, Key::Nav { nav: Nav::Left, shift: true, ctrl: true }),
        (UiKey::PageDown, Mods::SHIFT, Key::Nav { nav: Nav::PageDown, shift: true, ctrl: false }),
    ];
    for (k, m, old_key) in pairs {
        assert_eq!(key_syms(k, m), old::key_syms(&old_key), "{k:?} {m:?}");
    }
}

#[test]
fn the_same_geometry_rules_and_the_same_words() {
    for (w, h) in [(0.0, 0.0), (10.0, 5.0), (800.0, 600.0), (3000.0, 2000.0)] {
        assert_eq!(wanted_size(Rect::new(0.0, 0.0, w, h)), old::wanted_size(R::new(0.0, 0.0, w, h)), "{w}x{h} (inside what one image takes)");
    }
    for kb in [0, 2048, 1024 * 1024, 1536 * 1024] {
        assert_eq!(mem_text(kb), old::mem_text(kb));
    }
    for name in ["xterm", "XTerm", "mousepad", "st", "gedit"] {
        assert_eq!(terminal_like(name), old::terminal_like(name), "{name}");
    }
    assert_eq!(key_for_program(UiKey::Char('c'), Mods::CTRL, "xterm", true).0, UiKey::Char('C'));
    assert_eq!(HINT, "Up/Down choose · Enter start · R refresh · Esc back");
    assert!(HINT_RUNNING.starts_with("Keys (Alt too), mouse and wheel go to the program"));
    assert_eq!(old::ACCENT, iyakki_app_linuxwin::ACCENT, "the same accent");
}
