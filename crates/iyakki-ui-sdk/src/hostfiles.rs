//! The HOST FILES port: what the Host files app may ask the core for (F-SDK-920). An SDK app never touches the computer the window runs on
//! (the core rule): it is handed a [`HostFilesPort`], and the port is the shell's (the rules crate behind the core: no I/O beyond the granted host
//! folders, the browser rooted at the host home, `..` stops there, hidden folders and links that lead out are never listed, nothing is copied over
//! a file without asking, a shared folder is read-only until writing is on for it).
//!
//! Paths are plain strings the port hands out and takes back; the app never builds one from user text except the name of a file to save, which the
//! port checks ([`check_save_name`]). The port writes the audit lines itself (`host.consent`, `host.import`, `host.mount.add`, `host.mount.remove`,
//! `host.mount.mode`, `host.export`, `host.export.refused`) so no screen can forget one. [`MemHostFiles`] is a made-up computer for tests and the
//! preview: a tree of folders and files in memory, an account folder the copies land in, the shared folders and the consent.
//! The older dialog (`iyakki-tile-hostfiles`) did the same things on a real disk; the words here are its words.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Shown when host files are off (the OS image, a browser): the same sentence the rules crate gives.
pub const UNAVAILABLE_SENTENCE: &str = "Host files work only in the desktop window. In the OS image there is no host computer: use the Files app.";

/// A shared host folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub name: String,
    pub path: String,
    pub write: bool,
}

/// One folder or file of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: String,
}

/// What a host folder shows: its real path, how to say it, the ways out of it and what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub dir: String,
    /// `~` or `~/Music/Album`.
    pub shown: String,
    pub at_home: bool,
    /// The folder above, when it is still inside the host home.
    pub parent: Option<String>,
    /// A copy may be saved here (not inside a read-only shared folder).
    pub writable: bool,
    /// Home and the usual folders that exist: (label, path).
    pub quick: Vec<(String, String)>,
    pub dirs: Vec<Entry>,
    pub files: Vec<Entry>,
}

/// What a folder holds, counted without reading the files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
    pub media: u64,
    pub capped: bool,
}

impl Stats {
    /// "8 files · 0 MB · mostly music, video or pictures".
    pub fn hint(&self) -> String {
        let mb = self.bytes as f64 / (1 << 20) as f64;
        format!(
            "{}{} files · {} · {}",
            if self.capped { "over " } else { "" },
            self.files,
            if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") },
            if self.files > 0 && self.media * 2 > self.files { "mostly music, video or pictures" } else { "mixed files" }
        )
    }

    /// Link when it is big (over 200 MB or 500 files) or mostly media, else copy.
    pub fn default_choice(&self) -> Choice {
        if self.capped || self.bytes > 200 << 20 || self.files > 500 || (self.files > 0 && self.media * 2 > self.files) {
            Choice::Link
        } else {
            Choice::Copy
        }
    }
}

/// How a folder is brought in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Share it read-only where it is.
    Link,
    /// Copy it into the account.
    Copy,
}

/// What to do with a file that is already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnExists {
    Fail,
    KeepBoth,
    Replace,
}

/// What a copy would do, before it starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanInfo {
    pub files: usize,
    pub bytes: u64,
    /// Names that already exist in the destination.
    pub conflicts: Vec<String>,
    /// Files refused, each with its reason.
    pub refused: Vec<String>,
}

/// A copy in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyState {
    Idle,
    Running { done: u64, total: u64 },
    /// Finished: how many files were copied and which share (if any) was stopped because the copy replaced it; or the sentence it stopped with.
    Done(Result<CopyDone, String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyDone {
    pub files: usize,
    pub unlinked: Option<String>,
}

/// The plain file name a person may save under: no folders, no leading dot.
pub fn check_save_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.starts_with('.') || name == ".." {
        return Err("Type a plain file name (no folders, not starting with a dot).".into());
    }
    Ok(name.to_string())
}

