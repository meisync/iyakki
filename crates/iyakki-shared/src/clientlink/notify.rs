//! The computer's say over a phone's background watching (F-MOB-124): a phone that holds the Mobile view's read scope may ask to be told when an agent
//! waits for the person (`mobile.watch`); the person at the computer can MUTE that for one device without taking the Mobile view away. The default is
//! not muted. A device id only is kept (file `<data>/client/notify-muted.json`, mode 0600), never a title or a word of work. A mute counts from the
//! device's next look (the session asks at every look) and an ended device's mute is dropped with it.

use super::{folder, lock, write_private};
use std::path::Path;

const MAX_ROWS: usize = 256;

fn read(data: &Path) -> Vec<String> {
    std::fs::read_to_string(folder(data).join("notify-muted.json")).ok().and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok()).unwrap_or_default()
}

/// Is background watching switched off for this device on the computer?
pub fn muted(data: &Path, device: &str) -> bool {
    read(data).iter().any(|d| d == device)
}

/// Mute (`true`) or allow (`false`) the device's background watching. Fails closed: a mute that could not be written is an error.
pub fn set_muted(data: &Path, device: &str, muted: bool) -> Result<(), String> {
    if device.is_empty() || device.len() > 64 || !device.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("that is not a device number".into());
    }
    let _g = lock(data);
    let mut rows = read(data);
    rows.retain(|d| d != device);
    if muted {
        rows.push(device.to_string());
        if rows.len() > MAX_ROWS {
            rows.remove(0);
        }
    }
    write_private(&folder(data).join("notify-muted.json"), serde_json::to_string(&rows).unwrap_or_default().as_bytes())
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
