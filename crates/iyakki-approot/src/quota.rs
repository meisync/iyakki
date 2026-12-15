//! F-APPFS-03: a size limit per app and per folder, the usage page of every app, and the Pictures, Videos, Audio and Documents views that gather the person's own across
//! apps. WHAT: `Roots::set_quota` keeps the limits in `<home>/.data/.quotas/<appid>` (OUTSIDE the app's root, so an app can neither see nor change its own limit);
//! `AppRoot::write` refuses a write that would pass the app total or the limit of the folder it goes into, counting the old size of a file it replaces out;
//! `Roots::report` lists every app with what it uses and its limit; `Roots::gather` lists the files of one kind across apps by the APP'S OWN path (never the real path), links
//! never followed. WHY here: the one place that decides what an app's path means is also the one place that can count its bytes. HOW to remove: delete this file, its
//! `mod`/`pub use` lines in `lib.rs` and the `quota` check in `AppRoot::write`; no limit is then enforced and no view is offered.

use super::*;

/// The limits of one app. `total` is for the whole root; each `folders` entry is for one standard folder (`photo`, `document` ...). Bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quota {
    pub total: Option<u64>,
    pub folders: Vec<(String, u64)>,
}

/// One of the person's views across apps (the Files app draws it; this is the list behind it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Pictures,
    Videos,
    Audio,
    Documents,
}

impl View {
    /// The standard folder of an app's root that this view gathers.
    pub fn folder(self) -> &'static str {
        match self {
            View::Pictures => "photo",
            View::Videos => "video",
            View::Audio => "audio",
            View::Documents => "document",
        }
    }
}

/// One file of a view: which app holds it, its path as that app sees it (`photo/2026/a.jpg`, never the real path) and its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered {
    pub app: String,
    pub path: String,
    pub size: u64,
}

/// One line of the usage page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub app: String,
    pub used: u64,
    pub limit: Option<u64>,
}

/// The most files one view lists (a view is a page, not a backup).
pub const MAX_GATHERED: usize = 5000;
const MAX_DEPTH: usize = 16;
pub(crate) const QUOTAS: &str = ".quotas";

fn quota_text(q: &Quota) -> String {
    let mut s = String::new();
    if let Some(t) = q.total {
        s.push_str(&format!("total {t}\n"));
    }
    for (f, n) in &q.folders {
        s.push_str(&format!("folder {f} {n}\n"));
    }
    s
}

pub(crate) fn parse_quota(text: &str) -> Quota {
    let mut q = Quota::default();
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["total", n] => q.total = n.parse().ok(),
            ["folder", f, n] if FOLDERS.contains(f) => {
                if let Ok(n) = n.parse() {
                    q.folders.push((f.to_string(), n));
                }
            }
            _ => {}
        }
    }
    q
}

/// The limits kept in `file` (none when there is no file or it says nothing).
pub(crate) fn read_quota(file: &Path) -> Option<Quota> {
    let q = parse_quota(&std::fs::read_to_string(file).ok()?);
    (q.total.is_some() || !q.folders.is_empty()).then_some(q)
}

/// Would a write of `new` bytes to `rel` (the app's own path, under the root `dir`) replacing `old` bytes pass a limit? The sentence of the limit, or none.
pub(crate) fn check_write(q: &Quota, dir: &Path, rel: &Path, old: u64, new: u64) -> Option<String> {
    if let Some(total) = q.total {
        let used = usage_of(dir).total();
        if used.saturating_sub(old).saturating_add(new) > total {
            return Some(format!("This app may keep at most {} in its own folder.", human(total)));
        }
    }
    let folder = rel.components().next().and_then(|c| c.as_os_str().to_str()).unwrap_or("");
    if let Some((_, limit)) = q.folders.iter().find(|(f, _)| f == folder) {
        let used = size_of(&dir.join(folder));
        if used.saturating_sub(old).saturating_add(new) > *limit {
            return Some(format!("This app may keep at most {} in its {folder} folder.", human(*limit)));
        }
    }
    None
}

fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} bytes"),
        1024..=1_048_575 => format!("{} KB", n / 1024),
        1_048_576..=1_073_741_823 => format!("{} MB", n / 1_048_576),
        _ => format!("{} GB", n / 1_073_741_824),
    }
}

impl Roots {
    /// Set the limits of an app that has a root (an empty `Quota` removes them). A folder that is not one of the standard ones is refused.
    pub fn set_quota(&self, app: &str, q: &Quota) -> Result<(), RootError> {
        self.root_of(app)?;
        if q.folders.iter().any(|(f, _)| !FOLDERS.contains(&f.as_str())) {
            return Err(RootError::Io("that is not one of the app's folders".into()));
        }
        let file = self.quota_file(app);
        let text = quota_text(q);
        if text.is_empty() {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        mkdir_private(&self.base.join(QUOTAS))?;
        std::fs::write(file, text).map_err(io)
    }

    /// The limits of an app, when it has any.
    pub fn quota(&self, app: &str) -> Option<Quota> {
        if !id_ok(app) {
            return None;
        }
        read_quota(&self.quota_file(app))
    }

    /// Every app with a root: what it uses and its total limit, the biggest first (the usage page).
    pub fn report(&self) -> Vec<Line> {
        let mut out: Vec<Line> = self.apps().into_iter().map(|app| Line { used: usage_of(&self.live(&app)).total(), limit: self.quota(&app).and_then(|q| q.total), app }).collect();
        out.sort_by(|a, b| b.used.cmp(&a.used).then(a.app.cmp(&b.app)));
        out
    }

    /// The apps that have a root (not the retention list, not a dot name).
    pub(crate) fn apps(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.base)
            .map(|rd| rd.flatten().filter(|e| std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir())).filter_map(|e| e.file_name().to_str().map(str::to_string)).filter(|n| id_ok(n)).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// The person's own files of one kind across every app, by the app's own path, sorted by app then path, at most [`MAX_GATHERED`].
    pub fn gather(&self, v: View) -> Vec<Gathered> {
        let mut out = Vec::new();
        for app in self.apps() {
            let top = self.live(&app).join(v.folder());
            if !std::fs::symlink_metadata(&top).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            walk(&top, v.folder(), 0, &app, &mut out);
            if out.len() >= MAX_GATHERED {
                break;
            }
        }
        out.sort_by(|a, b| a.app.cmp(&b.app).then(a.path.cmp(&b.path)));
        out.truncate(MAX_GATHERED);
        out
    }
}

fn walk(dir: &Path, rel: &str, depth: usize, app: &str, out: &mut Vec<Gathered>) {
    if depth > MAX_DEPTH || out.len() >= MAX_GATHERED {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
        let Some(name) = e.file_name().to_str().map(str::to_string) else { continue };
        let here = format!("{rel}/{name}");
        if md.is_dir() {
            walk(&e.path(), &here, depth + 1, app, out);
        } else if md.is_file() {
            // a link is never listed (what it points at could be outside the root)
            out.push(Gathered { app: app.to_string(), path: here, size: md.len() });
        }
    }
}