/// The sentence for a name that is taken: nothing was replaced.
pub fn exists_sentence(name: &str) -> String {
    format!("{name} already exists there. Choose another name (or add a number); nothing was replaced.")
}

/// What the Host files app asks of the core. Every call may be refused with a sentence.
pub trait HostFilesPort {
    /// `Ok` when host files work here, else why not.
    fn availability(&mut self) -> Result<(), String>;
    /// Whether this person has read and accepted what host files allows.
    fn consented(&mut self) -> bool;
    /// The person accepted the explanation (recorded).
    fn consent(&mut self);
    /// The host home folder, when there is one.
    fn home(&mut self) -> Option<String>;
    /// Where an import lands, in words ("your Uploads folder").
    fn dest_label(&mut self) -> String;
    /// F-SDK-2701: send the next import into the folder `into` of the person's own files (relative; `label` is its name in words, "your music folder") instead of Uploads, or back to
    /// Uploads with `None`. True when the port can: the default cannot (a port that copies only into Uploads), so the app says so and copies nothing.
    fn set_destination(&mut self, _into: Option<(String, String)>) -> bool {
        false
    }
    fn mounts(&mut self) -> Vec<Mount>;
    /// A folder of the host; a path that is not a real folder inside the home gives the home.
    fn listing(&mut self, dir: &str) -> Result<Listing, String>;
    /// Whether this (already real) host path is a folder.
    fn is_dir(&mut self, path: &str) -> bool;
    /// Make a dropped or picked path real (links resolved); `None` when it cannot be read.
    fn resolve(&mut self, path: &str) -> Option<String>;
    fn stats_start(&mut self, dir: &str);
    fn stats_poll(&mut self) -> Option<Stats>;
    fn remembered(&mut self, folder: &str) -> Option<Choice>;
    fn remember(&mut self, folder: &str, c: Choice);
    /// Share this folder read-only where it is (remembers the choice).
    fn link(&mut self, folder: &str) -> Result<Mount, String>;
    fn set_write(&mut self, name: &str, on: bool) -> Result<(), String>;
    fn unlink(&mut self, name: &str) -> Result<(), String>;
    fn plan(&mut self, paths: &[String]) -> PlanInfo;
    /// Start a copy off the screen thread; `then_unlink` stops that share when the copy has finished.
    fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>);
    fn copy_poll(&mut self) -> CopyState;
    /// Save an account file into a host folder under a name; never replaces. Returns where it went.
    fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String>;
    /// Put bytes in the account's out folder under a plain name, ready for `export`.
    fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String>;
}

// ---------------------------------------------------------------------------------------------------------------------------------------------
// The made-up computer

#[derive(Default)]
struct Mem {
    enabled: bool,
    consent: bool,
    home: String,
    /// path -> size of every file of the made-up host
    files: BTreeMap<String, u64>,
    /// path -> text of a file (when a test cares)
    text: BTreeMap<String, String>,
    dirs: BTreeSet<String>,
    /// listed nowhere: a link that leads out of the home
    outside_links: BTreeSet<String>,
    mounts: Vec<Mount>,
    choices: BTreeMap<String, Choice>,
    /// the account's destination: name -> text
    dest: BTreeMap<String, String>,
    audit: Vec<(String, String)>,
    stats: Option<(Stats, u32)>,
    stats_delay: u32,
    copy: Option<(CopyState, u32)>,
    copy_delay: u32,
    copy_total: u64,
    started: Vec<(Vec<String>, OnExists, Option<String>)>,
    /// F-SDK-2701: the folder the next import goes into, as `(relative folder, words)`; none is Uploads.
    into: Option<(String, String)>,
    /// F-SDK-2701: the folder of each copy that was started (parallel to `started`).
    started_into: Vec<Option<String>>,
    refuse_link: Option<String>,
}

/// A computer in memory (clones share it, so a test keeps a handle while the app owns the other).
#[derive(Clone)]
pub struct MemHostFiles(Rc<RefCell<Mem>>);

