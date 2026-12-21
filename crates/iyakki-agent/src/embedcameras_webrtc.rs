//! D-CAM-WEBRTC-1216 (owner 2026-12-16): the person's camera WebRTC choices, kept by the core. WHAT: [`WebrtcFile`] keeps, per person, the camera the Browser's
//! calls use, the cameras whose "share as live stream" switch is on and the cameras that start without the card each time, in
//! `<data>/cameras/webrtc-<person>.json` beside the person's other camera settings. WHY: Settings, Cameras and the chat tool must agree and survive a sign-out and
//! a restart. HOW: the rules are the shared ones of `iyakki_core_api::cameras_webrtc`; the file is read afresh at each call, written to a private temporary file
//! (mode 0600) and renamed over the real one; a choice with everything off removes the file; a damaged file reads as "nothing chosen". The file holds ids only:
//! the status drops every id the person may not watch NOW. This module starts nothing: no stream, no picture (a start asks the camera card; planned rows).
//! HOW to remove: delete this file and its `mod` line, the two methods and the field in `embedcameras.rs`.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use iyakki_core_api::cameras_webrtc::WebrtcChoice;

pub struct WebrtcFile {
    path: Option<PathBuf>,
}

impl WebrtcFile {
    pub fn new(data: &Path, user: &str) -> WebrtcFile {
        let ok = !user.is_empty() && user.len() <= 48 && user.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        WebrtcFile { path: ok.then(|| data.join("cameras").join(format!("webrtc-{user}.json"))) }
    }

    /// The choice as saved (not yet checked against what the person may watch now). Nothing chosen for no file, a damaged file or a name that cannot hold one.
    pub fn get(&self) -> WebrtcChoice {
        let Some(p) = &self.path else { return WebrtcChoice::default() };
        std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<WebrtcChoice>(&t).ok()).unwrap_or_default()
    }

    pub fn put(&self, c: &WebrtcChoice) -> Result<(), String> {
        let p = self.path.as_ref().ok_or("that person name is not allowed")?;
        if c.is_empty() {
            return match std::fs::remove_file(p) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        std::fs::create_dir_all(p.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("json.tmp");
        let body = serde_json::to_string(c).map_err(|e| e.to_string())?;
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
