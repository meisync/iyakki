//! F-SDK-9904 / F-SDK-9102: the in-memory files port of an app that keeps its files in its OWN FOLDER. WHAT: [`MemScopedFiles`] is the fake the conformance harness runs against the real
//! port (`iyakki-apps` `CoreScopedFiles` over the core's `Files` facet): the app sees its own folder only (it has the standard folders `document`, `pictures`, ...); the person's home
//! appears as the virtual folder `Home` ONLY for the folders the person allowed, after a question in words; a built-in file app (EDIT, FILES) asks once for ALL the files and then has the
//! home as its root; a take-away ([`MemScopedFiles::revoke_all`]) closes the home at the next call. WHY: before this, only a private stand-in in a test file stood for the scope, so nothing
//! showed whether the stand-in and the real port agreed. HOW to remove: delete this file, `pub mod filesscope;` in `lib.rs` and the two scope contracts in `conformance.rs`.

use crate::files::{Ask, Change, DirListing, EntryInfo, FilesError, FilesPort, MemFiles};

/// The folders an app's own folder starts with (the core's `AppRootFiles` makes the same ones).
const OWN_START: [&str; 1] = ["document"];

enum Waiting {
    Grant(String),
    Home(String),
}

/// An app's files in memory: its own folder, the person's home behind a permission.
pub struct MemScopedFiles {
    app: String,
    built_in: bool,
    own: MemFiles,
    home: MemFiles,
    folders: Vec<String>,
    waiting: Vec<(String, Waiting)>,
    n: u32,
    asked_first: bool,
}

impl MemScopedFiles {
    /// An app called `app`; `built_in` makes it one of the file apps that ask once for ALL the files.
    pub fn new(app: &str, built_in: bool) -> MemScopedFiles {
        let mut own = MemFiles::new();
        for d in OWN_START {
            let ask = own.change(&Change::MakeDir { dir: String::new(), name: d.into() }).expect("a start folder");
            own.decide(&ask.call, true).expect("a start folder is made");
        }
        MemScopedFiles { app: app.into(), built_in, own, home: MemFiles::new(), folders: Vec::new(), waiting: Vec::new(), n: 0, asked_first: false }
    }

    /// A file of the person's home, put there from outside the app (what another program did).
    pub fn put_home(&mut self, path: &str, text: &str) {
        self.home.put(path, text);
    }

    /// The person takes every permission of this app back (Settings, Apps): the home is closed at the next call.
    pub fn revoke_all(&mut self) {
        self.folders.clear();
    }

    fn rooted(&self) -> bool {
        self.built_in && self.folders.iter().any(|f| f.is_empty())
    }

    fn no_permission(&self) -> FilesError {
        FilesError::Refused(format!("{} keeps its files in its own folder and has no permission for your files. It can ask you to allow a folder of your files.", self.app))
    }

    fn not_that_part(&self) -> FilesError {
        FilesError::Refused(format!("{} may not use that part of your files; it was allowed only the folders you chose.", self.app))
    }

    /// `Some(rest)` below the virtual `Home` folder (`""` is `Home` itself).
    fn under_home(path: &str) -> Option<String> {
        let p = path.trim_start_matches('/');
        if p == "Home" { Some(String::new()) } else { p.strip_prefix("Home/").map(str::to_string) }
    }

    /// Whether `rest` (a path of the home) is inside an allowed folder.
    fn inside(&self, rest: &str) -> Result<(), FilesError> {
        if self.folders.is_empty() {
            return Err(self.no_permission());
        }
        let r: Vec<&str> = rest.split('/').filter(|c| !c.is_empty()).collect();
        if r.iter().any(|c| *c == ".." || *c == "." || c.starts_with('.')) {
            return Err(self.not_that_part());
        }
        let ok = self.folders.iter().any(|g| {
            let gc: Vec<&str> = g.split('/').filter(|c| !c.is_empty()).collect();
            r.starts_with(&gc)
        });
        if ok { Ok(()) } else { Err(self.not_that_part()) }
    }

    fn own_ok(&self, path: &str) -> Result<(), FilesError> {
        if path.split('/').any(|c| c == "..") { Err(self.no_permission()) } else { Ok(()) }
    }

    fn list_v(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let Some(rest) = Self::under_home(dir) else {
            self.own_ok(dir)?;
            let mut l = self.own.list(dir.trim_matches('/'))?;
            if dir.trim_matches('/').is_empty() && !self.folders.is_empty() {
                l.entries.push(EntryInfo { name: "Home".into(), is_dir: true, size: 0 });
                l.entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
            }
            return Ok(l);
        };
        if self.folders.is_empty() {
            return Err(self.no_permission());
        }
        let r = rest.trim_matches('/').to_string();
        let shown = if r.is_empty() { "Home".to_string() } else { format!("Home/{r}") };
        if self.inside(&r).is_ok() {
            let mut l = self.home.list(&r)?;
            l.dir = shown;
            return Ok(l);
        }
        // above an allowed folder: only the way down to it
        let depth = if r.is_empty() { 0 } else { r.split('/').count() };
        let mut names: Vec<String> = self
            .folders
            .iter()
            .filter(|g| g.starts_with(&r) && (r.is_empty() || g.as_str() == r || g[r.len()..].starts_with('/')))
            .filter_map(|g| g.split('/').nth(depth).map(str::to_string))
            .collect();
        names.sort();
        names.dedup();
        if names.is_empty() {
            return Err(self.not_that_part());
        }
        Ok(DirListing { dir: shown, entries: names.into_iter().map(|name| EntryInfo { name, is_dir: true, size: 0 }).collect(), truncated: false })
    }
}

