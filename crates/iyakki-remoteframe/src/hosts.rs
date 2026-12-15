//! The private or local hosts an administrator allowed a frame to fetch (`<data>/remote-frame-hosts.json`). The file is only ever written after the
//! administrator's approval card (the chat tool `remote_frame_allow_host`); a host here is one name or address, never a pattern, and at most 64.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "remote-frame-hosts.json";
pub const MAX_HOSTS: usize = 64;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    hosts: Vec<String>,
}

pub struct AllowedHosts {
    path: PathBuf,
}

static WRITE: Mutex<()> = Mutex::new(());

/// One host as the list keeps it: lower case, letters, digits, dots, dashes, colons and underscores only.
pub fn clean(host: &str) -> Result<String, String> {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty() || h.len() > 253 || !h.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c)) {
        return Err(format!("{} is not a host name or address (no path, no wildcard)", host.chars().take(40).collect::<String>()));
    }
    Ok(h)
}

impl AllowedHosts {
    pub fn new(dir: &Path) -> AllowedHosts {
        AllowedHosts { path: dir.join(FILE) }
    }

    fn load(&self) -> Stored {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn list(&self) -> Vec<String> {
        self.load().hosts
    }

    pub fn contains(&self, host: &str) -> bool {
        clean(host).is_ok_and(|h| self.load().hosts.contains(&h))
    }

    fn save(&self, s: &Stored) -> Result<(), String> {
        let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = self.path.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }

    /// Allow one host. The caller has checked that an administrator approved.
    pub fn allow(&self, host: &str) -> Result<String, String> {
        let h = clean(host)?;
        let _w = WRITE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut s = self.load();
        if s.hosts.contains(&h) {
            return Ok(h);
        }
        if s.hosts.len() >= MAX_HOSTS {
            return Err(format!("{MAX_HOSTS} hosts are already allowed; forget one first"));
        }
        s.hosts.push(h.clone());
        self.save(&s)?;
        Ok(h)
    }

    pub fn forget(&self, host: &str) -> Result<bool, String> {
        let h = clean(host)?;
        let _w = WRITE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut s = self.load();
        let n = s.hosts.len();
        s.hosts.retain(|x| *x != h);
        let gone = s.hosts.len() != n;
        if gone {
            self.save(&s)?;
        }
        Ok(gone)
    }
}

/// The process-wide frame the browser front end serves, so the chat tools (which live below `iyakki-remote`) reach the same table of frames.
static GLOBAL: Mutex<Option<std::sync::Arc<crate::RemoteFrame>>> = Mutex::new(None);

pub fn install(f: std::sync::Arc<crate::RemoteFrame>) {
    *GLOBAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(f);
}

pub fn global() -> Option<std::sync::Arc<crate::RemoteFrame>> {
    GLOBAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}
