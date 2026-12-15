//! The real [`HostFilesCore`] of this computer (F-SDK-1460): the Host files app's listing, shares, import jobs, export and staging, done by the core
//! for the one person signed in. The program never touches the host's files: every path it names is canonicalised here and must be inside the host
//! home and not hidden (`hostfiles::inside_home`), the destination of an import is the person's own `Uploads` folder (named by the core), the file
//! that is exported must be readable by the person's file rules, and the audit lines are written here (names and counts, never contents).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use iyakki_core_api::hostfacet::{HfCopy, HfEntry, HfListing, HfMount, HfOnExists, HfPlan, HfStats, MAX_STAGED};
use iyakki_core_api::{FileScope, HostFilesCore};
use iyakki_shared::hostfiles as hf;

use crate::corehandle::{AgentCore, LocalFileScope};

pub(crate) struct Copy {
    progress: Arc<AtomicU64>,
    total: u64,
    rx: Receiver<Result<Vec<PathBuf>, String>>,
    then_unlink: Option<String>,
    dest: PathBuf,
}

/// The jobs the core runs for the people at the Host files app: one statistics count and one import each.
#[derive(Default)]
pub struct HostJobs {
    pub(crate) stats: Mutex<HashMap<String, Receiver<hf::FolderStats>>>,
    pub(crate) copies: Mutex<HashMap<String, Copy>>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

const NO_HOME: &str = "The computer's home folder could not be found.";

impl AgentCore {
    fn hf_known(&self, user: &str) -> Result<(), String> {
        self.terminals_policy(user).map(|_| ()).ok_or_else(|| format!("the core does not know the account {user}"))
    }

    fn hf_ready(&self, user: &str) -> Result<PathBuf, String> {
        self.hf_known(user)?;
        if !hf::enabled() {
            return Err(hf::UNAVAILABLE.to_string());
        }
        hf::host_home().ok_or_else(|| NO_HOME.to_string())
    }

    fn hf_dest(&self, user: &str) -> PathBuf {
        LocalFileScope.home_root_for_writes(user, self.data_root()).join("Uploads")
    }

    /// F-SDK-2701: the person's own folder `into` (relative to their files; "" is Uploads): an existing folder inside their files, no `..`, not hidden, not through a link that leaves them.
    fn hf_dest_into(&self, user: &str, into: &str) -> Result<PathBuf, String> {
        if into.is_empty() {
            return Ok(self.hf_dest(user));
        }
        let root = LocalFileScope.home_root_for_writes(user, self.data_root());
        let plain = !into.starts_with('/') && !into.contains(['\0', '\\']) && into.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.starts_with('.'));
        if !plain {
            return Err("Choose a folder of your own files by its plain name (no .., no hidden folders).".into());
        }
        let real_root = std::fs::canonicalize(&root).map_err(|_| "Your files folder could not be found.".to_string())?;
        let real = std::fs::canonicalize(root.join(into)).map_err(|_| format!("There is no folder {into} in your files."))?;
        if !real.starts_with(&real_root) || !real.is_dir() {
            return Err(format!("{into} is not a folder inside your files."));
        }
        Ok(real)
    }

    fn hf_mounts(&self, user: &str) -> Vec<hf::HostMount> {
        hf::active_mounts(self.data_root(), user)
    }

    /// A host path the person names: real, inside the host home, not hidden.
    fn hf_inside(&self, home: &Path, path: &str) -> Result<PathBuf, String> {
        let real = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
        hf::inside_home(home, &real)?;
        Ok(real)
    }

    /// The sources of an import: real, inside the host home, not hidden. The good ones and a sentence for each refused one.
    fn hf_sources(&self, home: &Path, paths: &[String]) -> (Vec<PathBuf>, Vec<String>) {
        let (mut ok, mut refused) = (Vec::new(), Vec::new());
        for p in paths {
            match self.hf_inside(home, p) {
                Ok(r) => ok.push(r),
                Err(e) => refused.push(e),
            }
        }
        (ok, refused)
    }
}

