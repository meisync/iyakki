//! `input` scope: events a paired computer sends to the shell on the screen (`iyakki dev input tap|key|text|swipe`). They go into a
//! small queue the SHELL empties on its next beat and turns into its own pointer and key events: nothing is injected below the
//! shell (no `/dev/uinput`), so only what the shell would do for a person at the keyboard happens. While a password field has
//! focus (the shell says so with [`set_secret_focus`]) events are refused unless the computer also holds `input:password`.
//! While an approval card is up on the screen (developer-mode shell/reboot/update ask, the power cards, a flow's permission ask) the
//! shell says so with [`set_approval_card`] and the events are refused with [`APPROVAL_SENTENCE`]: those are answered by a person
//! at the device, never by a paired computer. The shell also drops, and logs, anything that was queued before the card came up.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub use iyakki_shared::devmode::input::{canonical_key, parse_chord, text_size_level, valid_key, InputEv, PointerStep, TEXT_SIZES};

/// Biggest queue between the listener and the shell.
pub const MAX_QUEUE: usize = 256;
/// One typed text is at most 4096 characters, the same as the biggest form field (so a 2300-character service-account key goes in one call).
pub const MAX_TEXT: usize = 4096;
/// Coordinates beyond this are nonsense on any screen.
pub const MAX_COORD: i32 = 16384;
/// The most wheel notches of one call (F-DEV-29).
pub const MAX_NOTCHES: i32 = 50;
/// The scales of a pinch, in thousandths (F-DEV-29).
pub const PINCH_RANGE: std::ops::RangeInclusive<u32> = 100..=8000;
/// The sizes and the life of a test surface (F-DEV-31): never smaller than a small phone, never kept for more than an hour.
pub const SURFACE_W: std::ops::RangeInclusive<u32> = 240..=7680;
pub const SURFACE_H: std::ops::RangeInclusive<u32> = 240..=4320;
pub const SURFACE_SECS: std::ops::RangeInclusive<u32> = 10..=3600;
/// A developer picture is made at most this many times smaller (F-DEV-27).
pub const MAX_SHOT_SCALE: u8 = 8;

#[derive(Default)]
struct Hand {
    queue: HashMap<PathBuf, Vec<InputEv>>,
    /// Who sent each queued event (parallel to `queue`; empty text: not known).
    senders: HashMap<PathBuf, Vec<String>>,
    secret: HashMap<PathBuf, bool>,
    approval: HashMap<PathBuf, bool>,
}

fn hand() -> std::sync::MutexGuard<'static, Hand> {
    static H: OnceLock<Mutex<Hand>> = OnceLock::new();
    H.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The words a text size may be said in.
pub fn text_size_words() -> String {
    format!("text size: {} (or one of the factors {})", iyakki_shared::devmode::input::TEXT_SIZES.map(|(n, _)| n).join(", "), iyakki_shared::devmode::input::TEXT_SIZES.map(|(_, f)| f.to_string()).join(", "))
}

