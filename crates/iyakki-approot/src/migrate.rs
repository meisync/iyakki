//! F-APPFS-04: move an app's old data into its root with a snapshot first, and roll it back in full. WHAT: [`Roots::migrate`] copies the regular files of an old folder into
//! `<root>/<folder>/` (checked by size), after a snapshot copy of them in `<home>/.data/.snapshots/<appid>/` and a check of the app's limits; only when every file
//! arrived are the old files removed. [`Roots::rollback`] puts the old files back from the snapshot and removes what was moved; [`Roots::confirm`] drops the snapshot
//! when the person is satisfied. A link in the old folder is never followed or copied. [`Roots::elsewhere`] lists, from a table of old places, the apps that still hold data
//! there and what they need. WHY: this is the runner the plan asks for (docs/development/APP-STORAGE-AND-SHARES-PLAN.md): nothing is moved without a way back.
//! HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`; apps then keep their data where they have it.

use super::*;

/// What a migration moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub files: u64,
    pub bytes: u64,
}

/// One old place an app keeps its data: the app, the standard folder it goes into, the old folder, and what the app needs to be told or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Legacy {
    pub app: &'static str,
    pub folder: &'static str,
    pub path: PathBuf,
    pub need: &'static str,
}

/// An old place that holds data now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub app: &'static str,
    pub bytes: u64,
    pub need: &'static str,
}

pub(crate) const SNAPSHOTS: &str = ".snapshots";
/// The most files one migration moves.
pub const MAX_FILES: usize = 100_000;

/// The regular files under `dir` (relative paths, sizes); links and anything not a file or folder are left out.
pub(crate) fn files_under(dir: &Path, rel: &Path, depth: usize, out: &mut Vec<(PathBuf, u64)>) -> Result<(), RootError> {
    if depth > 32 || out.len() > MAX_FILES {
        return Err(RootError::Io("the old folder is too deep or holds too many files to move in one step".into()));
    }
    for e in std::fs::read_dir(dir).map_err(io)?.flatten() {
        let md = std::fs::symlink_metadata(e.path()).map_err(io)?;
        let r = rel.join(e.file_name());
        if md.is_dir() {
            files_under(&e.path(), &r, depth + 1, out)?;
        } else if md.is_file() {
            out.push((r, md.len()));
        }
    }
    Ok(())
}

pub(crate) fn copy_into(from: &Path, to: &Path, size: u64) -> Result<(), RootError> {
    if let Some(p) = to.parent() {
        mkdir_private(p)?;
    }
    std::fs::copy(from, to).map_err(io)?;
    if std::fs::metadata(to).map_err(io)?.len() != size {
        return Err(RootError::Io("a file did not arrive whole".into()));
    }
    Ok(())
}

impl Roots {
    fn snap(&self, app: &str) -> PathBuf {
        self.base.join(SNAPSHOTS).join(app)
    }

    /// Is there a snapshot of a migration of this app that nobody has confirmed or rolled back?
    pub fn snapshot_exists(&self, app: &str) -> bool {
        id_ok(app) && self.snap(app).join("MANIFEST").is_file()
    }