fn base(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn parent(p: &str) -> Option<&str> {
    p.rfind('/').map(|i| &p[..i]).filter(|s| !s.is_empty())
}

fn inside(home: &str, p: &str) -> bool {
    p == home || p.strip_prefix(home).is_some_and(|r| r.starts_with('/'))
}

impl MemHostFiles {
    /// A computer with the home `/host`, host files on and the explanation already accepted.
    pub fn new() -> MemHostFiles {
        let m = MemHostFiles(Rc::new(RefCell::new(Mem { enabled: true, consent: true, home: "/host".into(), ..Mem::default() })));
        m.0.borrow_mut().dirs.insert("/host".into());
        m
    }

    /// The same computer before the person accepted the explanation.
    pub fn without_consent() -> MemHostFiles {
        let m = MemHostFiles::new();
        m.0.borrow_mut().consent = false;
        m
    }

    /// Host files off, as in the OS image.
    pub fn unavailable() -> MemHostFiles {
        let m = MemHostFiles::new();
        m.0.borrow_mut().enabled = false;
        m
    }

    /// A small example the preview and the golden frames use: Documents, Music/Album with eight songs, a Small folder, a hidden folder and a link out.
    pub fn example() -> MemHostFiles {
        let m = MemHostFiles::new();
        for d in ["Documents", "Music/Album", "Small", ".ssh"] {
            m.add_dir(&format!("/host/{d}"));
        }
        m.add_file("/host/Documents/a.csv", 8, "id\n1\n");
        m.add_file("/host/Documents/b.txt", 1, "b");
        m.add_file("/host/.ssh/id_rsa", 6, "secret");
        for i in 0..8 {
            m.add_file(&format!("/host/Music/Album/t{i}.mp3"), 100, "x");
        }
        m.add_file("/host/Small/n.txt", 1, "n");
        m.add_file("/host/Small/m.csv", 4, "a\n1\n");
        m.add_outside_link("/host/etc");
        m
    }

    pub fn add_dir(&self, path: &str) {
        let mut m = self.0.borrow_mut();
        let mut p = path.to_string();
        while !p.is_empty() {
            m.dirs.insert(p.clone());
            match parent(&p) {
                Some(q) => p = q.to_string(),
                None => break,
            }
        }
    }

    /// A file with a size (bytes) and its text.
    pub fn add_file(&self, path: &str, size: u64, text: &str) {
        if let Some(p) = parent(path) {
            self.add_dir(p);
        }
        let mut m = self.0.borrow_mut();
        m.files.insert(path.to_string(), size);
        m.text.insert(path.to_string(), text.to_string());
    }

    /// A folder entry that leads out of the host home: it is never listed.
    pub fn add_outside_link(&self, path: &str) {
        self.0.borrow_mut().outside_links.insert(path.to_string());
    }

    /// A file that already exists in the destination.
    pub fn put_dest(&self, name: &str, text: &str) {
        self.0.borrow_mut().dest.insert(name.to_string(), text.to_string());
    }

    pub fn dest_text(&self, name: &str) -> Option<String> {
        self.0.borrow().dest.get(name).cloned()
    }

    pub fn dest_names(&self) -> Vec<String> {
        self.0.borrow().dest.keys().cloned().collect()
    }

    pub fn host_text(&self, path: &str) -> Option<String> {
        self.0.borrow().text.get(path).cloned()
    }

    pub fn remove_host_folder(&self, path: &str) {
        let mut m = self.0.borrow_mut();
        m.dirs.retain(|d| !inside(path, d));
        let gone: Vec<String> = m.files.keys().filter(|f| inside(path, f)).cloned().collect();
        for g in gone {
            m.files.remove(&g);
            m.text.remove(&g);
        }
    }

    /// The audit lines so far: (action, detail).
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }

    pub fn audit_actions(&self) -> Vec<String> {
        self.0.borrow().audit.iter().map(|a| a.0.clone()).collect()
    }

    pub fn shared(&self) -> Vec<Mount> {
        self.0.borrow().mounts.clone()
    }

    pub fn consented_now(&self) -> bool {
        self.0.borrow().consent
    }

    /// How many polls a folder count and a copy need before they answer (0: at the first poll). Lets a test see the screens in between.
    pub fn set_delays(&self, stats: u32, copy: u32) {
        let mut m = self.0.borrow_mut();
        m.stats_delay = stats;
        m.copy_delay = copy;
    }

    /// Every copy that was started: the paths, what to do with files that exist, the share to stop.
    /// F-SDK-2701: the folder each started copy went into (`None`: Uploads).
    pub fn started_into(&self) -> Vec<Option<String>> {
        self.0.borrow().started_into.clone()
    }

    pub fn started(&self) -> Vec<(Vec<String>, OnExists, Option<String>)> {
        self.0.borrow().started.clone()
    }

    /// Make `link` fail with this sentence.
    pub fn refuse_link(&self, why: Option<&str>) {
        self.0.borrow_mut().refuse_link = why.map(String::from);
    }

    fn writable_here(m: &Mem, dir: &str) -> bool {
        m.mounts.iter().filter(|x| inside(&x.path, dir)).max_by_key(|x| x.path.len()).is_none_or(|x| x.write)
    }

    fn walk(m: &Mem, src: &str, rel: &str, out: &mut Vec<(String, String, u64)>) {
        if m.files.contains_key(src) {
            out.push((src.to_string(), rel.to_string(), m.files[src]));
        } else if m.dirs.contains(src) {
            let prefix = format!("{src}/");
            for (f, sz) in m.files.range(prefix.clone()..) {
                if !f.starts_with(&prefix) {
                    break;
                }
                let tail = &f[prefix.len()..];
                if tail.split('/').any(|p| p.starts_with('.')) {
                    continue;
                }
                out.push((f.clone(), format!("{rel}/{tail}"), *sz));
            }
        }
    }
}

