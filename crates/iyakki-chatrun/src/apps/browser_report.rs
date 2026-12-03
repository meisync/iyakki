//! Browser developer tools: "report a broken site" (key `!`). It writes one line to a file on this computer, for the person (or an
//! administrator, or the assistant) to look at later; nothing is sent anywhere. A line holds the time, the host (never the path or
//! the query), the status, whether scripts were allowed for the site, which engine drew the page and up to 20 of the page's notes
//! (script errors and blocked things) with query strings and fragments cut off. The file keeps the last 100 lines.

use std::path::{Path, PathBuf};

pub const KEEP: usize = 100;
pub const MAX_NOTES: usize = 20;
pub const MAX_NOTE_CHARS: usize = 200;

/// The file of one person's reports.
pub fn file_for(dir: &Path, user: &str) -> PathBuf {
    let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    dir.join(format!("browser-reports-{safe}.jsonl"))
}

/// Cut `?query` and `#fragment` off every address-looking word of a note, so a token in a URL is not kept.
pub fn scrub(note: &str) -> String {
    let words: Vec<String> = note
        .split(' ')
        .map(|w| if w.contains("://") { w.split(['?', '#']).next().unwrap_or("").to_string() } else { w.to_string() })
        .collect();
    let s = words.join(" ");
    s.chars().take(MAX_NOTE_CHARS).collect()
}

/// One report line (JSON, no newline inside).
pub fn line(at: i64, host: &str, status: u16, scripts: bool, engine: &str, notes: &[String]) -> String {
    let notes: Vec<String> = notes.iter().take(MAX_NOTES).map(|n| scrub(n)).collect();
    serde_json::json!({"at": at, "host": host, "status": status, "scripts": scripts, "engine": engine, "notes": notes}).to_string()
}

/// Append a line; only the last [`KEEP`] lines stay. Returns the number of lines kept.
pub fn append(path: &Path, line: &str) -> Result<usize, String> {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.trim().is_empty()).collect();
    lines.push(line);
    let from = lines.len().saturating_sub(KEEP);
    let mut out = lines[from..].join("\n");
    out.push('\n');
    std::fs::write(path, out).map_err(|e| format!("could not save the report: {e}"))?;
    Ok(lines.len() - from)
}

