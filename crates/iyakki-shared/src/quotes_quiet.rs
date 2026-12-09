//! F-SDK-9999h: quiet hours for the morning brief read aloud (D-QUIETHOURS-1).
//!
//! A per-person window (start and end time of day, may cross midnight), OFF by default. Inside the window the brief is still made and shown (inbox
//! and Home card) but is not spoken. A window whose start equals its end is off. The core's speech call is the one place that asks [`Setting::quiet_at`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::quotes_brief::{parse_time, time_text};

/// The words the card line and the tool say when the brief was kept quiet.
pub const QUIET_LINE: &str = "Quiet hours: the brief was not read aloud.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Setting {
    /// Minutes after midnight the quiet window starts and ends.
    pub from: u32,
    pub to: u32,
    pub on: bool,
}

impl Setting {
    pub fn path(data: &Path, user: &str) -> PathBuf {
        let who: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        data.join(format!("stock-quiet-{who}.json"))
    }

    pub fn load(data: &Path, user: &str) -> Setting {
        std::fs::read_to_string(Setting::path(data, user)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, data: &Path, user: &str) -> Result<(), String> {
        iyakki_schema::write_atomic(&Setting::path(data, user), serde_json::to_string(self).map_err(|e| e.to_string())?.as_bytes(), 0o600)
    }

    /// Is `minute` (of the person's local day) inside the window? Off, or start == end, is never quiet; a window may cross midnight.
    pub fn quiet_at(&self, minute: u32) -> bool {
        if !self.on || self.from == self.to {
            return false;
        }
        let m = minute % 1440;
        if self.from < self.to { m >= self.from && m < self.to } else { m >= self.from || m < self.to }
    }

    /// One short line for the status and the card.
    pub fn words(&self) -> String {
        match (self.on, self.from == self.to) {
            (false, _) => "Quiet hours: off".into(),
            (true, true) => "Quiet hours: off (start and end are the same)".into(),
            _ => format!("Quiet hours: {} to {}", time_text(self.from), time_text(self.to)),
        }
    }
}

/// Keep a window: both times must be `HH:MM` (refused in words otherwise). `on` false keeps the times and switches the window off.
pub fn set(data: &Path, user: &str, from: Option<&str>, to: Option<&str>, on: Option<bool>) -> Result<Setting, String> {
    let mut s = Setting::load(data, user);
    if let Some(f) = from {
        s.from = parse_time(f).map_err(|e| format!("Quiet hours start: {e}"))?;
    }
    if let Some(t) = to {
        s.to = parse_time(t).map_err(|e| format!("Quiet hours end: {e}"))?;
    }
    if let Some(o) = on {
        s.on = o;
    }
    s.save(data, user)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(from: u32, to: u32) -> Setting {
        Setting { from, to, on: true }
    }

    #[test]
    fn off_by_default_and_a_window_with_equal_ends_is_off() {
        assert!(!Setting::default().quiet_at(0));
        assert!(!win(600, 600).quiet_at(600));
        assert_eq!(win(600, 600).words(), "Quiet hours: off (start and end are the same)");
        assert!(!Setting { from: 60, to: 120, on: false }.quiet_at(90));
    }

    #[test]
    fn a_same_day_window_and_a_window_across_midnight() {
        let day = win(9 * 60, 17 * 60);
        assert!(day.quiet_at(9 * 60) && day.quiet_at(16 * 60 + 59));
        assert!(!day.quiet_at(17 * 60) && !day.quiet_at(8 * 60 + 59));
        let night = win(22 * 60, 7 * 60);
        assert!(night.quiet_at(23 * 60) && night.quiet_at(0) && night.quiet_at(6 * 60 + 59) && night.quiet_at(22 * 60));
        assert!(!night.quiet_at(7 * 60) && !night.quiet_at(12 * 60) && !night.quiet_at(21 * 60 + 59));
        assert_eq!(night.words(), "Quiet hours: 22:00 to 07:00");
    }

    #[test]
    fn set_keeps_a_window_refuses_a_bad_time_in_words_and_changes_nothing() {
        let d = std::env::temp_dir().join(format!("quiet-set-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = set(&d, "ada", Some("22:00"), Some("07:00"), Some(true)).unwrap();
        assert!(s.on && s.quiet_at(23 * 60));
        assert_eq!(Setting::load(&d, "ada"), s);
        let e = set(&d, "ada", Some("25:00"), None, None).unwrap_err();
        assert!(e.contains("start") && e.contains("07:30"), "{e}");
        assert!(set(&d, "ada", None, Some("soon"), None).unwrap_err().contains("end"));
        assert_eq!(Setting::load(&d, "ada"), s, "a refused time changes nothing");
        assert!(!Setting::load(&d, "bob").on, "per person");
        let _ = std::fs::remove_dir_all(&d);
    }
}