impl Default for MemHostFiles {
    fn default() -> Self {
        MemHostFiles::new()
    }
}

fn numbered(name: &str, n: usize) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

impl HostFilesPort for MemHostFiles {
    fn availability(&mut self) -> Result<(), String> {
        if self.0.borrow().enabled { Ok(()) } else { Err(UNAVAILABLE_SENTENCE.to_string()) }
    }

    fn consented(&mut self) -> bool {
        self.0.borrow().consent
    }

    fn consent(&mut self) {
        let mut m = self.0.borrow_mut();
        m.consent = true;
        m.audit.push(("host.consent".into(), "the explanation was accepted".into()));
    }

    fn home(&mut self) -> Option<String> {
        let m = self.0.borrow();
        m.enabled.then(|| m.home.clone())
    }

    fn dest_label(&mut self) -> String {
        self.0.borrow().into.as_ref().map_or_else(|| "your Uploads folder".to_string(), |(_, label)| label.clone())
    }

    fn set_destination(&mut self, into: Option<(String, String)>) -> bool {
        self.0.borrow_mut().into = into;
        true
    }

    fn mounts(&mut self) -> Vec<Mount> {
        self.0.borrow().mounts.clone()
    }

    fn listing(&mut self, dir: &str) -> Result<Listing, String> {
        let m = self.0.borrow();
        if !m.enabled {
            return Err(UNAVAILABLE_SENTENCE.into());
        }
        let home = m.home.clone();
        let dir = if m.dirs.contains(dir) && inside(&home, dir) && !m.outside_links.contains(dir) { dir.to_string() } else { home.clone() };
        let mut quick = vec![("Home".to_string(), home.clone())];
        for n in ["Documents", "Downloads", "Music", "Pictures", "Videos"] {
            let p = format!("{home}/{n}");
            if m.dirs.contains(&p) {
                quick.push((n.to_string(), p));
            }
        }
        let prefix = format!("{dir}/");
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for d in m.dirs.range(prefix.clone()..) {
            if !d.starts_with(&prefix) {
                break;
            }
            let tail = &d[prefix.len()..];
            if !tail.contains('/') && !tail.starts_with('.') && !m.outside_links.contains(d) {
                dirs.push(Entry { name: tail.to_string(), path: d.clone() });
            }
        }
        for f in m.files.keys() {
            if let Some(tail) = f.strip_prefix(&prefix) {
                if !tail.contains('/') && !tail.starts_with('.') {
                    files.push(Entry { name: tail.to_string(), path: f.clone() });
                }
            }
        }
        let shown = match dir.strip_prefix(&home) {
            Some("") => "~".to_string(),
            Some(r) => format!("~{r}"),
            None => dir.clone(),
        };
        Ok(Listing {
            at_home: dir == home,
            parent: if dir != home { parent(&dir).filter(|p| inside(&home, p)).map(String::from) } else { None },
            writable: Self::writable_here(&m, &dir),
            shown,
            quick,
            dirs,
            files,
            dir,
        })
    }

