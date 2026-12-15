//! What the frame (mode 1) asks of this machine: the administrator's list of allowed private hosts, the audit log, the clock and the resolver.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use iyakki_remoteframe::{AllowedHosts, FrameEnv};

pub struct CoreFrameEnv {
    hosts: AllowedHosts,
    audit: Arc<dyn iyakki_agent_api::AuditApi>,
    start: Instant,
    /// F-SDK-9997: the home folder of a person (where `Downloads` is); `None` keeps no downloads.
    home_of: Option<HomeOf>,
}

/// A person's home folder.
pub type HomeOf = Arc<dyn Fn(&str) -> std::path::PathBuf + Send + Sync>;

impl CoreFrameEnv {
    pub fn new(dir: &Path, audit: Arc<dyn iyakki_agent_api::AuditApi>) -> CoreFrameEnv {
        CoreFrameEnv { hosts: AllowedHosts::new(dir), audit, start: Instant::now(), home_of: None }
    }

    /// F-SDK-9997: where a downloaded file goes: `home_of(person)/Downloads`.
    pub fn with_downloads(mut self, home_of: HomeOf) -> CoreFrameEnv {
        self.home_of = Some(home_of);
        self
    }
}

impl FrameEnv for CoreFrameEnv {
    fn host_allowed(&self, host: &str) -> bool {
        self.hosts.contains(host)
    }

    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        (host, 0u16).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default()
    }

    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.record(who, action, detail);
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// F-SDK-9997: the file goes into `Downloads` of the person's own home, under a name that is one plain file name (no separator, no leading dot, no
    /// control character), never over an older file (`name (1).ext`), with no execute bit. The frame never opens it.
    fn save_download(&self, who: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let home_of = self.home_of.as_ref().ok_or("this machine keeps no downloads from a frame")?;
        if !iyakki_sec::policy::valid_username(who) {
            return Err("that is not a person's name".into());
        }
        if name.is_empty() || name.starts_with('.') || name.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
            return Err("that is not a plain file name".into());
        }
        // F-SDK-9574: the standard folder the core names for a download
        let folder = iyakki_approot::default_folder_of(iyakki_approot::StandardUse::BrowserDownload);
        let dir = home_of(who).join(folder);
        std::fs::create_dir_all(&dir).map_err(|e| format!("the {folder} folder could not be made: {e}"))?;
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.to_string(), String::new()),
        };
        for n in 0..1000u32 {
            let candidate = if n == 0 { name.to_string() } else { format!("{stem} ({n}){ext}") };
            match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(dir.join(&candidate)) {
                Ok(mut f) => {
                    f.write_all(bytes).and_then(|()| f.sync_all()).map_err(|e| format!("the file could not be written: {e}"))?;
                    return Ok(format!("{folder}/{candidate}"));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("the file could not be made: {e}")),
            }
        }
        Err(format!("too many files with that name in {folder}"))
    }

    /// F-SDK-1751: a file of the person's own home folder for a form's file field: a relative path of plain parts (no `..`, no root), resolved with links
    /// followed and still inside the home, a regular file, at most 5 MB (checked before it is read).
    fn read_upload(&self, who: &str, path: &str) -> Result<(String, Vec<u8>), String> {
        use std::path::Component;
        let home_of = self.home_of.as_ref().ok_or("this machine sends no file from a frame")?;
        if !iyakki_sec::policy::valid_username(who) {
            return Err("that is not a person's name".into());
        }
        let rel = Path::new(path);
        if path.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err("name the file by its path in your home folder (no .. and no leading /)".into());
        }
        let home = home_of(who).canonicalize().map_err(|_| "your home folder is not there".to_string())?;
        let full = home.join(rel).canonicalize().map_err(|_| "that file is not in your home folder".to_string())?;
        if !full.starts_with(&home) {
            return Err("That file is outside your home folder.".into());
        }
        let meta = std::fs::metadata(&full).map_err(|_| "that file could not be read".to_string())?;
        if !meta.is_file() {
            return Err("that is not a file".into());
        }
        if meta.len() as usize > iyakki_remoteframe::forms::MAX_FILE_BYTES {
            return Err("That file is larger than a frame sends (5 MB).".into());
        }
        let bytes = std::fs::read(&full).map_err(|e| format!("that file could not be read: {e}"))?;
        let name = full.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
        Ok((name, bytes))
    }
}

#[cfg(test)]
#[path = "frameenv_tests.rs"]
mod tests;
