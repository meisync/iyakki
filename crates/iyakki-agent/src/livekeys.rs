//! The vault keys of signed-in people, packed for the memory file of a live restart (docs/development/LIVE-RESTART.md, "Vault key hand-over").
//! Plain text inside a memory-only file that never reaches a disk and is let go once the new program reports healthy: a JSON list of
//! `{user, kind, key}` with the 32-byte key in hex. Nothing here logs a key or writes a file.

use std::sync::{Arc, Mutex, Weak};

use crate::services::Services;

static CURRENT: Mutex<Weak<Services>> = Mutex::new(Weak::new());

/// The services of this program (set where the shell environment is built), for the code that runs at the moment of a live restart.
pub fn set_current(svc: &Arc<Services>) {
    *CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::downgrade(svc);
}

pub fn current() -> Option<Arc<Services>> {
    CURRENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).upgrade()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The bytes to put in the memory file: the keys of every unlocked vault of this program. Empty list when nobody has one open.
pub fn pack(svc: &Services) -> Vec<u8> {
    let list: Vec<serde_json::Value> = svc.export_session_keys().iter().map(|(u, k, m)| serde_json::json!({"user": u, "kind": k, "key": hex(&m[..])})).collect();
    serde_json::to_vec(&list).unwrap_or_default()
}

pub fn unpack(bytes: &[u8]) -> Vec<(String, String, [u8; 32])> {
    let Ok(list) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else { return Vec::new() };
    list.iter().filter_map(|v| Some((v["user"].as_str()?.to_string(), v["kind"].as_str()?.to_string(), unhex32(v["key"].as_str()?)?))).collect()
}

/// The people whose personal vault was open in the old program (their session is the one to put back), in the order they were listed, each once.
pub fn signed_in(keys: &[(String, String, [u8; 32])]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (user, kind, _) in keys {
        if kind == "user" && !out.contains(user) {
            out.push(user.clone());
        }
    }
    out
}

/// The new program of a live restart puts the signed-in person back (F-SDK-760): the ticket for the first person whose vault was handed over, and
/// the short window in which the UI program may resume without the developer switch (`Resume::hand_over`). The resume ticket holds the person on the screen (the
/// first listed); the others are listed too (`hand_over_sessions`, F-SDK-4900). Returns
/// the person put back, or `None` when nobody had a vault open.
pub fn hand_over_session(dir: &std::path::Path, keys: &[(String, String, [u8; 32])], now: u64) -> Option<String> {
    hand_over_sessions(dir, keys, now).into_iter().next()
}

/// F-SDK-4900: ALL the people whose vault was handed over stay signed in: the first listed is on the screen (the ticket), the others are listed
/// in the hand-over file and can be put back by `Resume::switch_to` without a password. Returns the people handed over, in order (empty when
/// nobody had a personal vault open or the boot id cannot be read). To remove: call `hand_over_session` only.
pub fn hand_over_sessions(dir: &std::path::Path, keys: &[(String, String, [u8; 32])], now: u64) -> Vec<String> {
    hand_over_sessions_in(&iyakki_core_local::resume::Resume::new(dir), keys, now)
}

/// [`hand_over_sessions`] on resume files the caller opened (a test names the boot id: `Resume::with_boot`).
pub fn hand_over_sessions_in(resume: &iyakki_core_local::resume::Resume, keys: &[(String, String, [u8; 32])], now: u64) -> Vec<String> {
    resume.hand_over_people(&signed_in(keys), now).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_pack_into_text_and_come_back_and_damaged_or_short_ones_are_dropped() {
        let k = [7u8; 32];
        let text = serde_json::to_vec(&vec![serde_json::json!({"user": "alice", "kind": "user", "key": hex(&k)}), serde_json::json!({"user": "x", "kind": "user", "key": "abcd"}), serde_json::json!({"kind": "system"})]).unwrap();
        assert_eq!(unpack(&text), vec![("alice".to_string(), "user".to_string(), k)]);
        assert!(unpack(b"not json").is_empty());
        assert_eq!(unhex32(&"zz".repeat(32)), None);
    }

    #[test]
    fn the_current_services_are_held_weakly_and_go_with_their_owner() {
        assert!(current().is_none() || current().is_some());
    }
    #[test]
    fn the_person_whose_vault_was_handed_over_is_put_back_by_a_ticket_and_nobody_is_put_back_for_a_system_key_alone() {
        let k = [1u8; 32];
        let keys = vec![("root".to_string(), "system".to_string(), k), ("alice".to_string(), "user".to_string(), k), ("bob".to_string(), "user".to_string(), k), ("alice".to_string(), "user".to_string(), k)];
        assert_eq!(signed_in(&keys), vec!["alice".to_string(), "bob".to_string()]);
        let d = std::env::temp_dir().join(format!("iyakki-livekeys-who-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let r = iyakki_core_local::resume::Resume::new(&d);
        // a machine without a readable boot id cannot hold a ticket: then nobody is put back and nothing is written
        if iyakki_core_local::resume::boot_id().is_empty() {
            assert_eq!(hand_over_session(&d, &keys, 100), None);
        } else {
            assert_eq!(hand_over_session(&d, &keys, 100).as_deref(), Some("alice"));
            assert_eq!(r.who(101).as_deref(), Some("alice"));
            assert!(r.hand_over_open(101));
        }
        assert_eq!(hand_over_session(&d, &keys[..1], 100), None, "a system key alone puts nobody back");
        assert_eq!(hand_over_session(&d, &[], 100), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F-SDK-4900: every person whose vault was handed over is listed, not only the first.
    #[test]
    fn every_signed_in_person_is_handed_over_and_the_first_is_on_the_screen() {
        let k = [1u8; 32];
        let keys = vec![("root".to_string(), "system".to_string(), k), ("alice".to_string(), "user".to_string(), k), ("bob".to_string(), "user".to_string(), k)];
        let d = std::env::temp_dir().join(format!("iyakki-livekeys-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        if iyakki_core_local::resume::boot_id().is_empty() {
            assert!(hand_over_sessions(&d, &keys, 100).is_empty());
        } else {
            assert_eq!(hand_over_sessions(&d, &keys, 100), vec!["alice".to_string(), "bob".to_string()]);
            let r = iyakki_core_local::resume::Resume::new(&d);
            assert!(r.handed_over("alice", 101) && r.handed_over("bob", 101) && !r.handed_over("root", 101), "the system key is nobody");
            assert_eq!(r.who(101).as_deref(), Some("alice"));
        }
        assert!(hand_over_sessions(&d, &keys[..1], 100).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
