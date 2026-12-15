//! The test sounds of the screen (KI-5976): the Devices panel's Test button and the voice settings' tests. The UI program has no speaker of its own
//! (`NoPlayers` in the split image); a test sound goes to the CORE's mixer (`Core::mixer().play_wav`, the same path Radio and the check-up tone use), which
//! plays it on the output the core chose, at IYAKKI's volume. One module, no per-tile copies.
//!
//! * A test TONE is at most [`MAX_TONE_SECS`] long (the cap is applied here, whatever length the caller asks for).
//! * A second press while the sound still plays STOPS it ([`press`] drops the handle the first press kept).
//! * A core with no output answers in plain words ([`NO_OUTPUT`]), never "this core cannot play sound".

use std::any::Any;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use iyakki_core_api::{Mixer, SoundKind};

/// The longest test tone, seconds.
pub const MAX_TONE_SECS: f32 = 1.0;
/// What the person reads when the core has nothing to play on.
pub const NO_OUTPUT: &str = "No sound output found.";

/// What a press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Started,
    Stopped,
}

/// The sound a screen's test button started and may stop again.
pub struct TestSlot(Mutex<Option<(Instant, Duration, Box<dyn Any + Send>)>>);

impl TestSlot {
    pub const fn new() -> TestSlot {
        TestSlot(Mutex::new(None))
    }
}

/// The screen's slots, one per core (a mixer's address), so the sounds of two cores never stop each other.
static SLOTS: Mutex<Vec<(usize, std::sync::Arc<TestSlot>)>> = Mutex::new(Vec::new());

/// A short sine tone (a fade at both ends), `secs` capped at [`MAX_TONE_SECS`].
pub fn tone(freq: f32, secs: f32) -> Vec<u8> {
    crate::devpop::tone_wav(freq, secs.clamp(0.05, MAX_TONE_SECS))
}

/// The plain words for a failed play: a core that has no output (or does not serve sound) says so the same way everywhere.
pub fn plain_error(e: &str) -> String {
    let l = e.to_lowercase();
    if ["cannot play sound", "not served", "no sound", "no output", "no card", "mixer is off", "not served over"].iter().any(|k| l.contains(k)) {
        NO_OUTPUT.to_string()
    } else {
        e.to_string()
    }
}

/// One press of a test button on `slot`: stop the sound if it still plays, else play `wav` on the core's mixer for at most `hold`.
pub fn press_in(slot: &TestSlot, mixer: &dyn Mixer, label: &str, wav: &[u8], hold: Duration) -> Result<Pressed, String> {
    let mut g = slot.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, len, _)) = g.as_ref() {
        if at.elapsed() < *len {
            *g = None;
            return Ok(Pressed::Stopped);
        }
    }
    *g = None;
    let h = mixer.play_wav(SoundKind::Notification, label, wav).map_err(|e| plain_error(&e))?;
    *g = Some((Instant::now(), hold, h));
    Ok(Pressed::Started)
}

/// [`press_in`] on the slot of this mixer's core.
pub fn press(mixer: &dyn Mixer, label: &str, wav: &[u8], hold: Duration) -> Result<Pressed, String> {
    let key = mixer as *const dyn Mixer as *const () as usize;
    let slot = {
        let mut g = SLOTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match g.iter().find(|(k, _)| *k == key) {
            Some((_, s)) => s.clone(),
            None => {
                let s = std::sync::Arc::new(TestSlot::new());
                g.push((key, s.clone()));
                s
            }
        }
    };
    press_in(&slot, mixer, label, wav, hold)
}

#[cfg(test)]
#[path = "soundtest_tests.rs"]
mod tests;
