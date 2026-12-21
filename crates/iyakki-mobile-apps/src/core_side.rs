//! The computer's real side of the two browsers (F-MOB-182, EXPERIMENTAL): [`FilesBrowse`] is a [`BrowsePort`] and [`FilesMatrix`] a
//! [`FeaturePort`] built from the SDK's own two ports, the person's workspace list ([`AgentsPort`]) and the core's files port
//! ([`FilesPort`]). Nothing here touches a file or a device: the files port is the core's call, which keeps the person's rights, asks its own
//! permission for a folder of the home, and audits. No new scope. A workspace is reached by the name the core gives it, never by a path from
//! the phone; the phone's path is cleaned first (`browse::clean_path`) and joined under that folder.
//!
//! LIMITS (said, not hidden): the files port reads whole text files, so a file over 1 MB is refused in the core's words (ranges are the core's
//! change, F-MOB-174); it gives no change time, so the listing shows none; a folder outside the person's home is not reached.

use crate::browse::{BrowsePort, DirEntry};
use crate::features::FeaturePort;
use iyakki_ui_sdk::agentinbox::{AgentRun, AgentsPort};
use iyakki_ui_sdk::files::{FilesError, FilesPort};
use iyakki_ui_sdk::work::WorkError;

/// The most a text file read for a preview or for the matrix may hold.
pub const READ_MAX: usize = 1024 * 1024;
pub const MATRIX_MAX: usize = 16 * 1024 * 1024;

fn werr(e: FilesError) -> WorkError {
    match e {
        FilesError::Unavailable => WorkError::Unavailable,
        other => WorkError::Refused(other.sentence()),
    }
}

/// The folder of workspace `space` relative to the home, or the sentence why there is none.
fn folder_of(agents: &mut dyn AgentsPort, home: &str, space: &str) -> Result<String, WorkError> {
    let all = agents.workspaces()?;
    let w = all.iter().find(|w| w.session == space).ok_or_else(|| WorkError::Refused("This computer has no workspace of that name.".into()))?;
    if w.folder.is_empty() {
        return Err(WorkError::Refused("This workspace has no folder on this computer.".into()));
    }
    let home = home.trim_end_matches('/');
    let rel = if home.is_empty() { w.folder.trim_start_matches('/') } else { w.folder.strip_prefix(home).filter(|r| r.is_empty() || r.starts_with('/')).ok_or_else(|| WorkError::Refused("This workspace is outside your home folder, so the phone cannot browse it.".into()))?.trim_start_matches('/') };
    let clean = crate::browse::clean_path(rel).map_err(|s| WorkError::Refused(s.into()))?;
    Ok(clean)
}

fn join(folder: &str, path: &str) -> String {
    match (folder.is_empty(), path.is_empty()) {
        (true, _) => path.to_string(),
        (_, true) => folder.to_string(),
        _ => format!("{folder}/{path}"),
    }
}

/// Folders, files and runs of a workspace through the core's own ports. `home` is the person's home as the workspace list writes folders
/// (empty: folders are already relative to it).
pub struct FilesBrowse<'a> {
    agents: &'a mut dyn AgentsPort,
    files: &'a mut dyn FilesPort,
    home: String,
}

impl<'a> FilesBrowse<'a> {
    pub fn new(agents: &'a mut dyn AgentsPort, files: &'a mut dyn FilesPort, home: &str) -> FilesBrowse<'a> {
        FilesBrowse { agents, files, home: home.to_string() }
    }
}

impl BrowsePort for FilesBrowse<'_> {
    fn dir(&mut self, space: &str, path: &str) -> Result<Vec<DirEntry>, WorkError> {
        let at = join(&folder_of(self.agents, &self.home, space)?, path);
        let l = self.files.list(&at).map_err(werr)?;
        Ok(l.entries.into_iter().map(|e| DirEntry { name: e.name, dir: e.is_dir, size: e.size, mtime: 0 }).collect())
    }
    fn file(&mut self, space: &str, path: &str) -> Result<(Vec<u8>, u64), WorkError> {
        let at = join(&folder_of(self.agents, &self.home, space)?, path);
        let text = self.files.read_text(&at, READ_MAX).map_err(werr)?;
        let size = text.len() as u64;
        Ok((text.into_bytes(), size))
    }
    fn runs(&mut self, space: &str) -> Result<Vec<AgentRun>, WorkError> {
        Ok(self.agents.agents()?.runs.into_iter().filter(|r| r.workspace == space).collect())
    }
}

/// The feature matrix of the first workspace (in the core's order) that holds a readable FEATURES.md. No row offers a call yet: the core has no
/// map from a row to a call, so Run or Open is refused until it has one (F-MOB-187 stays honest).
pub struct FilesMatrix<'a> {
    agents: &'a mut dyn AgentsPort,
    files: &'a mut dyn FilesPort,
    home: String,
}

impl<'a> FilesMatrix<'a> {
    pub fn new(agents: &'a mut dyn AgentsPort, files: &'a mut dyn FilesPort, home: &str) -> FilesMatrix<'a> {
        FilesMatrix { agents, files, home: home.to_string() }
    }
}

impl FeaturePort for FilesMatrix<'_> {
    fn matrix(&mut self) -> Result<String, WorkError> {
        let spaces = self.agents.workspaces()?;
        for w in spaces {
            let Ok(folder) = folder_of(self.agents, &self.home, &w.session) else { continue };
            if let Ok(t) = self.files.read_text(&join(&folder, "FEATURES.md"), MATRIX_MAX) {
                return Ok(t);
            }
        }
        Err(WorkError::Refused("No workspace on this computer has a feature matrix the phone may read.".into()))
    }
    fn action(&mut self, _id: &str) -> Option<String> {
        None
    }
    fn act(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Refused("The core offers no call for this feature yet.".into()))
    }
}
