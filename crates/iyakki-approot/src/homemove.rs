//! F-SDK-9940: the move of an old folder of the person's home into the standard folder that replaced it (today `Recordings` into `Audio`), with a snapshot first and a full
//! way back, in the style of the app-data migration of F-APPFS-04. WHAT: [`move_home_folder`] copies every regular file of the old folder into the new one (checked by size) after a
//! snapshot in `<home>/.data/.snapshots/home-<Old>/`, and only when all arrived removes the old files (and the old folder when it is empty); [`rollback_home_move`] puts everything
//! back; [`confirm_home_move`] drops the snapshot. A link is never followed or copied; a file that is already in the new folder under the same name stops the move before anything
//! changes. WHY: the person's recordings must not be lost or left behind when the default folder changes. HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`.

use super::migrate::{copy_into, files_under, SNAPSHOTS};
use super::*;

/// The old folders of the home and the standard folder each moved into: `(old, new)`.
pub const HOME_RENAMES: [(&str, &str); 1] = [("Recordings", "Audio")];

fn new_of(from: &str) -> Result<&'static str, RootError> {
    HOME_RENAMES.iter().find(|(o, _)| *o == from).map(|(_, n)| *n).ok_or_else(|| RootError::Io("that is not an old folder of the home".into()))
}

fn snap_of(home: &Path, from: &str) -> PathBuf {
    home.join(DATA_DIR).join(SNAPSHOTS).join(format!("home-{from}"))
}

/// Is there a snapshot of a move of `from` that nobody has confirmed or rolled back?
pub fn home_move_exists(home: &Path, from: &str) -> bool {
    new_of(from).is_ok() && snap_of(home, from).join("MANIFEST").is_file()
}

/// The old folders that still hold files, as `(old, new, bytes)`.
pub fn old_home_folders(home: &Path) -> Vec<(&'static str, &'static str, u64)> {
    HOME_RENAMES.iter().filter(|(o, _)| std::fs::symlink_metadata(home.join(o)).is_ok_and(|m| m.is_dir())).map(|(o, n)| (*o, *n, size_of(&home.join(o)))).filter(|t| t.2 > 0).collect()
}

/// Move the files of `<home>/<from>` into the standard folder that replaced it (see the module text).
pub fn move_home_folder(home: &Path, from: &str) -> Result<Moved, RootError> {
    let to = new_of(from)?;
    let (src, dst) = (home.join(from), home.join(to));
    if !std::fs::symlink_metadata(&src).is_ok_and(|m| m.is_dir()) {
        return Err(RootError::Io("the old folder is not there".into()));
    }
    if std::fs::symlink_metadata(&dst).is_ok_and(|m| !m.is_dir()) {
        return Err(RootError::Io("the new folder is taken by something that is not a folder".into()));
    }
    if home_move_exists(home, from) {
        return Err(RootError::Io("an earlier move of this folder is not confirmed yet: confirm it or roll it back first".into()));
    }
    let mut files = Vec::new();
    files_under(&src, Path::new(""), 0, &mut files)?;
    let bytes: u64 = files.iter().map(|f| f.1).sum();
    // a name already in the new folder stops the move before anything changes
    if let Some((r, _)) = files.iter().find(|(r, _)| std::fs::symlink_metadata(dst.join(r)).is_ok()) {
        return Err(RootError::Io(format!("{} is already in {to}", r.display())));
    }
    let snap = snap_of(home, from);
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
        if let Err(e) = copy_into(&src.join(r), &snap.join("data").join(r), *size) {
            undo(&[]);
            return Err(e);
        }
    }
    mkdir_private(&dst)?;
    let mut made: Vec<PathBuf> = Vec::new();
    for (r, size) in &files {
        let t = dst.join(r);
        if let Err(e) = copy_into(&src.join(r), &t, *size) {
            undo(&made);
            return Err(e);
        }
        made.push(t);
    }
    give_to_owner_of(&dst, &made);
    if let Err(e) = std::fs::write(snap.join("FROM"), from).and_then(|_| std::fs::write(snap.join("MANIFEST"), manifest)) {
        undo(&made);
        return Err(io(e));
    }
    for (r, _) in &files {
        let _ = std::fs::remove_file(src.join(r));
    }
    remove_empty_dirs(&src);
    Ok(Moved { files: files.len() as u64, bytes })
}

/// The files made (and the folders above them under `dst`) go to the owner of `dst`, so a move made by the system keeps the person's own files theirs. Silent when this process
/// may not change an owner (then they are already the process's own).
fn give_to_owner_of(dst: &Path, made: &[PathBuf]) {
    use std::os::unix::fs::MetadataExt;
    let Ok(md) = std::fs::metadata(dst) else { return };
    let (u, g) = (md.uid(), md.gid());
    for p in made {
        let _ = std::os::unix::fs::chown(p, Some(u), Some(g));
        for a in p.ancestors().skip(1).take_while(|a| *a != dst) {
            let _ = std::os::unix::fs::chown(a, Some(u), Some(g));
        }
    }
}

/// Every old folder of the home that holds files and has no unanswered snapshot moves into its new folder (one call at a sign-in). The answer lists what moved, or why
/// it did not: `(old, Ok(moved) | Err(words))`. The snapshots stay until the person confirms or rolls back.
pub fn move_old_home_folders(home: &Path) -> Vec<(&'static str, Result<Moved, String>)> {
    old_home_folders(home).into_iter().filter(|(o, _, _)| !home_move_exists(home, o)).map(|(o, _, _)| (o, move_home_folder(home, o).map_err(|e| e.to_string()))).collect()
}

/// Remove `dir` and the folders under it that are empty (a folder with anything left is kept).
fn remove_empty_dirs(dir: &Path) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir()) {
                remove_empty_dirs(&e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Put the old files back from the snapshot and remove what the move put into the new folder; the snapshot goes. Nothing to roll back: `NoRoot`.
pub fn rollback_home_move(home: &Path, from: &str) -> Result<(), RootError> {
    let to = new_of(from)?;
    if !home_move_exists(home, from) {
        return Err(RootError::NoRoot);
    }
    let snap = snap_of(home, from);
    let manifest = std::fs::read_to_string(snap.join("MANIFEST")).map_err(io)?;
    for line in manifest.lines() {
        let rel = Path::new(line);
        if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(RootError::Io("the snapshot is not readable".into()));
        }
        if let Some(p) = home.join(from).join(rel).parent() {
            std::fs::create_dir_all(p).map_err(io)?;
        }
        std::fs::copy(snap.join("data").join(rel), home.join(from).join(rel)).map_err(io)?;
        let _ = std::fs::remove_file(home.join(to).join(rel));
    }
    std::fs::remove_dir_all(&snap).map_err(io)
}

/// The person is satisfied: the snapshot is deleted and the move can no longer be rolled back.
pub fn confirm_home_move(home: &Path, from: &str) -> Result<(), RootError> {
    if !home_move_exists(home, from) {
        return Err(RootError::NoRoot);
    }
    std::fs::remove_dir_all(snap_of(home, from)).map_err(io)
}