    /// Move the files of `from` into `<root of app>/<folder>/` (see the module text). Refused when a snapshot of this app is still waiting, when `folder` is not a standard
    /// folder, when `from` is not a folder, or when the app's limits would be passed (nothing is changed then).
    pub fn migrate(&self, app: &str, from: &Path, folder: &str) -> Result<Moved, RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        if !FOLDERS.contains(&folder) {
            return Err(RootError::Io("that is not one of the app's folders".into()));
        }
        // F-SDK-9989: the old place is a folder, or ONE plain file (a link is never one)
        let md = std::fs::symlink_metadata(from).map_err(|_| RootError::Io("the old folder is not there".into()))?;
        if !md.is_dir() && !md.is_file() {
            return Err(RootError::Io("the old folder is not there".into()));
        }
        if self.snapshot_exists(app) {
            return Err(RootError::Io("an earlier migration of this app is not confirmed yet: confirm it or roll it back first".into()));
        }
        let mut files = Vec::new();
        let base: PathBuf = if md.is_dir() {
            files_under(from, Path::new(""), 0, &mut files)?;
            from.to_path_buf()
        } else {
            let (Some(parent), Some(name)) = (from.parent(), from.file_name()) else { return Err(RootError::Io("the old file has no folder".into())) };
            files.push((PathBuf::from(name), md.len()));
            parent.to_path_buf()
        };
        let from_text = base.to_str().ok_or_else(|| RootError::Io("the old folder's name is not plain text".into()))?.to_string();
        let from = base.as_path();
        let bytes: u64 = files.iter().map(|f| f.1).sum();
        let root = self.ensure(app)?;
        // the limits first: nothing is changed when they would be passed
        if let Some(q) = self.quota(app) {
            if let Some(total) = q.total {
                if usage_of(root.dir()).total().saturating_add(bytes) > total {
                    return Err(RootError::OverQuota("The old data does not fit in this app's size limit.".into()));
                }
            }
            if let Some((_, limit)) = q.folders.iter().find(|(f, _)| f == folder) {
                if size_of(&root.dir().join(folder)).saturating_add(bytes) > *limit {
                    return Err(RootError::OverQuota(format!("The old data does not fit in this app's {folder} limit.")));
                }
            }
        }
        // the snapshot: every file, and what is needed to put it back
        let snap = self.snap(app);
        let _ = std::fs::remove_dir_all(&snap);
        mkdir_private(&snap.join("data"))?;
        let manifest: String = files.iter().map(|(r, _)| format!("{}\n", r.display())).collect();
        let undo = |made: &[PathBuf]| {
            for p in made {
                let _ = std::fs::remove_file(p);
            }
            let _ = std::fs::remove_dir_all(&snap);
        };
        for (r, size) in &files {
            if let Err(e) = copy_into(&from.join(r), &snap.join("data").join(r), *size) {
                undo(&[]);
                return Err(e);
            }
        }
        // into the root; a file already there under the same name is never overwritten
        let dest_root = root.dir().join(folder);
        let mut made: Vec<PathBuf> = Vec::new();
        for (r, size) in &files {
            let to = dest_root.join(r);
            if std::fs::symlink_metadata(&to).is_ok() {
                undo(&made);
                return Err(RootError::Io(format!("{} is already in the app's folder", r.display())));
            }
            if let Err(e) = copy_into(&from.join(r), &to, *size) {
                undo(&made);
                return Err(e);
            }
            made.push(to);
        }
        // the manifest says it is whole, then the old files go
        if let Err(e) = std::fs::write(snap.join("FROM"), &from_text).and_then(|_| std::fs::write(snap.join("FOLDER"), folder)).and_then(|_| std::fs::write(snap.join("MANIFEST"), manifest)) {
            undo(&made);
            return Err(io(e));
        }
        for (r, _) in &files {
            let _ = std::fs::remove_file(from.join(r));
        }
        Ok(Moved { files: files.len() as u64, bytes })
    }

    /// Put the old files back from the snapshot and remove what the migration moved into the root; the snapshot goes. Nothing to roll back: `NoRoot`.
    pub fn rollback(&self, app: &str) -> Result<(), RootError> {
        if !self.snapshot_exists(app) {
            return Err(RootError::NoRoot);
        }
        let snap = self.snap(app);
        let read = |n: &str| std::fs::read_to_string(snap.join(n)).map_err(io);
        let (from, folder, manifest) = (PathBuf::from(read("FROM")?), read("FOLDER")?, read("MANIFEST")?);
        if !FOLDERS.contains(&folder.as_str()) {
            return Err(RootError::Io("the snapshot is not readable".into()));
        }
        let root = self.root_of(app)?;
        for line in manifest.lines() {
            let rel = Path::new(line);
            // a manifest line is a plain relative path or it is not used
            if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                return Err(RootError::Io("the snapshot is not readable".into()));
            }
            if let Some(p) = from.join(rel).parent() {
                std::fs::create_dir_all(p).map_err(io)?;
            }
            std::fs::copy(snap.join("data").join(rel), from.join(rel)).map_err(io)?;
            let _ = std::fs::remove_file(root.dir().join(&folder).join(rel));
        }
        std::fs::remove_dir_all(&snap).map_err(io)
    }

    /// The person is satisfied: the snapshot is deleted and the migration can no longer be rolled back.
    pub fn confirm(&self, app: &str) -> Result<(), RootError> {
        if !self.snapshot_exists(app) {
            return Err(RootError::NoRoot);
        }
        std::fs::remove_dir_all(self.snap(app)).map_err(io)
    }

    /// F-SDK-9989: the run by itself. From a table of old places, for each app named in `ready` (the apps that already read and write through their folder), the FIRST
    /// movable place that holds data is moved after a snapshot, unless an earlier snapshot of the app still waits for the person's answer. A machine file ("stay") is never moved,
    /// an app not in `ready` is never touched. One place per app and run: the next follows after the person confirms. The answer lists what was tried, in table order.
    pub fn migrate_ready(&self, table: &[Legacy], ready: &[&str]) -> Vec<(&'static str, Result<Moved, String>)> {
        let mut out: Vec<(&'static str, Result<Moved, String>)> = Vec::new();
        for l in table {
            if !ready.contains(&l.app) || l.need.contains(" stay") || out.iter().any(|(a, _)| *a == l.app) || self.snapshot_exists(l.app) || self.elsewhere(std::slice::from_ref(l)).is_empty() {
                continue;
            }
            out.push((l.app, self.migrate(l.app, &l.path, l.folder).map_err(|e| e.to_string())));
        }
        out
    }

    /// From a table of old places, the apps that hold data there now (nothing for an empty or missing place).
    pub fn elsewhere(&self, table: &[Legacy]) -> Vec<Found> {
        table.iter().filter_map(|l| std::fs::symlink_metadata(&l.path).ok().filter(|m| m.is_dir() || m.is_file()).map(|_| Found { app: l.app, bytes: size_of(&l.path), need: l.need })).filter(|f| f.bytes > 0).collect()
    }
}
