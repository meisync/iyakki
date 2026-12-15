//! The real [`PortFiles`] of this computer (F-SDK-1300): what the ports of SDK apps ask in place of the file system. The person's file rules are the
//! core's own (`scope::check_read` / `check_write` over the account's policy, which comes from the accounts and never from the program); every call
//! writes a line of the audit log by names (a file's name and size, never what is in it).

use std::path::{Path, PathBuf};

use iyakki_core_api::portfiles::{beside_name, check_config_name, check_plain_rel, FileStat, MAX_LISTED, MAX_READ};
use iyakki_core_api::PortFiles;
use iyakki_sec::policy::Policy;

use crate::corehandle::AgentCore;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

impl AgentCore {
    fn port_policy(&self, user: &str) -> Result<Policy, String> {
        self.terminals_policy(user).ok_or_else(|| format!("the core does not know the account {user}"))
    }

    pub(crate) fn port_audit(&self, user: &str, action: &str, detail: &str) {
        self.services_browser_audit(user, action, detail);
    }

    /// A path the person may read: absolute, and allowed by the file rules of the account.
    fn port_readable(&self, user: &str, path: &str) -> Result<(PathBuf, Policy), String> {
        let policy = self.port_policy(user)?;
        let p = PathBuf::from(path);
        if !p.is_absolute() || path.chars().any(char::is_control) {
            return Err(format!("{path} is not a full path"));
        }
        crate::scope::check_read(&policy, user, &p)?;
        Ok((p, policy))
    }
}

impl PortFiles for AgentCore {
    fn stat(&self, user: &str, path: &str) -> Result<FileStat, String> {
        let (p, _) = self.port_readable(user, path)?;
        let m = std::fs::metadata(&p).map_err(|e| format!("{path}: {e}"))?;
        Ok(FileStat { len: m.len(), is_file: m.is_file(), is_dir: m.is_dir() })
    }

    fn read(&self, user: &str, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let (p, _) = self.port_readable(user, path)?;
        let m = std::fs::metadata(&p).map_err(|e| format!("{path}: {e}"))?;
        let limit = max.min(MAX_READ);
        if !m.is_file() {
            return Err(format!("{path} is not a file"));
        }
        if m.len() > limit {
            return Err(format!("{path} is bigger than the {limit} bytes this read may carry"));
        }
        let b = std::fs::read(&p).map_err(|e| format!("{path}: {e}"))?;
        self.port_audit(user, "files.port.read", &format!("{} {} bytes", name_of(&p), b.len()));
        Ok(b)
    }

    fn list_ext(&self, user: &str, dir: &str, ext: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        let (d, _) = self.port_readable(user, dir)?;
        let mut v: Vec<(String, String)> = std::fs::read_dir(&d)
            .map_err(|e| format!("{dir}: {e}"))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)))
            .map(|p| (name_of(&p), p.display().to_string()))
            .collect();
        v.sort();
        v.truncate(max.min(MAX_LISTED));
        Ok(v)
    }

    fn list_dirs(&self, user: &str, dir: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        let (d, _) = self.port_readable(user, dir)?;
        let mut v: Vec<(String, String)> = std::fs::read_dir(&d)
            .map_err(|e| format!("{dir}: {e}"))?
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().display().to_string()))
            .collect();
        v.sort();
        v.truncate(max.min(MAX_LISTED));
        Ok(v)
    }

    fn remove_inside(&self, user: &str, base: &str, rel: &str) -> Result<(), String> {
        check_plain_rel(rel)?;
        let policy = self.port_policy(user)?;
        let b = std::fs::canonicalize(base).map_err(|e| format!("{base}: {e}"))?;
        let f = std::fs::canonicalize(b.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        if !f.starts_with(&b) || !f.is_file() {
            return Err(format!("{rel} is not a plain file inside that folder"));
        }
        // the person's own documents folder (named after them) and the shared one (for an administrator) are theirs to clear; anywhere else the file rules decide
        let folder = b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !(folder == user || (folder == "shared" && policy.manage_settings)) {
            crate::scope::check_write(&policy, user, &f)?;
        }
        std::fs::remove_file(&f).map_err(|e| format!("{rel}: {e}"))?;
        self.port_audit(user, "files.port.remove", &name_of(&f));
        Ok(())
    }

    fn write_copy_beside(&self, user: &str, path: &str, tag: &str, bytes: &[u8]) -> Result<String, String> {
        use std::io::Write;
        if bytes.len() as u64 > MAX_READ {
            return Err("that copy is bigger than a port may write".into());
        }
        let (_, policy) = self.port_readable(user, path)?;
        for n in 1..100 {
            let (dir, name) = beside_name(path, tag, n)?;
            let target = PathBuf::from(&dir).join(&name);
            crate::scope::check_write(&policy, user, &target)?;
            // create_new: a file that is there is never replaced, and a link planted at the name is not followed
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
                Ok(mut f) => {
                    return match f.write_all(bytes).and_then(|_| f.flush()) {
                        Ok(()) => {
                            self.port_audit(user, "files.port.write", &format!("{name} {} bytes", bytes.len()));
                            Ok(name)
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&target);
                            Err(format!("{name}: {e}"))
                        }
                    };
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("{name}: {e}")),
            }
        }
        Err("too many copies with this name already exist".into())
    }

    fn config_get(&self, user: &str, name: &str) -> Result<String, String> {
        check_config_name(name)?;
        self.port_policy(user)?;
        Ok(std::fs::read_to_string(self.config_path(name)).unwrap_or_default())
    }

    fn config_set(&self, user: &str, name: &str, text: &str) -> Result<(), String> {
        check_config_name(name)?;
        if !self.port_policy(user)?.manage_settings {
            self.port_audit(user, "files.port.config.refused", name);
            return Err(format!("only an administrator may change the {name} configuration"));
        }
        let p = self.config_path(name);
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| format!("{name}: {e}"))?;
        self.port_audit(user, "files.port.config.set", name);
        Ok(())
    }
}
