//! The two chords of the Machines switcher (F-FLEET-21) must be free: no Ctrl+Alt key the shell already acts on, and no key the person may pick
//! as their own desktop-view step key. Ctrl+Alt+M was a proposal that clashed with "move the app to the next display"; this test keeps it so.

use iyakki_agent::fleet_display::MASTER_CHORDS;

#[test]
fn the_masters_chords_clash_with_no_chord_of_the_shell_and_no_key_a_person_may_choose_for_stepping_views() {
    for (code, _) in MASTER_CHORDS {
        for shift in [false, true] {
            assert!(iyakki_core_local::panes::chord_from_name(code, shift).is_none(), "Ctrl+Alt+{code} (shift {shift}) is already a chord of the shell");
        }
        assert!(!iyakki_shared::views::custom_key_ok(code), "{code} may be chosen as an own step key: the master's chord would be shadowed");
    }
    assert_eq!(MASTER_CHORDS.len(), 2);
}
