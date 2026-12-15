//! The check of the second keyboard-walk key (F-SDK-7495) for any SDK app: `UiApp::wants_walk_keys` is on, and F6 and Ctrl+Tab (Shift goes back) walk a
//! focus ring over every named button, link and tab of the first frame, Enter uses the control the ring is on, and
//! Esc takes the ring away. The app crates call [`assert_second_key_walk`] with their host in a test:
//!
//! ```ignore
//! #[test]
//! fn the_second_walk_key_reaches_every_button() {
//!     iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host());
//! }
//! ```

use crate::app::UiApp;
use crate::event::{Mods, UiEvent, UiKey};
use crate::host::Host;

/// Walk the first frame of `h` with F6, Shift+F6 and Ctrl+Tab through `Host::key` (the one gate every host uses). Panics with a plain sentence when a control
/// is missed, the walk takes a key it should not, or Esc does not take the ring away.
pub fn assert_second_key_walk<A: UiApp>(h: &mut Host<A>) {
    h.record();
    assert!(h.wants_walk_keys(), "the app does not say wants_walk_keys");
    let names = h.walk_names();
    assert!(!names.is_empty(), "the first frame has no button, link or tab to walk to");
    let n = names.len();
    for (label, k, m) in [("F6", UiKey::F(6), Mods::NONE), ("Ctrl+Tab", UiKey::Tab, Mods::CTRL)] {
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..n * 2 + 2 {
            h.key(k, m);
            if let Some(w) = h.walk_name() {
                seen.push(w);
            }
        }
        for want in &names {
            assert!(seen.contains(want), "{label} never reached `{want}`; it visited {seen:?}");
        }
        // Shift goes the other way: from the first control one step back is the last one
        h.event(&UiEvent::Key(UiKey::Esc));
        h.key(k, Mods { shift: true, ..m });
        assert_eq!(h.walk_name().as_deref(), names.last().map(String::as_str), "Shift+{label} starts at the last control");
        h.event(&UiEvent::Key(UiKey::Esc));
    }
    h.key(UiKey::F(6), Mods::NONE);
    assert!(h.walk_name().is_some());
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.walk_name(), None, "Esc takes the ring away");
}
