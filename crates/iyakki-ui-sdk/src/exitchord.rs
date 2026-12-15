//! The keyboard way out of a screen that gives every key to a program (F-SDK-7520): the whole terminal session (TERMINAL, the Full button) and a Linux window
//! (LINUXWIN). Both send Esc and Tab to the program, so before this the Leave and Stop buttons were the only way out and they are pointer buttons.
//!
//! The chord is **Esc held down**: the key repeats, and a held Esc is something no program asks for (a program that wants Esc gets one press, or a few quick ones,
//! never a second and a half of them). It counts as the chord when at least six Esc presses arrive, each at most 1.2 s after the one before, over at least 1.5 s,
//! with no other key between. The presses before it still reach the program (the screens cannot know the chord is coming), so a program sees a few Esc and then the
//! window closes. Any other key, or a gap, starts the count again. The words for the person are [`HINT`].
//!
//! Why not a combination with Ctrl and Alt: those keys reach an app only when it asks for every key (`UiApp::wants_all_keys`), which would change what Ctrl+letter
//! means to the terminal; the held Esc needs nothing from the host except the clock the app already has (`UiCx::now_ms`).
//!
//! To remove: delete this module and the two calls (`TerminalView::key_at`, the LINUXWIN event arm).

/// The words for the hint line of both screens.
pub const HINT: &str = "Hold Esc for two seconds to leave";

/// Esc presses needed.
pub const MIN_PRESSES: u32 = 6;
/// The time the presses must cover, in milliseconds.
pub const MIN_SPAN_MS: u64 = 1500;
/// The longest wait between two presses of the same hold, in milliseconds.
pub const MAX_GAP_MS: u64 = 1200;

/// The count of a held Esc.
#[derive(Clone, Debug, Default)]
pub struct HeldEsc {
    first: u64,
    last: u64,
    presses: u32,
}

impl HeldEsc {
    pub fn new() -> HeldEsc {
        HeldEsc::default()
    }

    /// An Esc press at `now_ms`: true when it completes the chord (the count starts again after it).
    pub fn press(&mut self, now_ms: u64) -> bool {
        // a new hold: the first press, or a pause longer than a held key's repeat allows
        if self.presses == 0 || now_ms.saturating_sub(self.last) > MAX_GAP_MS {
            self.first = now_ms;
            self.presses = 0;
        }
        self.last = now_ms;
        self.presses += 1;
        if self.presses >= MIN_PRESSES && now_ms.saturating_sub(self.first) >= MIN_SPAN_MS {
            *self = HeldEsc::default();
            return true;
        }
        false
    }

    /// Any other key: the hold is over.
    pub fn other_key(&mut self) {
        *self = HeldEsc::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A held key as a keyboard sends it: the first press, a pause of about half a second, then a fast repeat.
    fn held(h: &mut HeldEsc, from: u64, until: u64) -> bool {
        let mut fired = h.press(from);
        let mut t = from + 500;
        while t <= until {
            fired |= h.press(t);
            t += 33;
        }
        fired
    }

    #[test]
    fn a_held_esc_completes_the_chord_after_one_and_a_half_seconds_and_not_before() {
        let mut h = HeldEsc::new();
        assert!(!held(&mut h, 10_000, 11_400), "1.4 s of holding is not yet the chord");
        let mut h = HeldEsc::new();
        assert!(held(&mut h, 10_000, 11_700), "a hold of more than 1.5 s is the chord");
    }

    #[test]
    fn a_few_quick_esc_presses_are_never_the_chord() {
        let mut h = HeldEsc::new();
        for t in [0u64, 150, 300, 450, 600] {
            assert!(!h.press(t), "five quick presses at {t}");
        }
        // vim: Esc, Esc, Esc ... with pauses of a second and more
        let mut h = HeldEsc::new();
        for t in [0u64, 1000, 2000, 3000, 4000, 5000, 6000] {
            assert!(!h.press(t + t / 2), "slow presses never add up (the span is long, but the pauses restart it)");
        }
    }

    #[test]
    fn any_other_key_or_a_long_gap_starts_the_count_again() {
        let mut h = HeldEsc::new();
        assert!(!held(&mut h, 0, 1_400));
        h.other_key();
        assert!(!held(&mut h, 1_500, 2_900), "the earlier hold does not count after another key");
        let mut h = HeldEsc::new();
        assert!(!held(&mut h, 0, 1_000));
        assert!(!held(&mut h, 3_000, 4_000), "a gap of two seconds restarts it");
    }

    #[test]
    fn the_count_starts_again_after_the_chord_fired() {
        let mut h = HeldEsc::new();
        assert!(held(&mut h, 0, 1_700));
        assert!(!h.press(1_740), "the next press is the first of a new hold");
    }
}
