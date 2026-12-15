//! KI-6077: a nesting-depth guard in front of every network door that parses untrusted JSON.
//!
//! A text that nests arrays or objects hundreds of thousands deep can overflow the stack in a recursive parser or in the drop of the
//! value it builds (RUSTSEC-2026-0650), and a stack overflow in the core ends the process. The scan here is a loop, not a recursion:
//! it reads the bytes once, skips what is inside strings, counts `[` and `{` and refuses past [`MAX_JSON_DEPTH`]. Only a text that
//! passes is handed to serde_json.

use serde::de::DeserializeOwned;

/// The deepest nesting a network door accepts. Real messages here nest fewer than ten levels.
pub const MAX_JSON_DEPTH: usize = 64;

/// The one plain sentence shown (or returned) when a text is refused.
pub const REFUSED_SENTENCE: &str = "That text is nested too deeply to be read safely, so it was refused.";

/// True when the text nests no deeper than `max` levels. Never recurses; strings and escapes are skipped.
pub fn depth_within(bytes: &[u8], max: usize) -> bool {
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for &b in bytes {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > max {
                    return false;
                }
            }
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}

/// The audit line for a refusal at `door` (also printed by [`parse`]).
pub fn audit_line(door: &str, len: usize) -> String {
    format!("iyakki-audit: json-too-deep door={door} bytes={len} limit={MAX_JSON_DEPTH}")
}

/// Parse untrusted JSON from the network: refuse too-deep text (audit line on stderr, the plain sentence as the error), else serde_json.
pub fn parse<T: DeserializeOwned>(door: &str, bytes: &[u8]) -> Result<T, String> {
    if !depth_within(bytes, MAX_JSON_DEPTH) {
        eprintln!("{}", audit_line(door, bytes.len()));
        return Err(REFUSED_SENTENCE.to_string());
    }
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// [`parse`] into a `serde_json::Value`.
pub fn parse_value(door: &str, bytes: &[u8]) -> Result<serde_json::Value, String> {
    parse(door, bytes)
}

/// For tests of the doors: run `f` on a thread with a 128 KiB stack. A recursive parse of a payload nested 100000 deep overflows it and
/// kills the test process, so a passing test proves the door refuses the text before anything recurses.
pub fn on_small_stack<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::Builder::new().stack_size(128 * 1024).spawn(f).unwrap().join().unwrap()
}

/// A payload nested `n` levels deep (arrays), for the tests of the doors.
pub fn deep_array(n: usize) -> Vec<u8> {
    let mut v = vec![b'['; n];
    v.extend(std::iter::repeat_n(b']', n));
    v
}

/// A payload nested `n` levels deep (objects), for the tests of the doors.
pub fn deep_object(n: usize) -> Vec<u8> {
    let mut v = Vec::new();
    for _ in 0..n {
        v.extend_from_slice(b"{\"a\":");
    }
    v.push(b'1');
    v.extend(std::iter::repeat_n(b'}', n));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(n: usize, open: u8, close: u8) -> Vec<u8> {
        let mut v = vec![open; n];
        v.extend(std::iter::repeat_n(close, n));
        v
    }

    #[test]
    fn deep_arrays_are_refused_on_a_small_stack() {
        let t = nested(100_000, b'[', b']');
        assert!(on_small_stack(move || parse_value("test", &t).unwrap_err()).contains("nested too deeply"));
    }

    #[test]
    fn deep_objects_are_refused_on_a_small_stack() {
        let mut t = Vec::new();
        for _ in 0..100_000 {
            t.extend_from_slice(b"{\"a\":");
        }
        t.push(b'1');
        t.extend(std::iter::repeat_n(b'}', 100_000));
        assert!(on_small_stack(move || parse_value("test", &t).is_err()));
    }

    #[test]
    fn ordinary_messages_pass() {
        let v = parse_value("test", br#"{"a":[1,2,{"b":"x"}],"c":null}"#).unwrap();
        assert_eq!(v["a"][2]["b"], "x");
        assert!(depth_within(&nested(MAX_JSON_DEPTH, b'[', b']'), MAX_JSON_DEPTH));
        assert!(!depth_within(&nested(MAX_JSON_DEPTH + 1, b'[', b']'), MAX_JSON_DEPTH));
    }

    #[test]
    fn brackets_inside_strings_do_not_count() {
        let mut t = b"{\"s\":\"".to_vec();
        t.extend(std::iter::repeat_n(b'[', 10_000));
        t.extend_from_slice(b"\\\"[[[\"}");
        assert!(parse_value("test", &t).is_ok());
    }

    #[test]
    fn the_audit_line_names_the_door() {
        assert!(audit_line("remote", 5).contains("door=remote"));
    }
}
