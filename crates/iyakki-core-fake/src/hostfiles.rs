//! `HostFilesCore` in memory (F-SDK-1460): a made-up host computer (files by full path under one home folder), the shares and consents per person,
//! the files an import brought in and the files an export wrote, and the log of what the core would audit. The rules are the real core's in small:
//! only the host home, never a hidden name, a share is read-only until writing is turned on, a file is never replaced.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use iyakki_core_api::hostfacet::{HfCopy, HfEntry, HfListing, HfMount, HfOnExists, HfPlan, HfStats, MAX_STAGED};
use iyakki_core_api::HostFilesCore;

#[derive(Default)]
struct State {
    home: Option<String>,
    on: bool,
    users: BTreeSet<String>,
    files: BTreeMap<String, Vec<u8>>,
    consent: BTreeSet<String>,
    mounts: BTreeMap<String, Vec<HfMount>>,
    imported: BTreeMap<String, Vec<String>>,
    /// F-SDK-2701: `(user, folder, name)` of what an import into a folder of the person's own files copied.
    imported_into: Vec<(String, String, String)>,
    pending: BTreeMap<String, (usize, Option<String>)>,
    counting: BTreeMap<String, String>,
    staged: BTreeMap<String, Vec<u8>>,
    saved: BTreeMap<String, Vec<u8>>,
    log: Vec<String>,
}

#[derive(Default)]
pub struct FakeHostFiles(Mutex<State>);