    fn is_dir(&mut self, path: &str) -> bool {
        self.0.borrow().dirs.contains(path)
    }

    fn resolve(&mut self, path: &str) -> Option<String> {
        let m = self.0.borrow();
        (m.dirs.contains(path) || m.files.contains_key(path)).then(|| path.to_string())
    }

    fn stats_start(&mut self, dir: &str) {
        let mut m = self.0.borrow_mut();
        let mut s = Stats::default();
        let prefix = format!("{dir}/");
        for (f, sz) in m.files.range(prefix.clone()..) {
            if !f.starts_with(&prefix) {
                break;
            }
            s.files += 1;
            s.bytes += sz;
            if ["mp3", "flac", "mp4", "jpg", "png"].iter().any(|e| f.ends_with(&format!(".{e}"))) {
                s.media += 1;
            }
        }
        let d = m.stats_delay;
        m.stats = Some((s, d));
    }

    fn stats_poll(&mut self) -> Option<Stats> {
        let mut m = self.0.borrow_mut();
        let (s, left) = m.stats?;
        if left > 0 {
            m.stats = Some((s, left - 1));
            return None;
        }
        m.stats = None;
        Some(s)
    }

    fn remembered(&mut self, folder: &str) -> Option<Choice> {
        self.0.borrow().choices.get(folder).copied()
    }

    fn remember(&mut self, folder: &str, c: Choice) {
        self.0.borrow_mut().choices.insert(folder.to_string(), c);
    }

    fn link(&mut self, folder: &str) -> Result<Mount, String> {
        let mut m = self.0.borrow_mut();
        if let Some(why) = m.refuse_link.clone() {
            return Err(why);
        }
        if !inside(&m.home, folder) || folder == m.home {
            return Err(format!("{folder} is outside your host home folder."));
        }
        let mut name = base(folder).to_string();
        let mut n = 2;
        while m.mounts.iter().any(|x| x.name == name) {
            name = format!("{}-{n}", base(folder));
            n += 1;
        }
        let mount = Mount { name, path: folder.to_string(), write: false };
        m.audit.push(("host.mount.add".into(), format!("host:{} {} read-only", mount.name, mount.path)));
        m.choices.insert(folder.to_string(), Choice::Link);
        m.mounts.push(mount.clone());
        Ok(mount)
    }

