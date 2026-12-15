//! The phone book of the Bluetooth Phone Book Access Profile (PBAP 1.2): vCard 2.1 and 3.0 text read into names and numbers, to put a name to a
//! number. Pure text, no socket. Names come from outside, so control characters are removed and the list is capped; the text of a vCard is never
//! acted on.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.

/// The PBAP Target UUID (796135f0-f0c5-11d8-0966-0800200c9a66).
pub const PBAP_TARGET: [u8; 16] = [0x79, 0x61, 0x35, 0xf0, 0xf0, 0xc5, 0x11, 0xd8, 0x09, 0x66, 0x08, 0x00, 0x20, 0x0c, 0x9a, 0x66];
/// Most contacts kept.
pub const MAX_CONTACTS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    /// Digits and a leading plus only.
    pub numbers: Vec<String>,
}

fn clean_name(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string()
}

fn clean_number(s: &str) -> String {
    s.chars().enumerate().filter(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '+')).map(|(_, c)| c).collect::<String>()
}

pub fn parse_vcards(text: &str) -> Vec<Contact> {
    // unfold: a line that starts with a space or a tab continues the one before (the single space of the fold is dropped)
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines() {
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            let last = lines.last_mut().unwrap();
            last.push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    let mut out = Vec::new();
    let (mut fname, mut nfield, mut numbers) = (String::new(), String::new(), Vec::new());
    let mut inside = false;
    for l in lines {
        let up = l.trim().to_ascii_uppercase();
        if up == "BEGIN:VCARD" {
            inside = true;
            fname.clear();
            nfield.clear();
            numbers.clear();
        } else if up == "END:VCARD" {
            if inside && !numbers.is_empty() {
                let name = if !fname.is_empty() { fname.clone() } else { nfield.clone() };
                out.push(Contact { name, numbers: numbers.clone() });
                if out.len() >= MAX_CONTACTS {
                    break;
                }
            }
            inside = false;
        } else if inside {
            let Some((k, v)) = l.split_once(':') else { continue };
            let key = k.split(';').next().unwrap_or("").trim().to_ascii_uppercase();
            match key.as_str() {
                "FN" => fname = clean_name(v),
                "N" => {
                    let p: Vec<&str> = v.split(';').collect();
                    let first = p.get(1).copied().unwrap_or("");
                    let last = p.first().copied().unwrap_or("");
                    nfield = clean_name(&format!("{first} {last}"));
                }
                "TEL" => {
                    let n = clean_number(v.trim());
                    if n.len() >= 3 && numbers.len() < 8 {
                        numbers.push(n);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The name for a number: the last nine digits are compared, so `0151...` and `+49151...` meet.
pub fn name_of(contacts: &[Contact], number: &str) -> Option<String> {
    let tail = |n: &str| -> String {
        let d: String = n.chars().filter(char::is_ascii_digit).collect();
        d[d.len().saturating_sub(9)..].to_string()
    };
    let want = tail(number);
    if want.len() < 5 {
        return None;
    }
    contacts.iter().find(|c| c.numbers.iter().any(|n| tail(n) == want)).map(|c| c.name.clone())
}

#[cfg(test)]
#[path = "pbap_tests.rs"]
mod tests;
