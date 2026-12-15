//! The person's saved choice of cameras for the Cameras app (owner 2026-12-04, Lenovo: "it has to save the config"). WHAT: [`SavedView`] keeps, per
//! person, the camera ids the person last opened with Show (at most [`MAX_CELLS`]), in `<data>/cameras/embed-view-<person>.json`, beside the
//! person's other embed setting (`embed-<person>.json`, the on/off switch). WHY: the view opened a list to tick at every start; a choice that is kept
//! opens again after a Close, a sign-out and a restart. HOW: the file is read afresh at each call; a write goes to a private temporary file (mode 0600)
//! and is renamed over the real one, so a crash leaves the old choice or the new one, never half of one; an empty choice removes the file; a damaged file
//! reads as "nothing saved". The file holds ids only: [`AgentCameras`](crate::embedcameras::AgentCameras) drops every id the person may not watch NOW
//! before it hands the list out. HOW to remove: delete this file and its `mod` line, and the two methods in `embedcameras.rs`.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use iyakki_core_api::cameras::MAX_CELLS;

/// Whether `user` may WATCH this camera (a USB camera of this computer, or one they own or are listed on): the rule of the live view, not of managing.
pub fn may_watch(v: &crate::cameras::View, user: &str) -> bool {
    v.kind == crate::cameras::Kind::Usb || v.owner == user || v.allowed.iter().any(|a| a == user)
}

/// One person's saved choice, over the data folder of the installation.
pub struct SavedView {
    path: Option<PathBuf>,
}

impl SavedView {
    pub fn new(data: &Path, user: &str) -> SavedView {
        let ok = !user.is_empty() && user.len() <= 48 && user.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        SavedView { path: ok.then(|| data.join("cameras").join(format!("embed-view-{user}.json"))) }
    }

    /// The ids as saved (not yet checked against what the person may watch now). Empty for no file, a damaged file or a name that cannot hold one.
    pub fn ids(&self) -> Vec<String> {
        let Some(p) = &self.path else { return Vec::new() };
        let Some(v) = std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return Vec::new() };
        v["cameras"].as_array().map(|a| a.iter().filter_map(|s| s.as_str()).map(str::to_string).take(MAX_CELLS).collect()).unwrap_or_default()
    }

    /// Keep these ids (already checked and without repeats); an empty list removes the file.
    pub fn put(&self, ids: &[String]) -> Result<(), String> {
        let p = self.path.as_ref().ok_or("that person name is not allowed")?;
        if ids.is_empty() {
            return match std::fs::remove_file(p) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        std::fs::create_dir_all(p.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("json.tmp");
        let body = serde_json::json!({ "cameras": ids }).to_string();
        let r = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(body.as_bytes()).and_then(|_| f.sync_all()));
        if let Err(e) = r {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        std::fs::rename(&tmp, p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }
}
