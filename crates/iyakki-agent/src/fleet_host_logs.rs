//! The host's copy of a finished job's log (F-FLEET-39), kept on disk (F-FLEET-43).
//!
//! WHAT: [`HostLogs`] holds the bytes of the log of a finished fleet job until the master has all of it. With a folder (`on_disk`, one per account/fleet) a
//! copy is a private file `<seq>-<sha-256 of the item id>.log`, so a restart of the host between the result and the last chunk does not lose the log, and
//! the item id is not in the file name; without one (`in_memory`, a test or a computer that has no data folder) it is kept in memory as before.
//! RULES: at most [`KEPT_LOGS`] copies (the oldest, by their sequence number, go first, also after a restart); a log over `MAX_LOG_BYTES` or one that looks
//! like a credential is never kept (not on disk and not in memory); `forget` removes the copy when the master has it. A disk that cannot be written says
//! so in the log and the copy is kept in memory for this run instead (the job's result is not lost by a full disk).
//! HOW TO REMOVE: delete this file and `fleet_host_logs_tests.rs`, their `mod` lines, and go back to the `Vec` in `fleet_work_exec.rs`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use iyakki_work_model::{Fence, WorkId, MAX_LOG_BYTES};
use serde::{Deserialize, Serialize};

use crate::ocipush::sha256_hex;

/// Finished job logs kept on the host until the master has them.
pub const KEPT_LOGS: usize = 16;

/// What a file holds: the item, the fence of the acknowledged result (once the master took the result), and the log.
#[derive(Serialize, Deserialize)]
struct Kept {
    work: WorkId,
    fence: Option<Fence>,
    log: String,
}

pub struct HostLogs {
    dir: Option<PathBuf>,
    mem: Mutex<Vec<(WorkId, String)>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn hash_of(work: &WorkId) -> String {
    sha256_hex(work.0.as_bytes())
}

impl HostLogs {
    pub fn in_memory() -> HostLogs {
        HostLogs { dir: None, mem: Mutex::new(vec![]) }
    }

    pub fn on_disk(dir: &Path) -> HostLogs {
        HostLogs { dir: Some(dir.to_path_buf()), mem: Mutex::new(vec![]) }
    }

    /// The files of the folder as (sequence number, hash, path), oldest first.
    fn files(&self) -> Vec<(u64, String, PathBuf)> {
        let Some(d) = &self.dir else { return vec![] };
        let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
        let mut v: Vec<(u64, String, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = name.strip_suffix(".log")?;
                let (seq, hash) = stem.split_once('-')?;
                Some((seq.parse().ok()?, hash.to_string(), e.path()))
            })
            .collect();
        v.sort();
        v
    }

    /// Keep the log of `work`. False: not kept (a credential, over the limit).
    pub fn keep(&self, work: &WorkId, text: &str) -> bool {
        if text.len() as u64 > MAX_LOG_BYTES || crate::credguard::detect(text).is_some() {
            return false;
        }
        self.forget(work);
        let Some(dir) = &self.dir else {
            let mut m = lock(&self.mem);
            m.push((work.clone(), text.to_string()));
            let extra = m.len().saturating_sub(KEPT_LOGS);
            m.drain(..extra);
            return true;
        };
        let files = self.files();
        let seq = files.last().map_or(1, |f| f.0 + 1);
        let path = dir.join(format!("{seq:010}-{}.log", hash_of(work)));
        let written = std::fs::create_dir_all(dir).and_then(|()| write_private(&path, &serde_json::to_string(&Kept { work: work.clone(), fence: None, log: text.to_string() }).unwrap_or_default()));
        if let Err(e) = written {
            log::warn!("fleet job log: could not keep the copy on disk ({e}); kept in memory for this run");
            let mut m = lock(&self.mem);
            m.push((work.clone(), text.to_string()));
            let extra = m.len().saturating_sub(KEPT_LOGS);
            m.drain(..extra);
            return true;
        }
        let files = self.files();
        let extra = files.len().saturating_sub(KEPT_LOGS);
        for f in &files[..extra] {
            let _ = std::fs::remove_file(&f.2);
        }
        true
    }

    /// The kept copy, if any.
    pub fn get(&self, work: &WorkId) -> Option<String> {
        if let Some((_, t)) = lock(&self.mem).iter().find(|(w, _)| w == work) {
            return Some(t.clone());
        }
        let h = hash_of(work);
        let f = self.files().into_iter().find(|f| f.1 == h)?;
        serde_json::from_str::<Kept>(&std::fs::read_to_string(f.2).ok()?).ok().map(|k| k.log)
    }

    /// The master acknowledged the result of `work` with this fence: remembered with the copy, so a restart can offer the log again.
    pub fn note_fence(&self, work: &WorkId, fence: Fence) {
        let h = hash_of(work);
        let Some(f) = self.files().into_iter().find(|f| f.1 == h) else { return };
        let Some(mut k) = std::fs::read_to_string(&f.2).ok().and_then(|t| serde_json::from_str::<Kept>(&t).ok()) else { return };
        k.fence = Some(fence);
        let tmp = f.2.with_extension("tmp");
        let wrote = serde_json::to_string(&k).map_err(std::io::Error::other).and_then(|t| write_private(&tmp, &t)).and_then(|()| std::fs::rename(&tmp, &f.2));
        if let Err(e) = wrote {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("fleet job log: could not note the fence ({e})");
        }
    }

    /// The kept copies whose result the master acknowledged: (item, fence of that result), oldest first. A copy with no fence is not offered.
    pub fn offers(&self) -> Vec<(WorkId, Fence)> {
        self.files().into_iter().filter_map(|f| serde_json::from_str::<Kept>(&std::fs::read_to_string(f.2).ok()?).ok()).filter_map(|k| Some((k.work, k.fence?))).collect()
    }

    /// The master has the whole log (or the copy is replaced): the copy goes.
    pub fn forget(&self, work: &WorkId) {
        lock(&self.mem).retain(|(w, _)| w != work);
        let h = hash_of(work);
        for f in self.files().into_iter().filter(|f| f.1 == h) {
            let _ = std::fs::remove_file(f.2);
        }
    }
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(text.as_bytes())
}

/// The folder that holds the kept logs of ONE fleet below `base` (R-13, D-SECR-13): the writer and the `collect_logs` reader both use it, so the master of
/// one fleet is never given the tail of another fleet's job log.
pub fn fleet_log_dir(base: &Path, fleet: &str) -> PathBuf {
    base.join(&crate::ocipush::sha256_hex(fleet.as_bytes())[..32])
}

/// The last `n` lines of the newest kept log under `dir` (one folder per fleet below it, files named by sequence number), oldest first; nothing when there is none (F-FLEET-28 `collect_logs`).
pub fn newest_log_tail(dir: &Path, n: u32) -> Vec<String> {
    let mut files = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p) } else if p.extension().is_some_and(|x| x == "log") { files.push(p) }
        }
    }
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    let Some(text) = files.last().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()).and_then(|v| v["log"].as_str().map(str::to_string)) else { return vec![] };
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(n as usize)..].to_vec()
}

#[cfg(test)]
#[path = "fleet_host_logs_tests.rs"]
mod tests;