    fn set_write(&mut self, name: &str, on: bool) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let x = m.mounts.iter_mut().find(|x| x.name == name).ok_or_else(|| format!("host:{name} is not shared."))?;
        x.write = on;
        m.audit.push(("host.mount.mode".into(), format!("host:{name} {}", if on { "read-write" } else { "read-only" })));
        Ok(())
    }

    fn unlink(&mut self, name: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let i = m.mounts.iter().position(|x| x.name == name).ok_or_else(|| format!("host:{name} is not shared."))?;
        m.mounts.remove(i);
        m.audit.push(("host.mount.remove".into(), format!("host:{name}")));
        Ok(())
    }

    fn plan(&mut self, paths: &[String]) -> PlanInfo {
        let m = self.0.borrow();
        let mut items = Vec::new();
        let mut p = PlanInfo::default();
        for src in paths {
            if !m.files.contains_key(src) && !m.dirs.contains(src) {
                p.refused.push(format!("{src}: cannot be read"));
                continue;
            }
            Self::walk(&m, src, base(src), &mut items);
        }
        for (_, rel, sz) in &items {
            p.files += 1;
            p.bytes += sz;
            if m.dest.contains_key(rel) {
                p.conflicts.push(rel.clone());
            }
        }
        p
    }

    fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>) {
        let mut m = self.0.borrow_mut();
        m.started.push((paths.to_vec(), on, then_unlink.clone()));
        let into = m.into.as_ref().map(|(f, _)| f.clone());
        m.started_into.push(into);
        let mut items = Vec::new();
        for src in paths {
            Self::walk(&m, src, base(src), &mut items);
        }
        let total: u64 = items.iter().map(|i| i.2).sum();
        let mut copied = 0;
        let mut failed = None;
        for (src, rel, _) in &items {
            let text = m.text.get(src).cloned().unwrap_or_default();
            let target = if m.dest.contains_key(rel) {
                match on {
                    OnExists::Fail => {
                        failed = Some(format!("{rel} already exists in {}.", "your Uploads folder"));
                        break;
                    }
                    OnExists::Replace => rel.clone(),
                    OnExists::KeepBoth => {
                        let (dir, name) = match rel.rfind('/') {
                            Some(i) => (&rel[..=i], &rel[i + 1..]),
                            None => ("", rel.as_str()),
                        };
                        let mut n = 2;
                        while m.dest.contains_key(&format!("{dir}{}", numbered(name, n))) {
                            n += 1;
                        }
                        format!("{dir}{}", numbered(name, n))
                    }
                }
            } else {
                rel.clone()
            };
            m.dest.insert(target, text);
            copied += 1;
        }
        let result = match failed {
            Some(e) => Err(e),
            None => {
                m.audit.push(("host.import".into(), format!("{copied} files, {total} bytes into your Uploads folder")));
                let mut unlinked = None;
                if let Some(name) = then_unlink {
                    if let Some(i) = m.mounts.iter().position(|x| x.name == name) {
                        m.mounts.remove(i);
                        m.audit.push(("host.mount.remove".into(), format!("host:{name} (converted to a copy)")));
                        unlinked = Some(name);
                    }
                }
                Ok(CopyDone { files: copied, unlinked })
            }
        };
        let d = m.copy_delay;
        m.copy = Some((CopyState::Done(result), d));
        m.copy_total = total;
    }

    fn copy_poll(&mut self) -> CopyState {
        let mut m = self.0.borrow_mut();
        let Some((state, left)) = m.copy.clone() else { return CopyState::Idle };
        if left > 0 {
            let total = m.copy_total;
            m.copy = Some((state, left - 1));
            return CopyState::Running { done: total / 2, total };
        }
        m.copy = None;
        state
    }

    fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String> {
        let name = check_save_name(name)?;
        let mut m = self.0.borrow_mut();
        if !inside(&m.home, dir) || !m.dirs.contains(dir) {
            return Err("That folder is not inside your host home folder.".into());
        }
        if let Some(x) = m.mounts.iter().filter(|x| inside(&x.path, dir)).max_by_key(|x| x.path.len()) {
            if !x.write {
                return Err(format!("host:{} is shared read-only; turn writing on for it first.", x.name));
            }
        }
        let to = format!("{dir}/{name}");
        if m.files.contains_key(&to) {
            m.audit.push(("host.export.refused".into(), format!("{to} exists")));
            return Err(exists_sentence(&name));
        }
        let text = m.dest.get(src).cloned().ok_or_else(|| format!("{src} is not in your account."))?;
        m.files.insert(to.clone(), text.len() as u64);
        m.text.insert(to.clone(), text);
        m.audit.push(("host.export".into(), format!("{src} -> {to}")));
        Ok(to)
    }

    fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let name = check_save_name(base(name))?;
        let mut m = self.0.borrow_mut();
        m.dest.insert(name.clone(), String::from_utf8_lossy(bytes).into_owned());
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_name_is_plain_and_the_taken_sentence_says_nothing_was_replaced() {
        assert!(check_save_name("../x.csv").is_err() && check_save_name(".hidden").is_err() && check_save_name("  ").is_err());
        assert_eq!(check_save_name(" result.csv "), Ok("result.csv".to_string()));
        assert!(exists_sentence("a.csv").contains("nothing was replaced"));
    }

    #[test]
    fn the_hint_and_the_default_choice_follow_size_and_media_share() {
        let music = Stats { files: 8, bytes: 800, media: 8, capped: false };
        assert!(music.hint().contains("8 files") && music.hint().contains("mostly music"));
        assert_eq!(music.default_choice(), Choice::Link);
        let small = Stats { files: 2, bytes: 5, media: 0, capped: false };
        assert_eq!((small.default_choice(), small.hint().contains("mixed files")), (Choice::Copy, true));
        assert_eq!(Stats { bytes: 300 << 20, ..small }.default_choice(), Choice::Link);
        assert_eq!(Stats { files: 501, ..small }.default_choice(), Choice::Link);
        assert!(Stats { capped: true, ..small }.hint().starts_with("over "));
        assert!(Stats { bytes: 3 << 30, ..small }.hint().contains("3.0 GB"));
    }

    #[test]
    fn the_made_up_computer_lists_like_the_real_one_hidden_and_outside_links_are_not_shown_and_the_home_has_no_way_up() {
        let mut p = MemHostFiles::example();
        let home = p.listing("").unwrap();
        assert!(home.at_home && home.parent.is_none() && home.shown == "~");
        let names: Vec<&str> = home.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Documents", "Music", "Small"], "no .ssh, no link out");
        let docs = p.listing("/host/Documents").unwrap();
        assert_eq!((docs.shown.as_str(), docs.parent.as_deref(), docs.files.len()), ("~/Documents", Some("/host"), 2));
        assert_eq!(p.listing("/nowhere").unwrap().dir, "/host", "an unknown folder gives the home");
        assert_eq!(p.listing("/host/etc").unwrap().dir, "/host");
    }

    #[test]
    fn copies_keep_both_or_replace_only_when_told_and_count_the_files() {
        let mut p = MemHostFiles::example();
        p.copy_start(&["/host/Documents/a.csv".into()], OnExists::Fail, None);
        assert!(matches!(p.copy_poll(), CopyState::Done(Ok(CopyDone { files: 1, .. }))));
        assert_eq!(p.plan(&["/host/Documents/a.csv".into()]).conflicts, ["a.csv"]);
        p.copy_start(&["/host/Documents/a.csv".into()], OnExists::Fail, None);
        assert!(matches!(p.copy_poll(), CopyState::Done(Err(e)) if e.contains("already exists")));
        p.copy_start(&["/host/Documents/a.csv".into()], OnExists::KeepBoth, None);
        p.copy_poll();
        assert!(p.dest_names().contains(&"a (2).csv".to_string()));
        assert_eq!(p.copy_poll(), CopyState::Idle);
    }

    #[test]
    fn a_share_is_read_only_until_writing_is_on_and_save_refuses_a_read_only_share() {
        let mut p = MemHostFiles::example();
        p.put_dest("r.csv", "a");
        let m = p.link("/host/Documents").unwrap();
        assert!(!m.write);
        assert!(p.export("/host/Documents", "r.csv", "r.csv").unwrap_err().contains("read-only"));
        p.set_write("Documents", true).unwrap();
        assert_eq!(p.export("/host/Documents", "r.csv", "r.csv").as_deref(), Ok("/host/Documents/r.csv"));
        assert!(p.export("/host/Documents", "r.csv", "r.csv").unwrap_err().contains("nothing was replaced"));
        assert!(p.link("/host").is_err(), "the home itself is not shared");
        assert!(p.unlink("nope").is_err());
    }
}
