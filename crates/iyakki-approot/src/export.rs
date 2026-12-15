//! F-SDK-9905 / F-SDK-9104: a copy of an app's data the person can take before the data is deleted ("an export offered first"). WHAT: [`Roots::export`]
//! copies the regular files of a live (or kept) root into a new folder `<dest>/<app>-data[-N]/`, never over a folder that exists, never following a link, never
//! reading the limits or the retention list. WHY here: the one module that knows what is inside a root. HOW to remove: delete this file, its `mod` line and
//! the test `the_export_copies_every_file_of_the_root_keeps_the_folders_and_follows_no_link`.

use super::*;

/// What an export made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// The new folder.
    pub folder: PathBuf,
    pub files: u64,
    pub bytes: u64,
}

fn copy_tree(from: &Path, to: &Path, done: &mut Exported) -> Result<(), RootError> {
    mkdir_private(to)?;
    for e in std::fs::read_dir(from).map_err(io)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let Ok(md) = std::fs::symlink_metadata(&src) else { continue };
        if md.is_dir() {
            copy_tree(&src, &dst, done)?;
        } else if md.is_file() {
            let n = std::fs::copy(&src, &dst).map_err(io)?;
            done.files += 1;
            done.bytes += n;
        }
        // a link or a device is left out: an export never follows a link out of the root
    }
    Ok(())
}

impl Roots {
    /// Copy the data of `app` (its live root, else its kept one) into a new folder under `dest`.
    pub fn export(&self, app: &str, dest: &Path) -> Result<Exported, RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        let src = [self.live(app), self.kept(app)].into_iter().find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())).ok_or(RootError::NoRoot)?;
        mkdir_private(dest)?;
        let mut target = dest.join(format!("{app}-data"));
        let mut n = 1;
        while std::fs::symlink_metadata(&target).is_ok() {
            n += 1;
            target = dest.join(format!("{app}-data-{n}"));
        }
        let mut done = Exported { folder: target.clone(), files: 0, bytes: 0 };
        if let Err(e) = copy_tree(&src, &target, &mut done) {
            let _ = std::fs::remove_dir_all(&target);
            return Err(e);
        }
        Ok(done)
    }
}