fn lk(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeHostFiles {
    /// Turn host files on with this home folder; the people named know the core.
    pub fn set_up(&self, home: &str, users: &[&str]) {
        let mut s = lk(&self.0);
        s.home = Some(home.to_string());
        s.on = true;
        s.users = users.iter().map(|u| (*u).to_string()).collect();
    }
    pub fn put(&self, path: &str, bytes: &[u8]) {
        lk(&self.0).files.insert(path.to_string(), bytes.to_vec());
    }
    /// What the core's audit log would hold, as `user action detail`.
    pub fn log(&self) -> Vec<String> {
        lk(&self.0).log.clone()
    }
    /// F-SDK-2701: what was copied into a folder other than Uploads: `(folder, name)`.
    pub fn imported_into(&self, user: &str) -> Vec<(String, String)> {
        lk(&self.0).imported_into.iter().filter(|(u, ..)| u == user).map(|(_, f, n)| (f.clone(), n.clone())).collect()
    }
    /// What an import brought into `user`'s Uploads folder, by name.
    pub fn imported(&self, user: &str) -> Vec<String> {
        lk(&self.0).imported.get(user).cloned().unwrap_or_default()
    }
    /// A file an export wrote on the host, by path.
    pub fn saved(&self, path: &str) -> Option<Vec<u8>> {
        lk(&self.0).saved.get(path).cloned()
    }
    pub fn staged(&self, user: &str, name: &str) -> Option<Vec<u8>> {
        lk(&self.0).staged.get(&format!("{user}/{name}")).cloned()
    }
    fn ready(s: &State, user: &str) -> Result<String, String> {
        if !s.users.contains(user) {
            return Err(format!("the core does not know the account {user}"));
        }
        if !s.on {
            return Err("host files are off".into());
        }
        s.home.clone().ok_or_else(|| "The computer's home folder could not be found.".into())
    }
    fn inside(home: &str, path: &str) -> Result<(), String> {
        let rel = path.strip_prefix(home).and_then(|r| if r.is_empty() { Some(r) } else { r.strip_prefix('/') });
        match rel {
            None => Err(format!("{path} is outside your host home folder ({home}).")),
            Some(r) if r.split('/').any(|n| n.starts_with('.') || n == "..") => Err(format!("{path} is in a hidden folder, which host files never reach.")),
            Some(_) => Ok(()),
        }
    }
}

impl HostFilesCore for FakeHostFiles {
    fn availability(&self, user: &str) -> Result<(), String> {
        Self::ready(&lk(&self.0), user).map(|_| ())
    }
    fn consented(&self, user: &str) -> bool {
        lk(&self.0).consent.contains(user)
    }
    fn consent(&self, user: &str) -> Result<(), String> {
        let mut s = lk(&self.0);
        Self::ready(&s, user)?;
        s.consent.insert(user.to_string());
        s.log.push(format!("{user} host.consent"));
        Ok(())
    }
    fn home(&self, user: &str) -> Option<String> {
        Self::ready(&lk(&self.0), user).ok()
    }
    fn dest_label(&self, _user: &str) -> String {
        "your Uploads folder".into()
    }
    fn mounts(&self, user: &str) -> Vec<HfMount> {
        lk(&self.0).mounts.get(user).cloned().unwrap_or_default()
    }
    fn listing(&self, user: &str, dir: &str) -> Result<HfListing, String> {
        let s = lk(&self.0);
        let home = Self::ready(&s, user)?;
        let dir = if Self::inside(&home, dir).is_ok() { dir.trim_end_matches('/').to_string() } else { home.clone() };
        let prefix = format!("{dir}/");
        let (mut dirs, mut files) = (BTreeSet::new(), Vec::new());
        for p in s.files.keys().filter(|p| Self::inside(&home, p).is_ok()) {
            if let Some(rest) = p.strip_prefix(&prefix) {
                match rest.split_once('/') {
                    Some((d, _)) => {
                        dirs.insert(d.to_string());
                    }
                    None => files.push(HfEntry { name: rest.to_string(), path: p.clone() }),
                }
            }
        }
        let mine = s.mounts.get(user).cloned().unwrap_or_default();
        let writable = mine.iter().filter(|m| dir.starts_with(&m.path)).max_by_key(|m| m.path.len()).is_none_or(|m| m.write);
        let shown = if dir == home { "~".to_string() } else { format!("~{}", &dir[home.len()..]) };
        let parent = (dir != home).then(|| dir.rsplit_once('/').map_or(home.clone(), |(p, _)| p.to_string())).filter(|p| Self::inside(&home, p).is_ok());
        Ok(HfListing { at_home: dir == home, dir: dir.clone(), shown, parent, writable, quick: vec![("Home".into(), home)], dirs: dirs.into_iter().map(|d| HfEntry { path: format!("{dir}/{d}"), name: d }).collect(), files })
    }
    fn is_dir(&self, user: &str, path: &str) -> bool {
        let s = lk(&self.0);
        Self::ready(&s, user).and_then(|h| Self::inside(&h, path)).is_ok() && s.files.keys().any(|p| p.starts_with(&format!("{}/", path.trim_end_matches('/'))))
    }
    fn resolve(&self, user: &str, path: &str) -> Option<String> {
        let s = lk(&self.0);
        let h = Self::ready(&s, user).ok()?;
        Self::inside(&h, path).ok().map(|()| path.trim_end_matches('/').to_string())
    }
    fn stats_start(&self, user: &str, dir: &str) -> Result<(), String> {
        let mut s = lk(&self.0);
        let h = Self::ready(&s, user)?;
        Self::inside(&h, dir)?;
        s.counting.insert(user.to_string(), dir.trim_end_matches('/').to_string());
        Ok(())
    }
    fn stats_poll(&self, user: &str) -> Option<HfStats> {
        let mut s = lk(&self.0);
        let dir = s.counting.remove(user)?;
        let prefix = format!("{dir}/");
        let here: Vec<(&String, &Vec<u8>)> = s.files.iter().filter(|(p, _)| p.starts_with(&prefix) || **p == dir).collect();
        let media = here.iter().filter(|(p, _)| p.rsplit('.').next().is_some_and(|e| ["mp3", "flac", "mp4", "jpg", "png"].contains(&e))).count() as u64;
        Some(HfStats { files: here.len() as u64, bytes: here.iter().map(|(_, b)| b.len() as u64).sum(), media, capped: false })
    }
    fn remembered(&self, _user: &str, _folder: &str) -> Option<bool> {
        None
    }
    fn remember(&self, user: &str, folder: &str, _link: bool) -> Result<(), String> {
        let s = lk(&self.0);
        let h = Self::ready(&s, user)?;
        Self::inside(&h, folder)
    }
    fn link(&self, user: &str, folder: &str) -> Result<HfMount, String> {
        let mut s = lk(&self.0);
        let h = Self::ready(&s, user)?;
        Self::inside(&h, folder)?;
        if folder.trim_end_matches('/') == h {
            return Err("The home folder itself cannot be shared.".into());
        }
        let name = folder.rsplit('/').next().unwrap_or(folder).to_string();
        let m = HfMount { name: name.clone(), path: folder.trim_end_matches('/').to_string(), write: false };
        s.mounts.entry(user.to_string()).or_default().push(m.clone());
        s.log.push(format!("{user} host.mount.add host:{name} read-only"));
        Ok(m)
    }
    fn set_write(&self, user: &str, name: &str, on: bool) -> Result<(), String> {
        let mut s = lk(&self.0);
        Self::ready(&s, user)?;
        let m = s.mounts.get_mut(user).and_then(|v| v.iter_mut().find(|m| m.name == name)).ok_or_else(|| format!("there is no share called {name}"))?;
        m.write = on;
        s.log.push(format!("{user} host.mount.mode host:{name} {}", if on { "read-write" } else { "read-only" }));
        Ok(())
    }
    fn unlink(&self, user: &str, name: &str) -> Result<(), String> {
        let mut s = lk(&self.0);
        Self::ready(&s, user)?;
        let v = s.mounts.entry(user.to_string()).or_default();
        let n = v.len();
        v.retain(|m| m.name != name);
        if v.len() == n {
            return Err(format!("there is no share called {name}"));
        }
        s.log.push(format!("{user} host.mount.remove host:{name}"));
        Ok(())
    }
    fn plan(&self, user: &str, paths: &[String]) -> HfPlan {
        let s = lk(&self.0);
        let h = match Self::ready(&s, user) {
            Ok(h) => h,
            Err(e) => return HfPlan { refused: vec![e], ..HfPlan::default() },
        };
        let mut p = HfPlan::default();
        for path in paths {
            match Self::inside(&h, path) {
                Err(e) => p.refused.push(e),
                Ok(()) => {
                    for (f, b) in s.files.iter().filter(|(f, _)| *f == path || f.starts_with(&format!("{path}/"))) {
                        p.files += 1;
                        p.bytes += b.len() as u64;
                        let name = f.rsplit('/').next().unwrap_or(f).to_string();
                        if s.imported.get(user).is_some_and(|v| v.contains(&name)) {
                            p.conflicts.push(name);
                        }
                    }
                }
            }
        }
        p
    }
    fn copy_start(&self, user: &str, paths: &[String], _on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        let plan = self.plan(user, paths);
        if let Some(r) = plan.refused.first() {
            lk(&self.0).log.push(format!("{user} host.import.refused"));
            return Err(r.clone());
        }
        let mut s = lk(&self.0);
        let names: Vec<String> = paths.iter().flat_map(|p| s.files.keys().filter(|f| *f == p || f.starts_with(&format!("{p}/"))).map(|f| f.rsplit('/').next().unwrap_or(f).to_string()).collect::<Vec<_>>()).collect();
        let n = names.len();
        s.imported.entry(user.to_string()).or_default().extend(names);
        s.pending.insert(user.to_string(), (n, then_unlink));
        Ok(())
    }
    fn plan_into(&self, user: &str, paths: &[String], into: &str) -> HfPlan {
        if let Err(e) = plain_into(into) {
            return HfPlan { refused: vec![e], ..HfPlan::default() };
        }
        self.plan(user, paths)
    }
    fn copy_start_into(&self, user: &str, paths: &[String], into: &str, on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        plain_into(into)?;
        let before = lk(&self.0).imported.get(user).map_or(0, Vec::len);
        self.copy_start(user, paths, on, then_unlink)?;
        if !into.is_empty() {
            // what this copy added went into `into`, not into Uploads
            let mut s = lk(&self.0);
            let added: Vec<String> = s.imported.get_mut(user).map(|v| v.split_off(before)).unwrap_or_default();
            s.imported_into.extend(added.into_iter().map(|n| (user.to_string(), into.to_string(), n)));
        }
        Ok(())
    }
    fn copy_poll(&self, user: &str) -> HfCopy {
        let mut s = lk(&self.0);
        let Some((n, un)) = s.pending.remove(user) else { return HfCopy::Idle };
        s.log.push(format!("{user} host.import {n} files"));
        let unlinked = un.filter(|name| s.mounts.get_mut(user).is_some_and(|v| { let k = v.len(); v.retain(|m| &m.name != name); v.len() < k }));
        HfCopy::Done(Ok((n, unlinked)))
    }
    fn export(&self, user: &str, dir: &str, name: &str, src: &str) -> Result<String, String> {
        let mut s = lk(&self.0);
        let h = Self::ready(&s, user)?;
        Self::inside(&h, dir)?;
        if name.is_empty() || name.contains('/') || name.starts_with('.') {
            return Err("Type a plain file name (no folders, not starting with a dot).".into());
        }
        if let Some(m) = s.mounts.get(user).and_then(|v| v.iter().filter(|m| dir.starts_with(&m.path)).max_by_key(|m| m.path.len())) {
            if !m.write {
                return Err(format!("host:{} is shared read-only; turn writing on for it first.", m.name));
            }
        }
        let to = format!("{}/{name}", dir.trim_end_matches('/'));
        if s.files.contains_key(&to) || s.saved.contains_key(&to) {
            return Err(format!("{name} already exists there. Choose another name (or add a number); nothing was replaced."));
        }
        let bytes = s.files.get(src).cloned().ok_or_else(|| format!("permission denied: {src}"))?;
        s.saved.insert(to.clone(), bytes);
        s.log.push(format!("{user} host.export {name}"));
        Ok(to)
    }
    fn stage_bytes(&self, user: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        let mut s = lk(&self.0);
        if !s.users.contains(user) {
            return Err(format!("the core does not know the account {user}"));
        }
        if bytes.len() > MAX_STAGED {
            return Err("too big".into());
        }
        let clean = name.rsplit('/').next().unwrap_or("file").to_string();
        s.staged.insert(format!("{user}/{clean}"), bytes.to_vec());
        Ok(format!("/data/host-out/{user}/{clean}"))
    }
}

/// The folder an import may go into: the person's own files by a plain relative name.
fn plain_into(into: &str) -> Result<(), String> {
    if into.is_empty() || (!into.starts_with('/') && !into.contains(['\0', '\\']) && into.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.starts_with('.'))) {
        Ok(())
    } else {
        Err("Choose a folder of your own files by its plain name (no .., no hidden folders).".into())
    }
}