/// The plain file name a person may save under: no folders, no leading dot.
fn check_save_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') || name == ".." {
        return Err("Type a plain file name (no folders, not starting with a dot).".into());
    }
    Ok(name.to_string())
}

impl HostFilesCore for AgentCore {
    fn availability(&self, user: &str) -> Result<(), String> {
        self.hf_known(user)?;
        if hf::enabled() { Ok(()) } else { Err(hf::UNAVAILABLE.to_string()) }
    }

    fn consented(&self, user: &str) -> bool {
        self.hf_known(user).is_ok() && self.data_root().join(format!("host-consent-{user}")).exists()
    }

    fn consent(&self, user: &str) -> Result<(), String> {
        self.hf_known(user)?;
        std::fs::write(self.data_root().join(format!("host-consent-{user}")), "agreed\n").map_err(|e| e.to_string())?;
        self.port_audit(user, "host.consent", "the explanation was accepted");
        Ok(())
    }

    fn home(&self, user: &str) -> Option<String> {
        self.hf_ready(user).ok().map(|h| text(&h))
    }

    fn dest_label(&self, _user: &str) -> String {
        "your Uploads folder".into()
    }

    fn mounts(&self, user: &str) -> Vec<HfMount> {
        if self.hf_known(user).is_err() {
            return Vec::new();
        }
        self.hf_mounts(user).into_iter().map(|m| HfMount { name: m.name, path: m.path, write: m.write }).collect()
    }

