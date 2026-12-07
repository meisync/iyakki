//! What the shell knows about the touch screens it found, in plain words (F-CORE-TOUCHFACTS, KI-4045).
//!
//! A touch screen that does not work was, until now, a guess: nobody could say whether the shell opened the device at all, which display it
//! was given, or whether a single finger event ever arrived. The shell (the input thread, [`crate::touchmap`]) counts what it sees and
//! publishes a small report file; `dev info` and Settings, Keyboard read it back. Read-only: nothing here changes a device.
//!
//! The pure parts live here (bus kind, names, the report, its file, the lines of text) so a test needs no device.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// The report file the shell writes and `dev info` reads (the `/run` folder of the UI socket).
pub const FACTS_FILE: &str = "/run/iyakki/ui/touch-devices.json";

/// One touch device the shell opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TouchFact {
    /// The name the kernel gives it, `ELAN2513:00 04F3:42B4`.
    pub name: String,
    /// `04f3:42b4`.
    pub id: String,
    /// `USB`, `I2C` or `other`.
    pub bus: String,
    /// The display it is mapped to (`None`: no display owns it).
    pub display: Option<String>,
    /// Why that display (`auto: built-in panel`, `saved choice`).
    pub how: String,
    /// Input events read from it since the shell opened it.
    pub events: u64,
    /// When the shell opened it (seconds since 1970).
    pub opened_unix: u64,
    /// When the last event arrived (`None`: none yet).
    pub last_event_unix: Option<u64>,
}

/// The whole report: written by the shell at `written_unix`, with every touch device it has open (none: it found no touch device).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TouchReport {
    pub written_unix: u64,
    pub devices: Vec<TouchFact>,
    /// Input nodes the shell could not open, with the error (step 1 of a touch screen that does nothing). Older reports have none.
    #[serde(default)]
    pub problems: Vec<String>,
}

/// Seconds since 1970 now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The bus a touch device hangs on, from its USB flag and the port path of its key (`id@phys`): the kernel names an I2C panel's port
/// `i2c-ELAN2513:00`, a USB one `usb-0000:00:14.0-3.3/input0`.
pub fn bus_kind(usb: bool, key: &str) -> &'static str {
    let phys = key.split_once('@').map_or("", |k| k.1).to_ascii_lowercase();
    if usb || phys.starts_with("usb-") {
        "USB"
    } else if phys.starts_with("i2c") || phys.contains("i2c-") {
        "I2C"
    } else {
        "other"
    }
}

/// `ELAN2513:00 04F3:42B4` becomes `ELAN2513`: without the instance and the trailing `vendor:product` the kernel adds.
pub fn short_name(name: &str) -> String {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.len() > 1 && words.last().is_some_and(|w| w.len() == 9 && w.as_bytes()[4] == b':' && w.bytes().all(|b| b == b':' || b.is_ascii_hexdigit())) {
        words.pop();
    }
    let joined = words.join(" ");
    match joined.rsplit_once(':') {
        Some((a, b)) if !a.is_empty() && b.len() == 2 && b.bytes().all(|c| c.is_ascii_digit()) => a.to_string(),
        _ => joined,
    }
}

/// Keep the report: written beside the file first, then moved over it, so a reader never sees half of it.
pub fn write(path: &Path, r: &TouchReport) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string(r).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The report of the shell, `None` when there is no file (the shell never wrote one) or it cannot be read.
pub fn read(path: &Path) -> Option<TouchReport> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn age(now: u64, then: u64) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h", s / 3600),
    }
}

/// The text `dev info` shows: one line per device, or one plain line saying why there is none. `None`: the shell wrote no report.
pub fn lines(r: Option<&TouchReport>, now: u64) -> Vec<String> {
    let Some(r) = r else {
        return vec!["no report from the shell (it is not running, or it is too old to publish one)".into()];
    };
    let mut out: Vec<String> = if r.devices.is_empty() {
        vec![format!("no touch device found by the shell (report {} old)", age(now, r.written_unix))]
    } else {
        r.devices
            .iter()
            .map(|d| {
                let mut line = format!(
                    "{} {} ({}) -> {} ({}) · {} events in {} · last event {}",
                    d.id,
                    d.name,
                    d.bus,
                    d.display.as_deref().unwrap_or("no display"),
                    d.how,
                    d.events,
                    age(now, d.opened_unix),
                    d.last_event_unix.map_or("never".to_string(), |t| format!("{} ago", age(now, t))),
                );
                if d.events == 0 {
                    line.push_str(" · opened, but no event has arrived (the kernel driver sends nothing: touch the screen and look again)");
                } else if d.display.is_none() {
                    line.push_str(" · events arrive but no display owns this device: they are dropped");
                }
                line
            })
            .collect()
    };
    out.extend(r.problems.iter().cloned());
    out
}

/// The same facts as data for `GET /v1/dev/info` (`found`: false when the shell found none, `reported`: false when it wrote no report).
pub fn to_json(r: Option<&TouchReport>, now: u64) -> serde_json::Value {
    let devices: Vec<serde_json::Value> = r
        .map(|r| r.devices.iter().map(|d| serde_json::json!({ "name": d.name, "id": d.id, "bus": d.bus, "display": d.display, "how": d.how, "events": d.events, "opened_secs_ago": now.saturating_sub(d.opened_unix), "last_event_secs_ago": d.last_event_unix.map(|t| now.saturating_sub(t)) })).collect())
        .unwrap_or_default();
    serde_json::json!({ "reported": r.is_some(), "found": !devices.is_empty(), "devices": devices, "problems": r.map(|r| r.problems.clone()).unwrap_or_default(), "lines": lines(r, now) })
}

/// The `Touch screen:` line of Settings, Keyboard. `usb_panels` are the USB panels the core lists; the shell's report adds the built-in
/// (I2C or other) ones, which no USB listing can know.
pub fn settings_line(usb_panels: &[String], r: Option<&TouchReport>) -> String {
    let built_in: Vec<String> = r
        .map(|r| r.devices.iter().filter(|d| d.bus != "USB").map(|d| format!("built-in {} ({}), mapped to {}", short_name(&d.name), d.bus, d.display.as_deref().unwrap_or("no display"))).collect())
        .unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    if !usb_panels.is_empty() {
        parts.push(format!("{} found ({}). Touch not working right now? Click Probe touch screen: it switches the screen's USB device off and on", usb_panels.len(), usb_panels.join(", ")));
    }
    parts.extend(built_in);
    if parts.is_empty() {
        return match r {
            Some(r) if r.devices.is_empty() => "none: the shell found no touch device (USB or built-in)".into(),
            Some(_) => "the shell opened a touch device (see Settings, Displays)".into(),
            None => "no USB touch screen listed; the shell has not reported a built-in one".into(),
        };
    }
    parts.join("; ")
}

#[cfg(test)]
#[path = "touchfacts_tests.rs"]
mod tests;
