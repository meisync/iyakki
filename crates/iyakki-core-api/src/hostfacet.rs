//! What the Host files app asks of the core in place of the file system and the rules crate (F-SDK-1460, lane H): the computer's home folder as a
//! list, the shares (mounts), the import and the statistics jobs, the export of a file and the staging folder, each for ONE person.
//!
//! * The program (the UI) never lists, copies or counts a host file itself. The core holds the host home, the person's consent and shares, the
//!   destination folder of an import (the person's own `Uploads`, which the core names, never the program) and the jobs with their progress.
//! * Every path the program names is only a name: the core resolves it, refuses what is hidden, outside the host home or a link that leads out, and
//!   says so in words. A file is never replaced without asking; a share is read-only until writing is turned on.
//! * Names and counts, not the content of a file, go to the audit log.
//! * One statistics job and one import per person at a time; a second start while one runs is refused in words.

use serde::{Deserialize, Serialize};

/// The sentence for a core that serves no host files.
/// What a core says that copies only into the Uploads folder when asked for another folder (F-SDK-2701).
pub const NO_HOST_INTO: &str = "this core copies host files only into your Uploads folder";
pub const NO_HOST_FILES: &str = "this core serves no host files";
/// The biggest staged file (bytes the program hands to the core to keep for a save).
pub const MAX_STAGED: usize = 64 << 20;

/// A shared host folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfMount {
    pub name: String,
    pub path: String,
    pub write: bool,
}

/// One folder or file of a listing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfEntry {
    pub name: String,
    pub path: String,
}

/// What a host folder shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfListing {
    pub dir: String,
    pub shown: String,
    pub at_home: bool,
    pub parent: Option<String>,
    pub writable: bool,
    pub quick: Vec<(String, String)>,
    pub dirs: Vec<HfEntry>,
    pub files: Vec<HfEntry>,
}

/// What a folder holds, counted without reading the files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfStats {
    pub files: u64,
    pub bytes: u64,
    pub media: u64,
    pub capped: bool,
}

/// What a copy would do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HfPlan {
    pub files: usize,
    pub bytes: u64,
    pub conflicts: Vec<String>,
    pub refused: Vec<String>,
}

/// What to do with a file that is already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HfOnExists {
    Fail,
    KeepBoth,
    Replace,
}

/// A copy in progress, as the program polls it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HfCopy {
    Idle,
    Running { done: u64, total: u64 },
    /// Finished: how many files were copied and which share (if any) was stopped because the copy replaced it; or the sentence it stopped with.
    Done(Result<(usize, Option<String>), String>),
}

/// The host files of the person, as the app asks for them. Every call names the person (held to the one signed in over the socket).
pub trait HostFilesCore: Send + Sync {
    /// `Ok` when host files work on this computer, else the sentence why not.
    fn availability(&self, _user: &str) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    fn consented(&self, _user: &str) -> bool {
        false
    }
    fn consent(&self, _user: &str) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    /// The host computer's home folder.
    fn home(&self, _user: &str) -> Option<String> {
        None
    }
    /// How the destination of an import is said ("your Uploads folder").
    fn dest_label(&self, _user: &str) -> String {
        String::new()
    }
    fn mounts(&self, _user: &str) -> Vec<HfMount> {
        Vec::new()
    }
    fn listing(&self, _user: &str, _dir: &str) -> Result<HfListing, String> {
        Err(NO_HOST_FILES.into())
    }
    fn is_dir(&self, _user: &str, _path: &str) -> bool {
        false
    }
    fn resolve(&self, _user: &str, _path: &str) -> Option<String> {
        None
    }
    fn stats_start(&self, _user: &str, _dir: &str) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    fn stats_poll(&self, _user: &str) -> Option<HfStats> {
        None
    }
    /// What was chosen last for this folder: `Some(true)` link, `Some(false)` copy.
    fn remembered(&self, _user: &str, _folder: &str) -> Option<bool> {
        None
    }
    fn remember(&self, _user: &str, _folder: &str, _link: bool) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    fn link(&self, _user: &str, _folder: &str) -> Result<HfMount, String> {
        Err(NO_HOST_FILES.into())
    }
    fn set_write(&self, _user: &str, _name: &str, _on: bool) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    fn unlink(&self, _user: &str, _name: &str) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    fn plan(&self, _user: &str, _paths: &[String]) -> HfPlan {
        HfPlan { refused: vec![NO_HOST_FILES.into()], ..HfPlan::default() }
    }
    fn copy_start(&self, _user: &str, _paths: &[String], _on: HfOnExists, _then_unlink: Option<String>) -> Result<(), String> {
        Err(NO_HOST_FILES.into())
    }
    /// F-SDK-2701: what an import into the person's own folder `into` (relative to their files, `""` is Uploads) would do. A core that copies only into Uploads says so for any other folder.
    fn plan_into(&self, user: &str, paths: &[String], into: &str) -> HfPlan {
        if into.is_empty() {
            self.plan(user, paths)
        } else {
            HfPlan { refused: vec![NO_HOST_INTO.into()], ..HfPlan::default() }
        }
    }
    /// F-SDK-2701: start a copy into the person's own folder `into` (relative to their files, an existing folder, no `..`; `""` is Uploads, as `copy_start`). Additive: the default copies only into Uploads.
    fn copy_start_into(&self, user: &str, paths: &[String], into: &str, on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        if into.is_empty() {
            self.copy_start(user, paths, on, then_unlink)
        } else {
            Err(NO_HOST_INTO.into())
        }
    }
    fn copy_poll(&self, _user: &str) -> HfCopy {
        HfCopy::Idle
    }
    /// Save `src` (a file the person may read) as `name` inside the host folder `dir`; never replaces; answers the saved path.
    fn export(&self, _user: &str, _dir: &str, _name: &str, _src: &str) -> Result<String, String> {
        Err(NO_HOST_FILES.into())
    }
    /// Keep bytes under a plain name in the person's staging folder; answers the path.
    fn stage_bytes(&self, _user: &str, _name: &str, _bytes: &[u8]) -> Result<String, String> {
        Err(NO_HOST_FILES.into())
    }
}

/// A core with no host files: everything refused in words.
pub struct NoHostFiles;
impl HostFilesCore for NoHostFiles {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_without_the_facet_refuses_in_words_and_lists_nothing() {
        let n = NoHostFiles;
        assert_eq!(n.availability("ann").unwrap_err(), NO_HOST_FILES);
        assert!(!n.consented("ann") && n.home("ann").is_none() && n.mounts("ann").is_empty());
        assert!(n.listing("ann", "/").is_err() && n.link("ann", "/x").is_err() && n.copy_start("ann", &[], HfOnExists::Fail, None).is_err());
        assert_eq!(n.copy_poll("ann"), HfCopy::Idle);
        assert!(n.plan("ann", &["/x".into()]).refused[0].contains("no host files"));
    }
}
