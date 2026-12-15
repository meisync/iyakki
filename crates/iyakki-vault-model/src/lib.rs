//! The vault as a tree, as plain data (owner 2026-12-04: "cloud drive -> google drive -> an array of credentials ... with enable, disable, delete").
//!
//! A vault entry name is a folder path: `/` separates the folders from the entry (`cloud/google-drive/service-account/team-a`). Old flat names
//! are entries at the top level. This crate is pure (no files, no secrets, no OS, no crypto): the name rule, the listing by prefix, the tree rows a
//! page draws (folders with counts, entries with their on/off flag) and the folder suggestions for a path being typed. The real vault
//! (`iyakki_shared::vault`) and the pages (`iyakki-app-settings-account`, the browser front end) use the same code. Nothing here holds a secret value.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Longest whole name, longest part and deepest nesting (a name of 8 parts has 7 folders).
pub const MAX_NAME: usize = 160;
pub const MAX_PART: usize = 64;
pub const MAX_PARTS: usize = 8;

/// The rule of a vault entry name; see `vault::valid_secret_name`. Every part starts with a lowercase letter or digit and then has lowercase letters,
/// digits, `.` `_` `-`; so a part is never empty, `.` or `..`, and nothing can climb out of a folder.
pub fn valid_entry_name(n: &str) -> bool {
    if n.is_empty() || n.len() > MAX_NAME || n.split('/').count() > MAX_PARTS {
        return false;
    }
    n.split('/').all(|p| {
        let mut c = p.chars();
        p.len() <= MAX_PART && c.next().is_some_and(|f| f.is_ascii_lowercase() || f.is_ascii_digit()) && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || matches!(x, '.' | '_' | '-'))
    })
}

/// One entry as the pages see it: the name and whether it is on. Never a value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryInfo {
    pub name: String,
    pub enabled: bool,
}

/// One drawn line of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Folder { path: String, name: String, depth: usize, total: usize, on: usize, open: bool },
    Entry { name: String, leaf: String, depth: usize, enabled: bool },
}

impl Row {
    pub fn depth(&self) -> usize {
        match self {
            Row::Folder { depth, .. } | Row::Entry { depth, .. } => *depth,
        }
    }

    /// A one-line description (used by tests and by the chat tool's answer).
    pub fn describe(&self) -> String {
        match self {
            Row::Folder { path, total, on, open, .. } => format!("folder {path} ({total}, {on} on) {}", if *open { "open" } else { "closed" }),
            Row::Entry { name, enabled, .. } => format!("entry {name} {}", if *enabled { "on" } else { "off" }),
        }
    }
}

/// The names of a vault as a tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    entries: Vec<EntryInfo>,
}

impl Tree {
    pub fn new(mut entries: Vec<EntryInfo>) -> Tree {
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.dedup_by(|a, b| a.name == b.name);
        Tree { entries }
    }

    pub fn entries(&self) -> &[EntryInfo] {
        &self.entries
    }

    /// Split a name into (folder path, entry name): `("cloud/x", "y")` for `cloud/x/y`, `("", "flat")` for a flat name.
    pub fn split(name: &str) -> (&str, &str) {
        name.rsplit_once('/').unwrap_or(("", name))
    }

    /// Every folder path, once, sorted.
    pub fn folders(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for e in &self.entries {
            let (mut dir, _) = Tree::split(&e.name);
            while !dir.is_empty() {
                set.insert(dir.to_string());
                dir = Tree::split(dir).0;
            }
        }
        set.into_iter().collect()
    }

    /// The entries inside a folder, at any depth. `cloud` and `cloud/` both mean the folder `cloud`; the empty prefix is everything. A name that only
    /// starts with the same letters (`cloud-extra/b`) is not inside `cloud`.
    pub fn list_prefix(&self, prefix: &str) -> Vec<EntryInfo> {
        let p = prefix.trim_end_matches('/');
        if p.is_empty() {
            return self.entries.clone();
        }
        let with = format!("{p}/");
        self.entries.iter().filter(|e| e.name.starts_with(&with)).cloned().collect()
    }

    /// (entries inside, how many of them are on).
    pub fn count(&self, folder: &str) -> (usize, usize) {
        let l = self.list_prefix(folder);
        (l.len(), l.iter().filter(|e| e.enabled).count())
    }

    /// The folders that complete a path being typed (a New entry or Move form's suggestion list).
    pub fn suggest(&self, typed: &str) -> Vec<String> {
        let t = typed.trim();
        let bare = t.trim_end_matches('/');
        self.folders().into_iter().filter(|f| f.starts_with(t) || (t.ends_with('/') && f == bare)).collect()
    }

