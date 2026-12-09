//! The two chords of the Machines switcher (F-FLEET-21) must not collide with anything else: no Ctrl+Alt key the shell acts on for another job, and no key
//! the person may pick as their own desktop-view step key. Ctrl+Alt+M was a proposal that clashed with "move the app to the next display"; this test keeps it so.
//!
//! The master's two chords are the SAME chords the shell owns for the Machines tile (F-FLEET-33 gave Ctrl+Alt+S the shell's `Machines`, KI-5995 gave
//! Ctrl+Alt+Home the shell's `MachinesBack`): the shell hands them to the Machines tile and the master's router sees them when the shown computer holds the focus.
//! So the shell MUST know them, and it must know them as exactly the Machines pair and nothing else: that is what "no clash" means for these two.

use iyakki_agent::fleet_display::{MasterAction, MASTER_CHORDS};
use iyakki_core_local::panes::{chord_from_name, LayoutKey};

#[test]
fn the_masters_chords_clash_with_no_chord_of_the_shell_and_no_key_a_person_may_choose_for_stepping_views() {
    for (code, action) in MASTER_CHORDS {
        // the one shared, shell-owned pair: each master chord is the Machines tile's own chord, with or without Shift
        let own = match action {
            MasterAction::Back => LayoutKey::MachinesBack,
            MasterAction::Switcher => LayoutKey::Machines,
        };
        let seen = chord_from_name(code, false);
        assert_eq!(seen, Some(own), "Ctrl+Alt+{code} must be the shell's Machines chord and no other chord of the shell");
        assert!(!iyakki_shared::views::custom_key_ok(code), "{code} may be chosen as an own step key: the master's chord would be shadowed");
    }
    assert_eq!(MASTER_CHORDS.len(), 2);
    // every other chord the shell knows stays clear of the master's two keys: no second shell chord answers to them
    for code in ["KeyM", "Tab", "Digit0", "PageUp", "PageDown", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"] {
        assert!(MASTER_CHORDS.iter().all(|(k, _)| *k != code), "{code} is a chord of the shell for another job and may not be a master chord");
    }
}