/// Check an event before it is queued.
pub fn validate(e: &InputEv) -> Result<(), String> {
    let ok = |v: i32| (0..=MAX_COORD).contains(&v);
    match e {
        InputEv::Tap(x, y) if ok(*x) && ok(*y) => Ok(()),
        InputEv::Swipe(a, b, c, d, ms) if ok(*a) && ok(*b) && ok(*c) && ok(*d) && (1..=5000).contains(ms) => Ok(()),
        InputEv::Tap(..) | InputEv::Swipe(..) => Err(format!("coordinates are 0 to {MAX_COORD} (swipes take 1 to 5000 ms)")),
        InputEv::Key(k) if valid_key(k) => Ok(()),
        InputEv::Key(k) => Err(format!("{k:?} is not a key name (Enter, Esc, Tab, Backspace, Delete, Up, Down, Left, Right, Home, End, PageUp, PageDown, F1..F12, Ctrl+x, one character, or a chord: Ctrl+2, Ctrl+Shift+l, Alt+2, Ctrl+Tab, Shift+Left, Ctrl+Alt+Left, Fn+VolumeUp)")),
        InputEv::Text(t) if t.chars().count() <= MAX_TEXT && !t.is_empty() => Ok(()),
        InputEv::Text(_) => Err(format!("text is 1 to {MAX_TEXT} characters")),
        // F-DEV-29: the wheel at a place, at most 50 notches a call
        InputEv::Wheel(x, y, dy, dx) if ok(*x) && ok(*y) && dy.abs() <= MAX_NOTCHES && dx.abs() <= MAX_NOTCHES && (*dy != 0 || *dx != 0) => Ok(()),
        InputEv::Wheel(..) => Err(format!("wheel: a place (0 to {MAX_COORD}) and 1 to {MAX_NOTCHES} notches, up or down, left or right")),
        // F-DEV-29: two fingers, from one scale to another (a tenth to eight times), in at most 5 seconds
        InputEv::Pinch(x, y, from, to, ms) if ok(*x) && ok(*y) && PINCH_RANGE.contains(from) && PINCH_RANGE.contains(to) && from != to && *ms <= 5000 => Ok(()),
        InputEv::Pinch(..) => Err("pinch: a place, two different scales in percent (10 to 800, 100 is as the fingers landed) and at most 5000 ms".into()),
        // F-DEV-28: a drag; the press is held at most 5 s and the travel takes at most 10 s
        InputEv::Drag(a, b, c, d, hold, ms, _) if ok(*a) && ok(*b) && ok(*c) && ok(*d) && *hold <= 5000 && *ms <= 10_000 => Ok(()),
        InputEv::Drag(..) => Err(format!("drag: coordinates are 0 to {MAX_COORD}, the hold at most 5000 ms and the travel at most 10000 ms")),
        // F-DEV-36
        InputEv::RightClick(x, y) if ok(*x) && ok(*y) => Ok(()),
        InputEv::RightClick(..) => Err(format!("rightclick: coordinates are 0 to {MAX_COORD}")),
        InputEv::Stepped(a, b, c, d, steps, ms) if ok(*a) && ok(*b) && ok(*c) && ok(*d) && (2..=200).contains(steps) && *ms <= 10_000 => Ok(()),
        InputEv::Stepped(..) => Err(format!("drag: coordinates are 0 to {MAX_COORD}, --steps 2 to 200 and the travel at most 10000 ms")),
        InputEv::TextSize(l) if (*l as usize) < iyakki_shared::devmode::input::TEXT_SIZES.len() => Ok(()),
        InputEv::TextSize(_) => Err(text_size_words()),
        InputEv::Pointer(_, x, y) if ok(*x) && ok(*y) => Ok(()),
        InputEv::Pointer(..) => Err(format!("coordinates are 0 to {MAX_COORD}")),
        // F-DEV-31: a test surface (or 0 0: the real screen again), for 10 seconds to an hour
        InputEv::Surface(0, 0, _) => Ok(()),
        InputEv::Surface(w, h, secs) if SURFACE_W.contains(w) && SURFACE_H.contains(h) && SURFACE_SECS.contains(secs) => Ok(()),
        InputEv::Surface(..) => Err(format!("a test surface is {} to {} wide, {} to {} high and lasts {} to {} seconds", SURFACE_W.start(), SURFACE_W.end(), SURFACE_H.start(), SURFACE_H.end(), SURFACE_SECS.start(), SURFACE_SECS.end())),
        // F-DEV-27: a smaller picture
        InputEv::Shot(scale, r) if (1..=MAX_SHOT_SCALE).contains(scale) && r.iter().all(|v| ok(*v)) => Ok(()),
        InputEv::Shot(..) => Err(format!("a picture is made 1 to {MAX_SHOT_SCALE} times smaller and its region lies on the screen")),
    }
}

/// Queue events for the shell of `data_dir` (all or none).
pub fn push(data_dir: &Path, evs: &[InputEv]) -> Result<usize, String> {
    push_from(data_dir, "", evs)
}

/// [`push`], remembering which paired computer sent the events (the shell asks the computer's trust level when a card comes up).
pub fn push_from(data_dir: &Path, computer: &str, evs: &[InputEv]) -> Result<usize, String> {
    for e in evs {
        validate(e)?;
    }
    let mut h = hand();
    let q = h.queue.entry(data_dir.to_path_buf()).or_default();
    if q.len() + evs.len() > MAX_QUEUE {
        return Err("the shell has not caught up with the events already sent: slow down".into());
    }
    q.extend(evs.iter().cloned());
    h.senders.entry(data_dir.to_path_buf()).or_default().extend(evs.iter().map(|_| computer.to_string()));
    Ok(evs.len())
}

/// The shell side: everything queued since last time.
pub fn take(data_dir: &Path) -> Vec<InputEv> {
    take_from(data_dir).into_iter().map(|(e, _)| e).collect()
}

/// [`take`] with the paired computer that sent each event (empty: not known).
pub fn take_from(data_dir: &Path) -> Vec<(InputEv, String)> {
    let mut h = hand();
    let evs = h.queue.remove(data_dir).unwrap_or_default();
    let mut who = h.senders.remove(data_dir).unwrap_or_default();
    who.resize(evs.len(), String::new());
    evs.into_iter().zip(who).collect()
}

/// The shell side: does a password field have focus right now?
pub fn set_secret_focus(data_dir: &Path, on: bool) {
    hand().secret.insert(data_dir.to_path_buf(), on);
}

pub fn secret_focus(data_dir: &Path) -> bool {
    hand().secret.get(data_dir).copied().unwrap_or(false)
}

/// What a paired computer is told when its input meets an approval card.
pub use iyakki_shared::devmode::input::APPROVAL_SENTENCE;

/// The shell side: is an approval card (dev ask, power card, permission ask) up right now?
pub fn set_approval_card(data_dir: &Path, on: bool) {
    hand().approval.insert(data_dir.to_path_buf(), on);
}

pub fn approval_card(data_dir: &Path) -> bool {
    hand().approval.get(data_dir).copied().unwrap_or(false)
}
