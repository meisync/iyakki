//! The strategy each workspace keeps (D-IDE-STRATEGY-1): one small file in the developer-mode folder (outside the workspace, so an agent cannot widen its
//! own strategy by writing a file), read by the AI IDE chat panel, the workspace list and the chat tools `strategy_status` and `strategy_set`.
//!
//! A workspace with no entry is Manual, unless the person kept "Auto-approve safe" for it with the old Approvals toggle: [`migrated`] reads that
//! old pin file once, so an old choice stays what it was (ask -> Manual, auto-approve -> Auto).
//! HOW TO REMOVE: delete this file, its tests and the `pub mod` line.

use crate::strategy::Strategy;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file name inside the developer-mode folder.
pub const FILE: &str = "strategy-workspaces.json";

pub const SPEC: iyakki_schema::Spec = iyakki_schema::Spec { name: "workspace strategy", current: 1, migrations: &[iyakki_schema::Migration { to: 1, what: "stamp the first layout", run: |_| {} }] };

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Entry {
    /// The saved word of the [`Strategy`] (`manual`, `accept-edits`, `plan`, `auto`, `hands-off`).
    pub strategy: String,
    pub by: String,
    pub since: i64,
    /// The Hands-off box "teardown and delete in the workspace's own namespace": `None` is a workspace set up before the picker (its namespace
    /// setting stands as it was), `Some(false)` is the unticked box (no namespace card is answered), `Some(true)` is ticked.
    #[serde(default)]
    pub teardown: Option<bool>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct File {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    workspaces: BTreeMap<String, Entry>,
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}

pub struct StrategyStore {
    path: PathBuf,
}

fn key_of(w: &Path) -> String {
    std::fs::canonicalize(w).unwrap_or_else(|_| w.to_path_buf()).to_string_lossy().into_owned()
}

/// The folder's own name (never the whole path: no home folders in the list or the audit).
pub fn short_name(w: &Path) -> String {
    w.file_name().and_then(|n| n.to_str()).unwrap_or("workspace").to_string()
}

impl StrategyStore {
    /// `devmode_dir` is the developer-mode folder (`<data>/devmode`).
    pub fn open(devmode_dir: &Path) -> StrategyStore {
        StrategyStore { path: devmode_dir.join(FILE) }
    }

    fn load(&self) -> File {
        iyakki_schema::load_typed::<File>(&SPEC, &self.path, iyakki_schema::now_secs()).1
    }

    /// The kept strategy of the workspace (`None`: none kept yet, so Manual).
    pub fn get(&self, workspace: &Path) -> Option<Strategy> {
        self.load().workspaces.get(&key_of(workspace)).and_then(|e| Strategy::from_saved(&e.strategy))
    }

    /// Keep the strategy of the workspace. It writes only the word: what Hands-off pre-approves has its own stores and cards.
    pub fn set(&self, user: &str, workspace: &Path, s: Strategy, now: i64) -> Result<(), String> {
        self.set_with(user, workspace, s, if s == Strategy::HandsOff { Some(false) } else { None }, now)
    }

    /// [`StrategyStore::set`] with the teardown box said (`None` leaves a pre-picker workspace as it was).
    pub fn set_with(&self, user: &str, workspace: &Path, s: Strategy, teardown: Option<bool>, now: i64) -> Result<(), String> {
        let mut file = self.load();
        file.schema = SPEC.current;
        file.workspaces.insert(key_of(workspace), Entry { strategy: s.name().to_string(), by: user.to_string(), since: now, teardown });
        iyakki_schema::save_typed(&SPEC, &self.path, &file, 0o600)
    }

    /// Whether the teardown box is ticked (`None`: no choice kept, the workspace's namespace setting stands).
    pub fn teardown(&self, workspace: &Path) -> Option<bool> {
        self.load().workspaces.get(&key_of(workspace)).and_then(|e| e.teardown)
    }

    /// Every workspace with a kept strategy: (the folder's whole path as kept, the strategy), for the workspace list.
    pub fn list(&self) -> Vec<(String, Strategy)> {
        self.load().workspaces.iter().filter_map(|(k, e)| Strategy::from_saved(&e.strategy).map(|s| (k.clone(), s))).collect()
    }
}

/// What a workspace runs as: the kept strategy, else the old toggle's kept choice (`pinned`: the person kept "Auto-approve safe" here), else Manual.
pub fn migrated(kept: Option<Strategy>, pinned: bool) -> Strategy {
    kept.unwrap_or(if pinned { Strategy::Auto } else { Strategy::Manual })
}
