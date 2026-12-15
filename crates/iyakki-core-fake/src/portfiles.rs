//! `PortFiles` in memory (F-SDK-1300): made-up files by full path, the people who may read below a folder, the administrators, and the machine's config.
//! The rules are the real core's in small: a person reads only below a folder somebody allowed for them, only an administrator writes the config.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use iyakki_core_api::portfiles::{beside_name, check_config_name, check_plain_rel, FileStat, MAX_LISTED, MAX_READ};
use iyakki_core_api::PortFiles;

#[derive(Default)]
struct State {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    may_read: Vec<(String, String)>,
    admins: BTreeSet<String>,
    read_only: Vec<String>,
    config: BTreeMap<String, String>,
    log: Vec<String>,
}

#[derive(Default)]
pub struct FakePortFiles(Mutex<State>);

fn lk(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakePortFiles {
    /// A file with these bytes (its folders exist from now on).
    pub fn put(&self, path: &str, bytes: &[u8]) {
        let mut s = lk(&self.0);
        s.files.insert(path.to_string(), bytes.to_vec());
        let mut at = path;
        while let Some((up, _)) = at.rsplit_once('/') {
            if up.is_empty() {
                break;
            }
            s.dirs.insert(up.to_string());
            at = up;
        }
    }
    /// `user` may read everything below `prefix`.
    pub fn allow_read(&self, user: &str, prefix: &str) {
        lk(&self.0).may_read.push((user.to_string(), prefix.to_string()));
    }
    pub fn make_admin(&self, user: &str) {
        lk(&self.0).admins.insert(user.to_string());
    }
    /// Nobody writes below `prefix` (the file rules refuse it).
    pub fn make_read_only(&self, prefix: &str) {
        lk(&self.0).read_only.push(prefix.to_string());
    }
    /// The bytes of a made-up file.
    pub fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        lk(&self.0).files.get(path).cloned()
    }
    pub fn has(&self, path: &str) -> bool {
        lk(&self.0).files.contains_key(path)
    }
    /// What the fake wrote to its audit log, as `action detail`.
    pub fn log(&self) -> Vec<String> {
        lk(&self.0).log.clone()
    }
    fn readable(s: &State, user: &str, path: &str) -> Result<(), String> {
        let ok = path.starts_with('/') && !path.split('/').any(|n| n == "..") && s.may_read.iter().any(|(u, p)| u == user && (path == p || path.starts_with(&format!("{}/", p.trim_end_matches('/')))));
        if ok { Ok(()) } else { Err(format!("permission denied: {path}")) }
    }
}

impl PortFiles for FakePortFiles {
    fn stat(&self, user: &str, path: &str) -> Result<FileStat, String> {
        let s = lk(&self.0);
        Self::readable(&s, user, path)?;
        match s.files.get(path) {
            Some(b) => Ok(FileStat { len: b.len() as u64, is_file: true, is_dir: false }),
            None if s.dirs.contains(path) => Ok(FileStat { len: 0, is_file: false, is_dir: true }),
            None => Err(format!("{path}: No such file or directory")),
        }
    }
    fn read(&self, user: &str, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let mut s = lk(&self.0);
        Self::readable(&s, user, path)?;
        let b = s.files.get(path).cloned().ok_or_else(|| format!("{path} is not a file"))?;
        if b.len() as u64 > max.min(MAX_READ) {
            return Err(format!("{path} is bigger than the {} bytes this read may carry", max.min(MAX_READ)));
        }
        s.log.push(format!("files.port.read {} {} bytes", path.rsplit('/').next().unwrap_or(path), b.len()));
        Ok(b)
    }
    fn list_ext(&self, user: &str, dir: &str, ext: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        let s = lk(&self.0);
        Self::readable(&s, user, dir)?;
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let mut v: Vec<(String, String)> = s
            .files
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix).filter(|r| !r.contains('/') && r.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext))).map(|r| (r.to_string(), p.clone())))
            .collect();
        v.sort();
        v.truncate(max.min(MAX_LISTED));
        Ok(v)
    }
    fn list_dirs(&self, user: &str, dir: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        let s = lk(&self.0);
        Self::readable(&s, user, dir)?;
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        let mut v: Vec<(String, String)> = s.dirs.iter().filter_map(|p| p.strip_prefix(&prefix).filter(|r| !r.contains('/')).map(|r| (r.to_string(), p.clone()))).collect();
        v.sort();
        v.truncate(max.min(MAX_LISTED));
        Ok(v)
    }
    fn remove_inside(&self, user: &str, base: &str, rel: &str) -> Result<(), String> {
        check_plain_rel(rel)?;
        let mut s = lk(&self.0);
        let path = format!("{}/{rel}", base.trim_end_matches('/'));
        Self::readable(&s, user, &path)?;
        if s.files.remove(&path).is_none() {
            return Err(format!("{rel} is not a plain file inside that folder"));
        }
        s.log.push(format!("files.port.remove {}", rel.rsplit('/').next().unwrap_or(rel)));
        Ok(())
    }
    fn write_copy_beside(&self, user: &str, path: &str, tag: &str, bytes: &[u8]) -> Result<String, String> {
        let mut s = lk(&self.0);
        Self::readable(&s, user, path)?;
        if bytes.len() as u64 > MAX_READ {
            return Err("that copy is bigger than a port may write".into());
        }
        for n in 1..100 {
            let (dir, name) = beside_name(path, tag, n)?;
            if s.read_only.iter().any(|p| dir == *p || dir.starts_with(&format!("{}/", p.trim_end_matches('/')))) {
                return Err(format!("permission denied: {dir}"));
            }
            let full = format!("{dir}/{name}");
            if s.files.contains_key(&full) {
                continue;
            }
            s.files.insert(full, bytes.to_vec());
            s.log.push(format!("files.port.write {name}"));
            return Ok(name);
        }
        Err("too many copies with this name already exist".into())
    }
    fn config_get(&self, _user: &str, name: &str) -> Result<String, String> {
        check_config_name(name)?;
        Ok(lk(&self.0).config.get(name).cloned().unwrap_or_default())
    }
    fn config_set(&self, user: &str, name: &str, text: &str) -> Result<(), String> {
        check_config_name(name)?;
        let mut s = lk(&self.0);
        if !s.admins.contains(user) {
            s.log.push(format!("files.port.config.refused {name}"));
            return Err(format!("only an administrator may change the {name} configuration"));
        }
        s.config.insert(name.to_string(), text.to_string());
        s.log.push(format!("files.port.config.set {name}"));
        Ok(())
    }
}
