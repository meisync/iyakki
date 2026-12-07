//! The speaker facet of the core (F-SDK-7907): who may put sound of their own on the machine's one speaker, strictly one at a time.
//!
//! The CAMERAS app listens to a camera's sound (and a chat tool can start the same). Before this file each caller opened its own place on the mixer, so two
//! listeners (the tile and a chat-started session, or two people) mixed their cameras together, and an app had no word for "the speaker is taken". The facet is a
//! small shared slot, [`SpeakerSlot`]: [`SpeakerSlot::claim`] gives a [`SpeakerLease`] to the first caller and REFUSES every other, in words naming who holds it,
//! until the lease is dropped. The lease is the whole contract: nothing is queued, nothing is taken over, nobody is preempted (the stricter choice: the plan was
//! silent, and a camera sound is never worth cutting off somebody who already listens).
//!
//! What the slot does NOT do: it does not open the sound card or the mixer (the real route is the caller's, `iyakki-agent`'s `MixerRoute`), it holds no sound and it
//! writes no audit line itself (the caller writes one by names). Names are cleaned (control characters out, at most 40 characters of a label and 80 of a name), so a
//! sentence built from them cannot carry a forged line.
//!
//! How to remove: delete this file, its `mod` line in `lib.rs`, the lines in `docs/development/core-surface.txt` and `HubSource::slot` in `iyakki-agent`.

use std::sync::{Arc, Mutex, MutexGuard};

/// The most characters of a label and of a person's name the slot keeps.
const MAX_LABEL: usize = 40;
const MAX_WHO: usize = 80;

/// One speaker, one holder. Clone the `Arc` to share it between everybody who may make sound on this machine.
#[derive(Default)]
pub struct SpeakerSlot {
    held: Mutex<Option<Held>>,
}

#[derive(Clone)]
struct Held {
    id: u64,
    who: String,
    label: String,
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

impl SpeakerSlot {
    pub fn new() -> Arc<SpeakerSlot> {
        Arc::new(SpeakerSlot::default())
    }

    fn state(&self) -> MutexGuard<'_, Option<Held>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Take the speaker for `who`'s `label` (for example `camera sound`). Refused in words while anybody holds it, the same person included: the old sound is
    /// dropped by its holder first, never taken away from here.
    pub fn claim(self: &Arc<Self>, who: &str, label: &str) -> Result<SpeakerLease, String> {
        let mut st = self.state();
        if let Some(h) = st.as_ref() {
            return Err(format!("The speaker is in use by {}'s {}. Stop that first.", h.who, h.label));
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let held = Held { id, who: clean(who, MAX_WHO), label: clean(label, MAX_LABEL) };
        *st = Some(held.clone());
        Ok(SpeakerLease { slot: self.clone(), id, who: held.who, label: held.label })
    }

    /// Who holds the speaker now, as `(person, label)`; `None` when it is free.
    pub fn holder(&self) -> Option<(String, String)> {
        self.state().as_ref().map(|h| (h.who.clone(), h.label.clone()))
    }
}

/// The right to put sound on the speaker. Dropping it lets the speaker go (also when the holder panics or the connection ends).
pub struct SpeakerLease {
    slot: Arc<SpeakerSlot>,
    id: u64,
    who: String,
    label: String,
}

impl SpeakerLease {
    /// Whose lease it is and what for, cleaned.
    pub fn who(&self) -> &str {
        &self.who
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether this lease is still the holder (it always is until it is dropped; kept so a holder can assert it in a test).
    pub fn holds(&self) -> bool {
        self.slot.state().as_ref().is_some_and(|h| h.id == self.id)
    }
}

impl Drop for SpeakerLease {
    fn drop(&mut self) {
        let mut st = self.slot.state();
        if st.as_ref().is_some_and(|h| h.id == self.id) {
            *st = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_caller_holds_the_speaker_and_every_other_is_refused_in_words_naming_the_holder() {
        let slot = SpeakerSlot::new();
        assert!(slot.holder().is_none());
        let first = slot.claim("amy", "camera sound").unwrap();
        assert!(first.holds());
        assert_eq!(slot.holder(), Some(("amy".to_string(), "camera sound".to_string())));
        let e = slot.claim("ben", "camera sound").err().unwrap();
        assert_eq!(e, "The speaker is in use by amy's camera sound. Stop that first.");
        // the same person asking again is refused too: the old sound is dropped by its holder, never taken from here
        assert!(slot.claim("amy", "camera sound").is_err());
        assert!(first.holds(), "the refusals took nothing from the holder");
    }

    #[test]
    fn dropping_the_lease_frees_the_speaker_and_a_stale_lease_never_frees_a_newer_one() {
        let slot = SpeakerSlot::new();
        let a = slot.claim("amy", "camera sound").unwrap();
        drop(a);
        assert!(slot.holder().is_none());
        let b = slot.claim("ben", "camera sound").unwrap();
        assert_eq!(b.who(), "ben");
        assert!(slot.claim("amy", "camera sound").is_err());
        drop(b);
        assert!(slot.claim("amy", "camera sound").is_ok());
    }

    #[test]
    fn a_name_and_a_label_are_cleaned_so_a_sentence_built_from_them_cannot_carry_a_forged_line() {
        let slot = SpeakerSlot::new();
        let l = slot.claim("amy\nlogin.ok root", &format!("camera\r\nsound{}", "x".repeat(100))).unwrap();
        assert!(!l.who().contains('\n') && !l.label().contains(['\n', '\r']));
        assert_eq!(l.label().chars().count(), MAX_LABEL);
        let e = slot.claim("ben", "x").err().unwrap();
        assert!(!e.contains('\n'), "{e}");
    }

    #[test]
    fn a_lease_dropped_during_a_panic_still_frees_the_speaker() {
        let slot = SpeakerSlot::new();
        let s2 = slot.clone();
        let r = std::panic::catch_unwind(move || {
            let _lease = s2.claim("amy", "camera sound").unwrap();
            panic!("the holder failed");
        });
        assert!(r.is_err());
        assert!(slot.holder().is_none(), "a poisoned or abandoned slot must not keep the speaker for ever");
        assert!(slot.claim("ben", "camera sound").is_ok());
    }
}
