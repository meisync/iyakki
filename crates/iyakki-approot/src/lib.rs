//! Every app has its own root folder in the person's home (F-APPFS-01) and is removed with or without its data (F-APPFS-02).
//!
//! WHAT: `<home>/.data/<appid>/` with the folders `photo`, `video`, `audio`, `document`, `download`, `cache`, `settings` and `temp`. The app
//! sees only that root as `/`: [`AppRoot::resolve`] turns an app's own path into a real one and refuses everything that would leave the root
//! (`..`, a NUL, a link that points out). One app can never name another app's root: the app id is checked and the root is built from it.
//! Removing an app keeps its root in a retention list (`<home>/.data/.retained/<appid>/`, restored on a reinstall) or deletes it after the
//! person typed the app id; the size per folder is read first so the person sees what goes.
//!
//! WHY a leaf crate with std only: it is the one place that decides what a path of an app means, so the shell, the store, the SDK files port
//! and the WASM tile host can all call it and none can get it wrong in its own way (one shared kernel-access module, no per-tile copies).
//! HOW to remove: delete this crate and its lines in the workspace `Cargo.toml`; nothing else depends on it yet.
//!
//! NOT here (see the rows F-SDK-9100 and following): wiring into the store's remove, the SDK files port, the WASI preopen of a tile and the
//! Settings retention page; an export before a delete; the other apps' migration (F-APPFS-04).

use std::path::{Path, PathBuf};

/// The folders every root has.
pub const FOLDERS: [&str; 8] = ["photo", "video", "audio", "document", "download", "cache", "settings", "temp"];
/// The hidden folder in the home that holds all roots (a dot name, so Files and the shared-folder server never list it by accident).
pub const DATA_DIR: &str = ".data";
const RETAINED: &str = ".retained";
/// The longest app id.
pub const MAX_ID: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootError {
    /// The app id is not a plain name.
    BadId,
    /// The path asked for leaves the root (or is not a plain path).
    Outside,
    /// There is no such root, or nothing is kept for this app.
    NoRoot,
    /// Deleting data needs the app id typed.
    NotConfirmed,
    /// The disk said no.
    Io(String),
    /// The write would pass the app's size limit (F-APPFS-03): which limit.
    OverQuota(String),
}

impl std::fmt::Display for RootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RootError::BadId => write!(f, "that is not an app name"),
            RootError::Outside => write!(f, "that path is outside the app's own folder"),
            RootError::NoRoot => write!(f, "the app has no folder of its own yet"),
            RootError::NotConfirmed => write!(f, "type the app's name to delete its data"),
            RootError::Io(e) => write!(f, "{e}"),
            RootError::OverQuota(what) => write!(f, "{what}"),
        }
    }
}

impl std::error::Error for RootError {}

/// Bytes used per standard folder, and in total (anything outside the standard folders counts in `other`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    pub folders: Vec<(String, u64)>,
    pub other: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.folders.iter().map(|f| f.1).sum::<u64>() + self.other
    }
}

/// What to do with the data when the app is removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveData {
    /// Keep the root in the retention list.
    Keep,
    /// Delete it all; `typed` must be the app id.
    Delete { typed: String },
}

/// One root kept after its app was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retained {
    pub app: String,
    pub usage: Usage,
}

/// The roots of one person.
pub struct Roots {
    base: PathBuf,
}

/// One app's root.
pub struct AppRoot {
    dir: PathBuf,
    /// Where the app's limits are kept: outside the root, so the app cannot see or change them (F-APPFS-03).
    quota: PathBuf,
}

/// Is `id` a plain app id: lower-case letters, digits, `-`, `_` and `.` inside (never first, never `..`, never a path)?
/// WHY strict: the id becomes a folder name; a dot first name is the hidden `.retained` list; nothing may name another app's root.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && !id.starts_with('.')
        && !id.contains("..")
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

fn io(e: std::io::Error) -> RootError {
    RootError::Io(e.to_string())
}

/// Make a folder with mode 0700 (the person only), also the parents named.
fn mkdir_private(p: &Path) -> Result<(), RootError> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p).map_err(io)?;
    // `recursive` applies the mode to every folder it makes; an older folder keeps its own mode, so say it again for the last one
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700)).map_err(io)
}

