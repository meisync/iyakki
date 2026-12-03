//! What the browser remembers for one person: bookmarks (with folders), the pages visited (how often and when), the zoom
//! chosen for each site and the list of downloads. Kept in one small file next to their other settings. Only addresses and
//! titles are stored, and the person can clear the history.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::chat_port::UserData;

pub const HISTORY_MAX: usize = 2000;
pub const BOOKMARKS_MAX: usize = 1000;
pub const DOWNLOADS_MAX: usize = 200;
pub const FOLDERS_MAX: usize = 100;
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;
pub const ZOOM_STEPS: [f32; 11] = [0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    /// "" is the top level.
    #[serde(default)]
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visits: u32,
    /// Unix seconds of the last visit.
    pub last: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub url: String,
    /// The file as saved (name only).
    pub name: String,
    pub bytes: u64,
    pub at: i64,
    /// "saved", or why it did not work.
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    #[serde(default)]
    pub history: Vec<Visit>,
    #[serde(default)]
    pub zoom: BTreeMap<String, f32>,
    /// Folders made by the person that may hold no bookmark yet (a folder with bookmarks needs no entry here).
    #[serde(default)]
    pub folders: std::collections::BTreeSet<String>,
    /// The person switched the small pictures of often-visited sites off (`thumbnails off`).
    #[serde(default)]
    pub thumbs_off: bool,
    /// Sites shown in night colours (N).
    #[serde(default)]
    pub dark: std::collections::BTreeSet<String>,
    /// Sites where the zoom makes only the letters bigger (Z), not pictures and boxes.
    #[serde(default)]
    pub text_zoom: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub downloads: Vec<Download>,
    /// The page size of pages saved as PDF: "A4" (the default) or "Letter".
    #[serde(default)]
    pub pdf_size: String,
}

/// Something the address bar offers while typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub title: String,
    pub url: String,
    pub bookmark: bool,
}

/// The reader browser's data file: beside the data folder, or inside the sealed browser profile while that is protected and open
/// (`profilepolicy::reader_data_path`); None while it is sealed, so nothing is read or written beside the sealed file.
pub fn path(cx: &dyn UserData) -> Option<std::path::PathBuf> {
    cx.agent().profilepolicy_reader_data_path(cx.data_root(), &cx.acting_user(), &super::browser_config::who(cx))
}

pub fn load(cx: &dyn UserData) -> Data {
    let Some(p) = path(cx) else { return Data::default() };
    iyakki_schema::read_plain("browser data", &p, iyakki_schema::now_secs()).unwrap_or_default()
}

pub fn save(cx: &dyn UserData, d: &Data) {
    let Some(p) = path(cx) else { return };
    if let Ok(t) = serde_json::to_string(d) {
        super::browser_config::write_checked("browser data", &p, &t);
    }
}

/// The part of an address that decides which site it is.
pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("")
}

pub fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_lowercase).collect()
}

/// The words of a typed command; a double-quoted part keeps its spaces (`folder rename "Old name" Work`).
pub fn command_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Every word of the query appears in the title or the address.
pub fn matches(q: &[String], title: &str, url: &str) -> bool {
    let (t, u) = (title.to_lowercase(), url.to_lowercase());
    q.iter().all(|w| t.contains(w) || u.contains(w))
}

impl Data {
    /// Record a visit to `url` (a page that loaded).
    pub fn visit(&mut self, url: &str, title: &str, now: i64) {
        if url.is_empty() {
            return;
        }
        match self.history.iter_mut().find(|v| v.url == url) {
            Some(v) => {
                v.visits = v.visits.saturating_add(1);
                v.last = now;
                if !title.is_empty() {
                    v.title = title.to_string();
                }
            }
            None => self.history.push(Visit { url: url.to_string(), title: title.to_string(), visits: 1, last: now }),
        }
        if self.history.len() > HISTORY_MAX {
            // forget the least recently visited
            self.history.sort_by_key(|v| std::cmp::Reverse(v.last));
            self.history.truncate(HISTORY_MAX);
        }
    }

