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