/// Bytes under `p` (links are counted as links, never followed).
fn size_of(p: &Path) -> u64 {
    let Ok(md) = std::fs::symlink_metadata(p) else { return 0 };
    if md.is_dir() {
        std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| size_of(&e.path())).sum()).unwrap_or(0)
    } else {
        md.len()
    }
}

fn usage_of(dir: &Path) -> Usage {
    let mut u = Usage::default();
    for f in FOLDERS {
        u.folders.push((f.to_string(), size_of(&dir.join(f))));
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if !FOLDERS.iter().any(|f| e.file_name().to_str() == Some(f)) {
                u.other += size_of(&e.path());
            }
        }
    }
    u
}

impl Roots {
    pub fn new(home: &Path) -> Roots {
        Roots { base: home.join(DATA_DIR) }
    }

    pub(crate) fn quota_file(&self, app: &str) -> PathBuf {
        self.base.join(quota::QUOTAS).join(app)
    }

    fn live(&self, app: &str) -> PathBuf {
        self.base.join(app)
    }

    fn kept(&self, app: &str) -> PathBuf {
        self.base.join(RETAINED).join(app)
    }

    /// The root of `app` when it exists (nothing is made by asking).
    pub fn root_of(&self, app: &str) -> Result<AppRoot, RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        let dir = self.live(app);
        if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            Ok(AppRoot { dir, quota: self.quota_file(app) })
        } else {
            Err(RootError::NoRoot)
        }
    }

    /// The root of `app`, made (with the standard folders) when it is not there; a root kept after a removal comes back as it was.
    pub fn ensure(&self, app: &str) -> Result<AppRoot, RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        let (dir, kept) = (self.live(app), self.kept(app));
        mkdir_private(&self.base)?;
        if !dir.exists() && kept.is_dir() {
            std::fs::rename(&kept, &dir).map_err(io)?;
        }
        mkdir_private(&dir)?;
        for f in FOLDERS {
            mkdir_private(&dir.join(f))?;
        }
        Ok(AppRoot { dir, quota: self.quota_file(app) })
    }

    /// Bytes per standard folder (the size the person is shown before anything is deleted).
    pub fn usage(&self, app: &str) -> Result<Usage, RootError> {
        Ok(usage_of(self.root_of(app)?.dir()))
    }

    /// Remove an app's root: keep it in the retention list, or delete it after the app id was typed. Nothing outside the root is touched.
    pub fn remove(&self, app: &str, how: &RemoveData) -> Result<(), RootError> {
        let root = self.root_of(app)?;
        match how {
            RemoveData::Keep => {
                let kept = self.kept(app);
                mkdir_private(&self.base.join(RETAINED))?;
                if kept.exists() {
                    // an older kept copy of the same app: never overwritten, never merged
                    std::fs::remove_dir_all(&kept).map_err(io)?;
                }
                std::fs::rename(root.dir(), kept).map_err(io)
            }
            RemoveData::Delete { typed } => {
                if typed != app {
                    return Err(RootError::NotConfirmed);
                }
                // remove_dir_all removes a link as a link: what a link in the root points at is not followed
                std::fs::remove_dir_all(root.dir()).map_err(io)
            }
        }
    }

    /// The roots kept after their apps were removed, with the size per folder.
    pub fn retained(&self) -> Vec<Retained> {
        let mut out: Vec<Retained> = std::fs::read_dir(self.base.join(RETAINED))
            .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().to_str().map(|n| Retained { app: n.to_string(), usage: usage_of(&e.path()) })).filter(|r| id_ok(&r.app)).collect())
            .unwrap_or_default();
        out.sort_by(|a, b| a.app.cmp(&b.app));
        out
    }

    /// F-SDK-9104: the roots of the apps that are in use now (a plain app name that is a real folder, never a link; the retention list, the limits and the files beside them
    /// are left out), sorted by name, with the size per folder. Same type as [`Roots::retained`]. To remove: delete this method and its test.
    pub fn live_roots(&self) -> Vec<Retained> {
        let mut out: Vec<Retained> = std::fs::read_dir(&self.base)
            .map(|rd| {
                rd.flatten()
                    // symlink_metadata: a link named like an app is not a root and is never followed
                    .filter(|e| std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir()))
                    .filter_map(|e| e.file_name().to_str().map(|n| Retained { app: n.to_string(), usage: usage_of(&e.path()) }))
                    .filter(|r| id_ok(&r.app))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| a.app.cmp(&b.app));
        out
    }

    /// Delete a kept root for good (the app id typed).
    pub fn delete_retained(&self, app: &str, typed: &str) -> Result<(), RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        let kept = self.kept(app);
        if !kept.is_dir() {
            return Err(RootError::NoRoot);
        }
        if typed != app {
            return Err(RootError::NotConfirmed);
        }
        std::fs::remove_dir_all(kept).map_err(io)
    }
}