    fn listing(&self, user: &str, dir: &str) -> Result<HfListing, String> {
        let home = self.hf_ready(user)?;
        // only real folders inside the host home, never a hidden one
        let dir = match std::fs::canonicalize(dir) {
            Ok(r) if r.is_dir() && hf::inside_home(&home, &r).is_ok() => r,
            _ => home.clone(),
        };
        let mounts = self.hf_mounts(user);
        let writable = mounts.iter().filter(|m| dir.starts_with(&m.path)).max_by_key(|m| m.path.len()).is_none_or(|m| m.write);
        let mut quick = vec![("Home".to_string(), text(&home))];
        for n in ["Documents", "Downloads", "Music", "Pictures", "Videos"] {
            if home.join(n).is_dir() {
                quick.push((n.to_string(), text(&home.join(n))));
            }
        }
        let (mut dirs, mut files): (Vec<HfEntry>, Vec<HfEntry>) = (Vec::new(), Vec::new());
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten().take(5000) {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(real) = std::fs::canonicalize(e.path()) else { continue };
                if hf::inside_home(&home, &real).is_err() {
                    continue; // a link that leads out
                }
                match std::fs::metadata(&real) {
                    Ok(m) if m.is_dir() => dirs.push(HfEntry { name, path: text(&real) }),
                    Ok(m) if m.is_file() => files.push(HfEntry { name, path: text(&real) }),
                    _ => {}
                }
            }
        }
        dirs.sort_by(|a, b| a.name.cmp(&b.name));
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let shown = dir.strip_prefix(&home).map_or_else(|_| dir.display().to_string(), |r| if r.as_os_str().is_empty() { "~".to_string() } else { format!("~/{}", r.display()) });
        let parent = if dir != home { dir.parent().filter(|p| hf::inside_home(&home, p).is_ok()).map(text) } else { None };
        Ok(HfListing { at_home: dir == home, dir: text(&dir), shown, parent, writable, quick, dirs, files })
    }

    fn is_dir(&self, user: &str, path: &str) -> bool {
        self.hf_ready(user).ok().and_then(|h| self.hf_inside(&h, path).ok()).is_some_and(|p| p.is_dir())
    }

    fn resolve(&self, user: &str, path: &str) -> Option<String> {
        let home = self.hf_ready(user).ok()?;
        self.hf_inside(&home, path).ok().map(|p| text(&p))
    }

    fn stats_start(&self, user: &str, dir: &str) -> Result<(), String> {
        let home = self.hf_ready(user)?;
        let d = self.hf_inside(&home, dir)?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(hf::folder_stats(&d));
        });
        lk(&self.host_jobs.stats).insert(user.to_string(), rx);
        Ok(())
    }

    fn stats_poll(&self, user: &str) -> Option<HfStats> {
        let mut g = lk(&self.host_jobs.stats);
        let s = g.get(user)?.try_recv().ok()?;
        g.remove(user);
        Some(HfStats { files: s.files, bytes: s.bytes, media: s.media, capped: s.capped })
    }

    fn remembered(&self, user: &str, folder: &str) -> Option<bool> {
        self.hf_known(user).ok()?;
        hf::remembered_choice(self.data_root(), user, Path::new(folder)).map(|c| c == hf::Choice::Link)
    }

    fn remember(&self, user: &str, folder: &str, link: bool) -> Result<(), String> {
        let home = self.hf_ready(user)?;
        let f = self.hf_inside(&home, folder)?;
        hf::remember_choice(self.data_root(), user, &f, if link { hf::Choice::Link } else { hf::Choice::Copy });
        Ok(())
    }

    fn link(&self, user: &str, folder: &str) -> Result<HfMount, String> {
        let home = self.hf_ready(user)?;
        let mut m = hf::HostMounts::load(self.data_root(), user);
        let mount = m.add(&home, folder, None, false)?;
        self.port_audit(user, "host.mount.add", &format!("host:{} {} read-only", mount.name, mount.path));
        hf::remember_choice(self.data_root(), user, Path::new(folder), hf::Choice::Link);
        Ok(HfMount { name: mount.name, path: mount.path, write: mount.write })
    }

    fn set_write(&self, user: &str, name: &str, on: bool) -> Result<(), String> {
        self.hf_ready(user)?;
        let mut m = hf::HostMounts::load(self.data_root(), user);
        m.set_write(name, on)?;
        self.port_audit(user, "host.mount.mode", &format!("host:{name} {}", if on { "read-write" } else { "read-only" }));
        Ok(())
    }

    fn unlink(&self, user: &str, name: &str) -> Result<(), String> {
        self.hf_ready(user)?;
        let mut m = hf::HostMounts::load(self.data_root(), user);
        m.remove(name)?;
        self.port_audit(user, "host.mount.remove", &format!("host:{name}"));
        Ok(())
    }

    fn plan(&self, user: &str, paths: &[String]) -> HfPlan {
        self.plan_into(user, paths, "")
    }

    fn plan_into(&self, user: &str, paths: &[String], into: &str) -> HfPlan {
        let home = match self.hf_ready(user) {
            Ok(h) => h,
            Err(e) => return HfPlan { refused: vec![e], ..HfPlan::default() },
        };
        let dest = match self.hf_dest_into(user, into) {
            Ok(d) => d,
            Err(e) => return HfPlan { refused: vec![e], ..HfPlan::default() },
        };
        let (ok, mut refused) = self.hf_sources(&home, paths);
        let p = hf::plan_import(&ok, &dest);
        refused.extend(p.refused);
        HfPlan { files: p.items.len(), bytes: p.total, conflicts: p.conflicts.iter().map(|c| text(c)).collect(), refused }
    }

    fn copy_start(&self, user: &str, paths: &[String], on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        self.copy_start_into(user, paths, "", on, then_unlink)
    }

    fn copy_start_into(&self, user: &str, paths: &[String], into: &str, on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        let home = self.hf_ready(user)?;
        let dest = self.hf_dest_into(user, into)?;
        if lk(&self.host_jobs.copies).contains_key(user) {
            return Err("a copy is already running or its end was not read yet; wait for it to finish".into());
        }
        let (ok, refused) = self.hf_sources(&home, paths);
        if let Some(r) = refused.first() {
            self.port_audit(user, "host.import.refused", r.rsplit('/').next().unwrap_or(r));
            return Err(r.clone());
        }
        let plan = hf::plan_import(&ok, &dest);
        let on = match on {
            HfOnExists::Fail => hf::OnExists::Fail,
            HfOnExists::KeepBoth => hf::OnExists::KeepBoth,
            HfOnExists::Replace => hf::OnExists::Replace,
        };
        let progress = Arc::new(AtomicU64::new(0));
        let (tx, rx) = channel();
        let (p2, d2, pl) = (progress.clone(), dest.clone(), plan.clone());
        std::thread::spawn(move || {
            let _ = tx.send(hf::run_import(&pl, &d2, on, &p2));
        });
        lk(&self.host_jobs.copies).insert(user.to_string(), Copy { progress, total: plan.total, rx, then_unlink, dest });
        Ok(())
    }

    fn copy_poll(&self, user: &str) -> HfCopy {
        let (result, total, then_unlink, dest) = {
            let mut g = lk(&self.host_jobs.copies);
            let Some(c) = g.get(user) else { return HfCopy::Idle };
            let Ok(result) = c.rx.try_recv() else {
                return HfCopy::Running { done: c.progress.load(Ordering::Relaxed), total: c.total };
            };
            let Some(Copy { total, then_unlink, dest, .. }) = g.remove(user) else { return HfCopy::Idle };
            (result, total, then_unlink, dest)
        };
        match result {
            Ok(files) => {
                self.port_audit(user, "host.import", &format!("{} files, {} bytes into {}", files.len(), total, dest.display()));
                let mut unlinked = None;
                if let Some(name) = then_unlink {
                    let mut m = hf::HostMounts::load(self.data_root(), user);
                    if m.remove(&name).is_ok() {
                        self.port_audit(user, "host.mount.remove", &format!("host:{name} (converted to a copy)"));
                        unlinked = Some(name);
                    }
                }
                HfCopy::Done(Ok((files.len(), unlinked)))
            }
            Err(e) => HfCopy::Done(Err(e)),
        }
    }

    fn export(&self, user: &str, dir: &str, name: &str, src: &str) -> Result<String, String> {
        let home = self.hf_ready(user)?;
        let name = check_save_name(name)?;
        let real_dir = self.hf_inside(&home, dir)?;
        if let Some(m) = self.hf_mounts(user).iter().filter(|m| real_dir.starts_with(&m.path)).max_by_key(|m| m.path.len()) {
            if !m.write {
                return Err(format!("host:{} is shared read-only; turn writing on for it first.", m.name));
            }
        }
        // what leaves the account must be a file the person's own file rules let them read
        let policy = self.terminals_policy(user).ok_or_else(|| format!("the core does not know the account {user}"))?;
        let from = PathBuf::from(src);
        if !from.is_absolute() {
            return Err(format!("{src} is not a full path"));
        }
        crate::scope::check_read(&policy, user, &from)?;
        let to = real_dir.join(&name);
        match hf::export_file(&from, &to, hf::OnExists::Fail) {
            Ok(p) => {
                self.port_audit(user, "host.export", &format!("{} -> {}", from.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), p.display()));
                Ok(text(&p))
            }
            Err(e) if e.contains("already exists") => {
                self.port_audit(user, "host.export.refused", &format!("{} exists", to.display()));
                Err(format!("{name} already exists there. Choose another name (or add a number); nothing was replaced."))
            }
            Err(e) => Err(e),
        }
    }

    fn stage_bytes(&self, user: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.hf_known(user)?;
        if bytes.len() > MAX_STAGED {
            return Err(format!("{} bytes is more than the {} bytes a staged file may carry", bytes.len(), MAX_STAGED));
        }
        let clean: String = Path::new(name).file_name().map_or("file".to_string(), |n| n.to_string_lossy().into_owned());
        let out = self.data_root().join("host-out").join(user);
        std::fs::create_dir_all(&out).and_then(|_| std::fs::write(out.join(&clean), bytes)).map_err(|e| e.to_string())?;
        self.port_audit(user, "host.stage", &format!("{clean} {} bytes", bytes.len()));
        Ok(text(&out.join(&clean)))
    }
}
