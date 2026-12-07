//! F-SDK-9997: a download card. A link whose answer is a file (not a page) is not shown and not opened: the frame keeps the file's ADDRESS and describes it
//! (host, file name, size, type, never the content). Only a yes of the person fetches it again, through the same checks as a page (the host rule at every hop,
//! the one resolution of the load, the frame's own cookies), and hands the bytes to the environment, which saves them into the person's Downloads folder through
//! the core. The frame never opens or runs the file. The audit line holds the host and the size only (no file name, no address, no query).

use iyakki_web::Url;
use serde::{Deserialize, Serialize};

/// The most a frame passes on as a download (the transport reads 12 MB at most; a larger answer would be an error there).
pub const MAX_DOWNLOAD_BYTES: usize = 12 << 20;
/// The longest file name kept.
const MAX_NAME_CHARS: usize = 100;

/// What the person is asked: names and sizes only, never a byte of the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadCard {
    pub card: String,
    pub host: String,
    pub file_name: String,
    pub content_type: String,
    pub bytes: usize,
}

/// A file that was saved: its name, where (relative to the person's home) and how many bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub file_name: String,
    pub path: String,
    pub bytes: usize,
}

/// The one file that waits for a yes in a frame.
pub(crate) struct PendingDownload {
    pub card: String,
    pub url: Url,
    pub file_name: String,
    pub content_type: String,
    pub bytes: usize,
}

impl PendingDownload {
    pub fn card(&self) -> DownloadCard {
        DownloadCard { card: self.card.clone(), host: self.url.host.clone(), file_name: self.file_name.clone(), content_type: self.content_type.clone(), bytes: self.bytes }
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'_'));
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The file name a person's folder gets: the last part of the address path, decoded, without any separator, control character or character a system
/// refuses, without leading dots (no hidden file, no `..`), at most 100 characters (the ending kept). Empty becomes `download`.
pub fn safe_name(url: &Url) -> String {
    let last = url.path.rsplit('/').next().unwrap_or("");
    let decoded = percent_decode(last);
    let cleaned: String = decoded.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c) && *c != '\u{202e}').collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return "download".into();
    }
    if cleaned.chars().count() <= MAX_NAME_CHARS {
        return cleaned;
    }
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((s, e)) if e.chars().count() <= 10 && !e.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (cleaned.clone(), String::new()),
    };
    let keep = MAX_NAME_CHARS.saturating_sub(ext.chars().count());
    format!("{}{}", stem.chars().take(keep).collect::<String>(), ext)
}