impl AppRoot {
    /// The real path of an app's own path (`/document/a.txt` or `document/a.txt`: the root is `/`). Refused (`Outside`): `..` that climbs out of
    /// the root, a NUL, and any link on the way that points outside the root (checked on the deepest part that exists). The app never gets
    /// the real path back from any other call; this is for the core's own file calls.
    pub fn resolve(&self, path: &str) -> Result<PathBuf, RootError> {
        if path.contains('\0') {
            return Err(RootError::Outside);
        }
        let mut parts: Vec<&str> = Vec::new();
        for c in path.split('/') {
            match c {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(RootError::Outside);
                    }
                }
                c => parts.push(c),
            }
        }
        let mut full = self.dir.clone();
        full.extend(&parts);
        // links: the deepest existing part must still be inside the real root
        let real_root = std::fs::canonicalize(&self.dir).map_err(io)?;
        let mut probe = full.clone();
        loop {
            match std::fs::canonicalize(&probe) {
                Ok(real) => {
                    if !real.starts_with(&real_root) {
                        return Err(RootError::Outside);
                    }
                    break;
                }
                Err(_) => {
                    // a dangling link must not be written through either: it counts as existing
                    if std::fs::symlink_metadata(&probe).is_ok() {
                        return Err(RootError::Outside);
                    }
                    if !probe.pop() || !probe.starts_with(&self.dir) {
                        return Err(RootError::Outside);
                    }
                }
            }
        }
        Ok(full)
    }

    /// Write a file inside the root (the folders on the way are made, mode 0700).
    pub fn write(&self, path: &str, bytes: &[u8]) -> Result<(), RootError> {
        let p = self.resolve(path)?;
        // the app's size limits (F-APPFS-03): what this write would add, with the file it replaces counted out
        if let Some(q) = quota::read_quota(&self.quota) {
            let old = std::fs::symlink_metadata(&p).ok().filter(|m| m.is_file()).map_or(0, |m| m.len());
            let rel = p.strip_prefix(&self.dir).unwrap_or(&p);
            if let Some(why) = quota::check_write(&q, &self.dir, rel, old, bytes.len() as u64) {
                return Err(RootError::OverQuota(why));
            }
        }
        if let Some(parent) = p.parent() {
            mkdir_private(parent)?;
            // made folders could not have been links, but the parent of an older link is checked again after the make
            self.resolve(path)?;
        }
        std::fs::write(&p, bytes).map_err(io)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, RootError> {
        std::fs::read(self.resolve(path)?).map_err(io)
    }

    /// The root's own folder (for the core only; an app is never told).
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_more;
#[cfg(test)]
mod tests_homemove;
#[cfg(test)]
mod tests_container;
#[cfg(test)]
mod tests_apptest2;

mod container;
mod homedirs;
mod homemove;

mod legacy;
mod migrate;
mod mode;
mod quota;
pub use container::{ContainerKernel, Containers, OpenError};
pub use homedirs::{default_folder_of, ensure_home_folders, home_folder_of, standard_folders_in_order, HomeCheck, StandardUse, HOME_FOLDERS};
pub use homemove::{confirm_home_move, home_move_exists, move_home_folder, move_old_home_folders, old_home_folders, rollback_home_move, HOME_RENAMES};
pub use legacy::legacy_places;
pub use migrate::{Found, Legacy, Moved};
pub use mode::{ContainerPlan, StorageMode};
pub use quota::{Gathered, Line, Quota, View};
mod real_kernel;
pub use real_kernel::{CommandKernel, CryptBackend, Runner};
#[cfg(test)]
mod tests_real;
mod export;
pub use export::Exported;
mod namespace;
pub use namespace::{setup as ns_setup, BindPlan, NsError, NsKernel, NsStep, SYSTEM_RO};
#[cfg(test)]
mod tests_ns;