    /// The title of a page already in the history became known (the full engine reports it after the address).
    pub fn retitle(&mut self, url: &str, title: &str) {
        if title.is_empty() {
            return;
        }
        if let Some(v) = self.history.iter_mut().find(|v| v.url == url) {
            v.title = title.to_string();
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn forget(&mut self, url: &str) {
        self.history.retain(|v| v.url != url);
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    /// Add or remove the bookmark for `url`; true when it is bookmarked afterwards.
    pub fn toggle_bookmark(&mut self, url: &str, title: &str) -> bool {
        if let Some(i) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(i);
            return false;
        }
        if self.bookmarks.len() >= BOOKMARKS_MAX {
            return false;
        }
        let title = if title.trim().is_empty() { host_of(url).to_string() } else { title.trim().to_string() };
        self.bookmarks.push(Bookmark { title, url: url.to_string(), folder: String::new() });
        true
    }

    pub fn set_folder(&mut self, url: &str, folder: &str) {
        let folder: String = folder.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        if let Some(b) = self.bookmarks.iter_mut().find(|b| b.url == url) {
            b.folder = folder;
        }
    }

    /// A folder name as it is kept: no control characters, at most 60 characters, no outer spaces.
    pub fn clean_folder(name: &str) -> String {
        name.trim().chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string()
    }

    /// Make a folder (it may stay empty).
    pub fn new_folder(&mut self, name: &str) -> Result<String, String> {
        let name = Self::clean_folder(name);
        if name.is_empty() {
            return Err("a folder needs a name".into());
        }
        if self.folder_names().contains(&name) {
            return Err(format!("there is already a folder {name}"));
        }
        if self.folder_names().len() >= FOLDERS_MAX {
            return Err(format!("at most {FOLDERS_MAX} folders"));
        }
        self.folders.insert(name.clone());
        Ok(name)
    }

    /// Every folder: the ones made by the person and the ones that hold a bookmark.
    pub fn folder_names(&self) -> Vec<String> {
        let mut s: std::collections::BTreeSet<String> = self.folders.clone();
        s.extend(self.bookmarks.iter().filter(|b| !b.folder.is_empty()).map(|b| b.folder.clone()));
        s.into_iter().collect()
    }

    /// Move a bookmark into a folder (made on the way if it is new); an empty name or `-` is the top level. False when the
    /// address is not bookmarked.
    pub fn move_bookmark(&mut self, url: &str, folder: &str) -> Result<bool, String> {
        let folder = if folder.trim() == "-" { String::new() } else { Self::clean_folder(folder) };
        if !self.is_bookmarked(url) {
            return Ok(false);
        }
        if !folder.is_empty() && !self.folder_names().contains(&folder) {
            self.new_folder(&folder)?;
        }
        self.set_folder(url, &folder);
        Ok(true)
    }

    /// Rename a folder with everything in it; returns how many bookmarks moved. The new name may be an existing folder (they merge).
    pub fn rename_folder(&mut self, old: &str, new: &str) -> Result<usize, String> {
        let (old, new) = (Self::clean_folder(old), Self::clean_folder(new));
        if new.is_empty() {
            return Err("the new name is empty".into());
        }
        if !self.folder_names().contains(&old) {
            return Err(format!("there is no folder {old}"));
        }
        let mut n = 0;
        for b in self.bookmarks.iter_mut().filter(|b| b.folder == old) {
            b.folder = new.clone();
            n += 1;
        }
        self.folders.remove(&old);
        self.folders.insert(new);
        Ok(n)
    }

    /// Remove a folder; its bookmarks stay, at the top level. Returns how many moved.
    pub fn delete_folder(&mut self, name: &str) -> Result<usize, String> {
        let name = Self::clean_folder(name);
        if !self.folder_names().contains(&name) {
            return Err(format!("there is no folder {name}"));
        }
        let mut n = 0;
        for b in self.bookmarks.iter_mut().filter(|b| b.folder == name) {
            b.folder.clear();
            n += 1;
        }
        self.folders.remove(&name);
        Ok(n)
    }

    /// The bookmarks grouped by folder: the top level first, then folders by name (empty folders included).
    pub fn bookmark_folders(&self) -> Vec<(String, Vec<&Bookmark>)> {
        let mut m: BTreeMap<&str, Vec<&Bookmark>> = BTreeMap::new();
        for f in &self.folders {
            m.entry(f.as_str()).or_default();
        }
        for b in &self.bookmarks {
            m.entry(b.folder.as_str()).or_default().push(b);
        }
        m.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    /// The pages visited most often.
    pub fn top_sites(&self, n: usize) -> Vec<&Visit> {
        let mut v: Vec<&Visit> = self.history.iter().collect();
        v.sort_by(|a, b| b.visits.cmp(&a.visits).then(b.last.cmp(&a.last)));
        v.truncate(n);
        v
    }

    pub fn recent(&self, n: usize) -> Vec<&Visit> {
        let mut v: Vec<&Visit> = self.history.iter().collect();
        v.sort_by_key(|v| std::cmp::Reverse(v.last));
        v.truncate(n);
        v
    }

    pub fn search_history(&self, query: &str, n: usize) -> Vec<&Visit> {
        let q = words(query);
        let mut v: Vec<&Visit> = self.history.iter().filter(|v| matches(&q, &v.title, &v.url)).collect();
        v.sort_by_key(|v| std::cmp::Reverse(v.last));
        v.truncate(n);
        v
    }

    /// What to offer under the address bar for what has been typed: bookmarks first, then visited pages, the ones whose
    /// address starts with the text before the others, most visited first.
    pub fn suggestions(&self, typed: &str, n: usize) -> Vec<Suggestion> {
        let q = words(typed);
        if q.is_empty() || typed.trim().len() < 2 {
            return Vec::new();
        }
        let first = q[0].as_str();
        let starts = |url: &str| {
            let h = host_of(url).to_lowercase();
            h.trim_start_matches("www.").starts_with(first.trim_start_matches("www.")) || url.to_lowercase().starts_with(first)
        };
        let mut out: Vec<Suggestion> = Vec::new();
        let push = |out: &mut Vec<Suggestion>, title: &str, url: &str, bookmark: bool| {
            if !out.iter().any(|s| s.url == url) && out.len() < n {
                out.push(Suggestion { title: title.to_string(), url: url.to_string(), bookmark });
            }
        };
        let mut b: Vec<&Bookmark> = self.bookmarks.iter().filter(|b| matches(&q, &b.title, &b.url)).collect();
        b.sort_by_key(|b| !starts(&b.url));
        for b in b {
            push(&mut out, &b.title, &b.url, true);
        }
        let mut h: Vec<&Visit> = self.history.iter().filter(|v| matches(&q, &v.title, &v.url)).collect();
        h.sort_by(|a, b| starts(&b.url).cmp(&starts(&a.url)).then(b.visits.cmp(&a.visits)).then(b.last.cmp(&a.last)));
        for v in h {
            push(&mut out, &v.title, &v.url, false);
        }
        out
    }

    pub fn is_dark(&self, host: &str) -> bool {
        self.dark.contains(host)
    }

    /// Turn night colours on or off for a site; returns the new state.
    pub fn toggle_dark(&mut self, host: &str) -> bool {
        if !self.dark.remove(host) && self.dark.len() < 1000 {
            self.dark.insert(host.to_string());
            return true;
        }
        false
    }

    /// Whether the zoom of this site is text-only.
    pub fn is_text_zoom(&self, host: &str) -> bool {
        self.text_zoom.contains(host)
    }

    /// Switch the site between page zoom and text-only zoom; returns the new state (true: text only).
    pub fn toggle_text_zoom(&mut self, host: &str) -> bool {
        if !self.text_zoom.remove(host) && !host.is_empty() && self.text_zoom.len() < 1000 {
            self.text_zoom.insert(host.to_string());
            return true;
        }
        false
    }

    pub fn zoom_for(&self, host: &str) -> f32 {
        self.zoom.get(host).copied().filter(|z| (ZOOM_MIN..=ZOOM_MAX).contains(z)).unwrap_or(1.0)
    }

    pub fn set_zoom(&mut self, host: &str, z: f32) {
        if host.is_empty() {
            return;
        }
        if (z - 1.0).abs() < 0.01 {
            self.zoom.remove(host);
        } else if self.zoom.len() < 1000 {
            self.zoom.insert(host.to_string(), z.clamp(ZOOM_MIN, ZOOM_MAX));
        }
    }

    pub fn add_download(&mut self, d: Download) {
        self.downloads.insert(0, d);
        self.downloads.truncate(DOWNLOADS_MAX);
    }

    /// The bookmarks as the HTML file every browser exports and imports (Netscape bookmark format).
    pub fn export_html(&self) -> String {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let mut h = String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n");
        for (folder, items) in self.bookmark_folders() {
            if !folder.is_empty() {
                h.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", esc(&folder)));
            }
            for b in items {
                h.push_str(&format!("        <DT><A HREF=\"{}\">{}</A>\n", esc(&b.url), esc(&b.title)));
            }
            if !folder.is_empty() {
                h.push_str("    </DL><p>\n");
            }
        }
        h.push_str("</DL><p>\n");
        h
    }

    /// Read bookmarks from an exported file; returns how many were new. Only http and https addresses are taken.
    pub fn import_html(&mut self, html: &str) -> usize {
        let unesc = |s: &str| s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        let mut folder = String::new();
        let mut depth_folders: Vec<String> = Vec::new();
        let mut added = 0;
        let lower = html.to_lowercase();
        let mut i = 0;
        while let Some(rel) = lower[i..].find('<') {
            let at = i + rel;
            let rest = &lower[at..];
            if rest.starts_with("<h3") {
                if let (Some(gt), Some(end)) = (rest.find('>'), rest.find("</h3>")) {
                    folder = unesc(html[at + gt + 1..at + end].trim());
                    depth_folders.push(folder.clone());
                    i = at + end + 5;
                    continue;
                }
            } else if rest.starts_with("</dl") {
                if depth_folders.pop().is_some() {
                    folder = depth_folders.last().cloned().unwrap_or_default();
                }
            } else if rest.starts_with("<a ") || rest.starts_with("<a\t") {
                if let (Some(gt), Some(end)) = (rest.find('>'), rest.find("</a>")) {
                    let tag = &html[at..at + gt];
                    let href = tag.to_lowercase().find("href=\"").map(|p| &tag[p + 6..]).and_then(|t| t.split('"').next()).map(unesc);
                    let title = unesc(html[at + gt + 1..at + end].trim());
                    if let Some(url) = href.filter(|u| u.starts_with("http://") || u.starts_with("https://")) {
                        if !self.is_bookmarked(&url) && self.bookmarks.len() < BOOKMARKS_MAX {
                            self.bookmarks.push(Bookmark { title: if title.is_empty() { host_of(&url).to_string() } else { title }, url, folder: folder.clone() });
                            added += 1;
                        }
                    }
                    i = at + end + 4;
                    continue;
                }
            }
            i = at + 1;
        }
        added
    }
}

/// The next zoom level above or below `z` (the page zoom steps of every browser).
pub fn zoom_step(z: f32, up: bool) -> f32 {
    if up {
        ZOOM_STEPS.iter().copied().find(|s| *s > z + 0.001).unwrap_or(ZOOM_MAX)
    } else {
        ZOOM_STEPS.iter().rev().copied().find(|s| *s < z - 0.001).unwrap_or(ZOOM_MIN)
    }
}

