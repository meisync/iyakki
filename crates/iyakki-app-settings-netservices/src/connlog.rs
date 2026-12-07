//! F-SDK-6301: the connection log of an SSH tunnel or a VPN profile, as the two pages show it under the chosen row: the last [`LOG_LINES`] lines the
//! port serves, each passed through [`redact_line`] first, with a "Copy log" button (it copies exactly what is shown) and a "Read the log again" button.
//!
//! The port must never serve a key or a password; the masking here is the second guard, so a line that slips through still does not reach the screen,
//! the clipboard or a screen reader. A log the core did not serve (`None`) says so and is never shown as "no lines" (the rule of F-SDK-7498).

use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};

/// How many of the newest lines are shown and copied.
pub const LOG_LINES: usize = 20;
/// What a masked value becomes.
pub const HIDDEN: &str = "[hidden]";
/// What a line with a private key block becomes (the whole line goes).
pub const HIDDEN_LINE: &str = "[a line with a private key is hidden]";
/// The words of a log the core did not serve.
pub const NOT_SERVED: &str = "Cannot read this log from the core. This does not mean there are no lines: read it again.";
/// The words of a served log without lines.
pub const EMPTY: &str = "No log lines yet.";

/// The names whose value is a secret, longest first so `password` wins over `pass`. Matched at word boundaries, any letter case.
const SECRET_NAMES: [&str; 15] = ["authorization", "preshared_key", "presharedkey", "private_key", "privatekey", "password", "passwd", "api_key", "apikey", "secret", "bearer", "token", "pass", "psk", "pw"];

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Where a value ends: a space or a character that separates fields.
fn is_stop(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b',' | b';' | b'&' | b'"' | b'\'')
}

/// A WireGuard key shape: 44 base64 characters ending in `=` (a private, public or preshared key; all three are hidden, a public key is no loss).
fn is_key_shape(w: &str) -> bool {
    w.len() == 44 && w.ends_with('=') && w.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// One log line with every secret masked:
/// - a line that mentions a PRIVATE KEY block is replaced whole by [`HIDDEN_LINE`];
/// - the value after a secret name and `=` or `:` (`password=x`, `token: x`, `PrivateKey = x`) becomes [`HIDDEN`]; `Authorization:` hides the rest
///   of the line (its scheme and its credentials), `Bearer x` hides the next word;
/// - a word shaped like a WireGuard key becomes [`HIDDEN`].
pub fn redact_line(line: &str) -> String {
    let low = line.to_ascii_lowercase();
    if low.contains("private key") {
        return HIDDEN_LINE.to_string();
    }
    // `low` has the same bytes as `line` outside ASCII letters, so every index below is a char boundary of both
    let b = low.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        let at_start = i == 0 || !is_word(b[i - 1]);
        let name = if at_start { SECRET_NAMES.iter().find(|k| low[i..].starts_with(**k) && !b.get(i + k.len()).is_some_and(|c| is_word(*c))) } else { None };
        if let Some(k) = name {
            let after = i + k.len();
            let mut p = after;
            while p < b.len() && b[p] == b' ' {
                p += 1;
            }
            let sep = p < b.len() && (b[p] == b'=' || b[p] == b':');
            if sep || (*k == "bearer" && p > after) {
                if sep {
                    p += 1;
                    while p < b.len() && b[p] == b' ' {
                        p += 1;
                    }
                }
                let end = if *k == "authorization" {
                    b.len()
                } else {
                    let mut e = p;
                    while e < b.len() && !is_stop(b[e]) {
                        e += 1;
                    }
                    e
                };
                if end > p {
                    out.push_str(&line[i..p]);
                    out.push_str(HIDDEN);
                    i = end;
                    continue;
                }
            }
            out.push_str(&line[i..after]);
            i = after;
            continue;
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out.split(' ').map(|w| if is_key_shape(w) { HIDDEN } else { w }).collect::<Vec<_>>().join(" ")
}

/// The lines the page shows and copies: the newest [`LOG_LINES`], masked, oldest first.
pub fn shown(log: &[String]) -> Vec<String> {
    log[log.len().saturating_sub(LOG_LINES)..].iter().map(|l| redact_line(l)).collect()
}

/// The answer of "Read the log again": `(ok, sentence)`.
pub fn reread_sentence(log: &Option<Vec<String>>) -> (bool, String) {
    match log {
        None => (false, "The core still did not answer: the log cannot be read now.".into()),
        Some(l) => (true, format!("The log is read again ({} line{}).", l.len(), if l.len() == 1 { "" } else { "s" })),
    }
}

/// Draw the log section at `y`; `copy` and `again` are the actions of "Copy log" and "Read the log again". Returns the y below it.
#[allow(clippy::too_many_arguments)]
pub fn draw(c: &mut dyn Canvas, ink: Ink, y: f32, w: f32, log: &Option<Vec<String>>, copy: u32, again: u32) -> f32 {
    let mut y = ink.section(c, 0.0, y, w, &format!("Connection log (the last {LOG_LINES} lines)"));
    match log {
        None => {
            y = ink.para(c, 0.0, y, w, NOT_SERVED, TypeRole::Small, Tone::Bad, TextStyle::Regular);
            ink.buttons(c, 0.0, y, w, &[("Read the log again".into(), again, false)])
        }
        Some(l) if l.is_empty() => {
            y = ink.para(c, 0.0, y, w, EMPTY, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            ink.buttons(c, 0.0, y, w, &[("Read the log again".into(), again, false)])
        }
        Some(l) => {
            for line in shown(l) {
                y = ink.para(c, 0.0, y, w, &line, TypeRole::Small, Tone::Text, TextStyle::Regular);
            }
            ink.buttons(c, 0.0, y, w, &[("Copy log".into(), copy, false), ("Read the log again".into(), again, false)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_after_a_secret_name_is_hidden_in_every_spelling() {
        assert_eq!(redact_line("auth: password=hunter2 sent"), "auth: password=[hidden] sent");
        assert_eq!(redact_line("Token: abc.def.ghi"), "Token: [hidden]");
        assert_eq!(redact_line("PrivateKey = yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk="), "PrivateKey = [hidden]");
        assert_eq!(redact_line("url?user=a&pass=b&x=1"), "url?user=a&pass=[hidden]&x=1");
        assert_eq!(redact_line("Authorization: Bearer abc123"), "Authorization: [hidden]");
        assert_eq!(redact_line("sent bearer abc123 ok"), "sent bearer [hidden] ok");
    }

    #[test]
    fn ordinary_words_are_kept() {
        for l in ["passed the handshake", "connected 5 min via bastion.example.org", "password accepted", "key work-key loaded", "compass: north"] {
            assert_eq!(redact_line(l), l);
        }
    }

    #[test]
    fn a_key_shape_and_a_private_key_block_are_hidden() {
        assert_eq!(redact_line("peer yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk= up"), "peer [hidden] up");
        assert_eq!(redact_line("-----BEGIN OPENSSH PRIVATE KEY-----"), HIDDEN_LINE);
    }

    #[test]
    fn only_the_newest_lines_are_shown() {
        let log: Vec<String> = (1..=25).map(|n| format!("l{n}")).collect();
        let s = shown(&log);
        assert_eq!(s.len(), LOG_LINES);
        assert_eq!(s.first().map(String::as_str), Some("l6"));
        assert_eq!(s.last().map(String::as_str), Some("l25"));
        assert_eq!(shown(&["one".to_string()]), vec!["one".to_string()]);
    }
}