impl FilesPort for MemScopedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        if self.rooted() {
            let d = dir.trim_matches('/');
            let mut l = self.list_v(&if d.is_empty() { "Home".to_string() } else { format!("Home/{d}") })?;
            l.dir = d.to_string();
            return Ok(l);
        }
        self.list_v(dir)
    }

    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        let p = if self.rooted() { format!("Home/{}", path.trim_start_matches('/')) } else { path.to_string() };
        match Self::under_home(&p) {
            Some(rest) => {
                self.inside(&rest)?;
                self.home.read_text(rest.trim_matches('/'), max)
            }
            None => {
                self.own_ok(path)?;
                self.own.read_text(path.trim_start_matches('/'), max)
            }
        }
    }

    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        let named = match c {
            Change::Save { path, .. } | Change::Rename { path, .. } | Change::Trash { path } => path.clone(),
            Change::MakeDir { dir, .. } => dir.clone(),
        };
        let named = if self.rooted() { format!("Home/{}", named.trim_start_matches('/')) } else { named };
        let Some(rest) = Self::under_home(&named) else {
            self.own_ok(&named)?;
            return self.own.change(c);
        };
        let r = rest.trim_matches('/').to_string();
        let target = match c {
            Change::MakeDir { name, .. } => if r.is_empty() { name.clone() } else { format!("{r}/{name}") },
            _ => r.clone(),
        };
        self.inside(&target)?;
        let inner = match c.clone() {
            Change::Save { text, .. } => Change::Save { path: r, text },
            Change::Rename { new_name, .. } => Change::Rename { path: r, new_name },
            Change::Trash { .. } => Change::Trash { path: r },
            Change::MakeDir { name, .. } => Change::MakeDir { dir: r, name },
        };
        let ask = self.home.change(&inner)?;
        self.n += 1;
        let call = format!("h{}", self.n);
        self.waiting.push((call.clone(), Waiting::Home(ask.call)));
        Ok(Ask { call, summary: format!("{} (using your files): {}", self.app, ask.summary) })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        let Some(i) = self.waiting.iter().position(|(c, _)| c == call) else {
            // not a question of the home or a grant: the own folder's
            return self.own.decide(call, approve);
        };
        let (_, w) = self.waiting.remove(i);
        match w {
            Waiting::Grant(folder) => {
                if !approve {
                    return Ok("Nothing was allowed: you said no.".into());
                }
                if !self.folders.contains(&folder) {
                    self.folders.push(folder);
                }
                Ok(format!("{} was allowed.", self.app))
            }
            Waiting::Home(core) => self.home.decide(&core, approve),
        }
    }

    fn root_label(&self) -> String {
        if self.folders.is_empty() { "Its own folder".into() } else { "Home".into() }
    }

    fn home_first_use(&mut self) -> Option<Ask> {
        if self.asked_first {
            return None;
        }
        self.asked_first = true;
        if !self.built_in || !self.folders.is_empty() {
            return None;
        }
        self.request_home("").ok()
    }

    fn home_offer(&mut self) -> Option<String> {
        (!self.built_in && self.folders.is_empty()).then(|| "Documents".to_string())
    }

    fn request_home(&mut self, folder: &str) -> Result<Ask, FilesError> {
        let parts: Vec<&str> = folder.split('/').filter(|c| !c.is_empty()).collect();
        if parts.iter().any(|c| *c == ".." || *c == "." || c.starts_with('.')) {
            return Err(FilesError::Refused("that is not a folder name".into()));
        }
        let folder = parts.join("/");
        if self.folders.iter().any(|g| {
            let gc: Vec<&str> = g.split('/').filter(|c| !c.is_empty()).collect();
            parts.starts_with(&gc)
        }) {
            return Err(FilesError::Refused(format!("{} is already allowed to use that.", self.app)));
        }
        let what = if folder.is_empty() { "ALL your files".to_string() } else { format!("your files in the folder {folder}") };
        self.n += 1;
        let call = format!("g{}", self.n);
        self.waiting.push((call.clone(), Waiting::Grant(folder)));
        Ok(Ask { call, summary: format!("{} asks to see and change {what}. Every change still asks you first. You can take this back in Settings, Apps.", self.app) })
    }
}