    /// The lines to draw: at each level the folders first, then the entries, each by name. `open` holds the folder paths that are expanded. A
    /// non-empty `filter` (case-insensitive, part of the whole name) keeps only matching entries, opens every folder on the way to a match and counts
    /// only the matches.
    pub fn rows(&self, open: &BTreeSet<String>, filter: &str) -> Vec<Row> {
        let f = filter.trim().to_lowercase();
        let shown = Tree { entries: self.entries.iter().filter(|e| f.is_empty() || e.name.to_lowercase().contains(&f)).cloned().collect() };
        let mut out = Vec::new();
        shown.level("", 0, open, !f.is_empty(), &mut out);
        out
    }

    fn level(&self, dir: &str, depth: usize, open: &BTreeSet<String>, all_open: bool, out: &mut Vec<Row>) {
        let inside = self.list_prefix(dir);
        let mut folders: BTreeMap<String, ()> = BTreeMap::new();
        let mut here = Vec::new();
        for e in inside {
            let rest = if dir.is_empty() { e.name.as_str() } else { &e.name[dir.len() + 1..] };
            match rest.split_once('/') {
                Some((first, _)) => {
                    folders.insert(if dir.is_empty() { first.to_string() } else { format!("{dir}/{first}") }, ());
                }
                None => here.push(e),
            }
        }
        for path in folders.keys() {
            let (total, on) = self.count(path);
            let is_open = all_open || open.contains(path);
            out.push(Row::Folder { path: path.clone(), name: Tree::split(path).1.to_string(), depth, total, on, open: is_open });
            if is_open {
                self.level(path, depth + 1, open, all_open, out);
            }
        }
        for e in here {
            out.push(Row::Entry { leaf: Tree::split(&e.name).1.to_string(), name: e.name, depth, enabled: e.enabled });
        }
    }
}

// ---- the forms a secret value takes in text (moved here from iyakki-shared::vaulttoken so the flow engine's redactor and the shared scrubber use one copy)

const B64_STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64 of `bytes`: standard or URL-safe alphabet, padded or not.
pub fn b64(bytes: &[u8], url: bool, pad: bool) -> String {
    let mut o = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                let ch = B64_STD[((n >> (18 - 6 * i)) & 63) as usize] as char;
                o.push(if url { match ch { '+' => '-', '/' => '_', c => c } } else { ch });
            } else if pad {
                o.push('=');
            }
        }
    }
    o
}

/// Percent-encoding; `keep` lists extra characters left as they are, `plus` turns a space into `+`, `lower` uses lower-case hex.
pub fn pct(s: &str, keep: &str, plus: bool, lower: bool) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') || (b < 128 && keep.contains(b as char)) {
            o.push(b as char);
        } else if plus && b == b' ' {
            o.push('+');
        } else if lower {
            o.push_str(&format!("%{b:02x}"));
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub fn json_escape(s: &str, ascii: bool, slash: bool) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '/' if slash => o.push_str("\\/"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c if ascii && !c.is_ascii() => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("\\u{u:04x}"));
                }
            }
            c => o.push(c),
        }
    }
    o
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// The base64 forms a value can take inside a longer text: for each of the three byte alignments the middle part that does not depend on the
/// neighbours, and the form that runs to the end of the text (with and without padding), in the standard and the URL-safe alphabet.
fn b64_forms(value: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for url in [false, true] {
        for k in 0..3usize {
            let mut buf = vec![0u8; k];
            buf.extend_from_slice(value);
            let skip = (k * 8).div_ceil(6);
            let unpadded = b64(&buf, url, false);
            let padded = b64(&buf, url, true);
            let mid_end = (8 * (k + value.len())) / 6;
            if let Some(m) = unpadded.get(skip..mid_end) {
                out.push(m.to_string());
            }
            if let Some(u) = unpadded.get(skip..) {
                out.push(u.to_string());
            }
            if let Some(p) = padded.get(skip..) {
                out.push(p.to_string());
            }
        }
    }
    out
}

pub fn value_forms(value: &str) -> Vec<String> {
    let mut f: Vec<String> = vec![value.to_string()];
    let derived: Vec<String> = {
        let mut d = vec![
            pct(value, "", false, false),
            pct(value, "", false, true),
            pct(value, "", true, false),
            pct(value, "", true, true),
            pct(value, "/:@,;=+$!*'()&", false, false),
            pct(value, "/:@,;=+$!*'()&", false, true),
            json_escape(value, false, false),
            json_escape(value, true, false),
            json_escape(value, false, true),
            html_escape(value),
            value.bytes().map(|b| format!("{b:02x}")).collect(),
            value.bytes().map(|b| format!("{b:02X}")).collect(),
        ];
        d.extend(b64_forms(value.as_bytes()));
        d
    };
    f.extend(derived.into_iter().filter(|x| x.len() >= 4 && x != value));
    f.retain(|x| !x.is_empty());
    f.sort();
    f.dedup();
    f
}

