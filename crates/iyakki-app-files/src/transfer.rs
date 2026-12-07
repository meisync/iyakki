//! Copy and move between places, share a link and search by name (F-SDK-5900, slice 3). WHAT: [`Ctx`] gives one set of calls (list, read, write, make a folder, delete) over
//! the person's own files (a `FilesPort`) and every connector place; [`plan`] walks the source and says what a copy would do (files, bytes, a name that is already there is
//! refused before anything is written); a [`Job`] does one step at a time so the app can draw a progress bar and keep taking events; [`search`] looks for a name below a folder;
//! [`share`] asks a drive for its link. WHY: the app must not care which place a file is in, and a long copy must never freeze the window. HOW the person stays in charge:
//! the app shows the plan as a question (what, from where, to where, how many bytes) and starts a job only on Yes; the person's own files are changed only through the core's
//! own change calls (save, make a folder, trash), which the Yes covers. A move deletes the original only after every file arrived. LIMIT (said in the sentence the person
//! gets): the person's own files cross as text up to what the files port reads (256 KB a file), because the core serves no bytes for them yet. NOT here: any network or token
//! (a connector does that), the picture of the job (the app draws it). HOW to remove: delete this file, `transfer_tests.rs` and the lines in `lib.rs` that use them.

use iyakki_ui_sdk::files::{join, parent, Change, DirListing, MAX_PREVIEW};
use iyakki_ui_sdk::places::{plain_path, PlaceError, Places, SharedFiles};

/// The id of the person's own files in [`Places::list`].
pub const OWN: &str = "own";
/// The deepest folder a copy walks into, and the most steps of one job (a bigger tree is refused with a sentence, never cut).
const MAX_DEPTH: usize = 12;
const MAX_STEPS: usize = 2000;
/// A search stops after this many names are shown and after this many entries are looked at.
pub const MAX_HITS: usize = 50;
const MAX_LOOKED_AT: usize = 2000;

/// The places and the person's own files, as one set of calls.
pub struct Ctx<'a> {
    pub places: &'a mut Places,
    pub own: &'a mut SharedFiles,
}

fn own_err(e: iyakki_ui_sdk::files::FilesError) -> String {
    e.sentence()
}

impl Ctx<'_> {
    pub fn list(&mut self, place: &str, dir: &str) -> Result<DirListing, String> {
        self.places.open(place, dir).map_err(|e| e.sentence())
    }

    pub fn read(&mut self, place: &str, path: &str) -> Result<Vec<u8>, String> {
        if place == OWN {
            use iyakki_ui_sdk::files::FilesPort;
            return self.own.read_text(path, MAX_PREVIEW).map(String::into_bytes).map_err(|e| format!("{} (only text files up to {} KB leave My files until the core serves their bytes)", own_err(e), MAX_PREVIEW / 1024));
        }
        self.places.ready(place).map_err(|e| e.sentence())?.read(path).map_err(|e| e.sentence())
    }

    /// Write a new file (never replace). In My files the core asks and the person's Yes on the plan covers it.
    pub fn write(&mut self, place: &str, path: &str, bytes: &[u8]) -> Result<(), String> {
        if place == OWN {
            let text = String::from_utf8(bytes.to_vec()).map_err(|_| "Only text files can go into My files until the core takes bytes.".to_string())?;
            return self.own_change(Change::Save { path: path.to_string(), text });
        }
        self.places.ready(place).map_err(|e| e.sentence())?.write(path, bytes, false).map_err(|e| e.sentence())
    }

    pub fn mkdir(&mut self, place: &str, path: &str) -> Result<(), String> {
        if place == OWN {
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            return self.own_change(Change::MakeDir { dir: parent(path), name });
        }
        match self.places.ready(place).map_err(|e| e.sentence())?.make_dir(path) {
            Ok(()) | Err(PlaceError::Exists) => Ok(()),
            Err(e) => Err(e.sentence()),
        }
    }

    pub fn delete(&mut self, place: &str, path: &str) -> Result<(), String> {
        if place == OWN {
            return self.own_change(Change::Trash { path: path.to_string() });
        }
        self.places.ready(place).map_err(|e| e.sentence())?.delete(path).map_err(|e| e.sentence())
    }

    /// One change of the person's own files: the core's question is answered yes here because the person said yes to the whole plan; an answer that waits elsewhere is an error.
    fn own_change(&mut self, c: Change) -> Result<(), String> {
        use iyakki_ui_sdk::files::FilesPort;
        let ask = self.own.change(&c).map_err(own_err)?;
        self.own.decide(&ask.call, true).map(|_| ()).map_err(own_err)
    }
}

/// One thing a job does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Dir(String),
    File { src: String, dst: String },
}

/// What a copy or move will do, before it starts.
#[derive(Clone, Debug)]
pub struct Plan {
    pub from: String,
    pub from_path: String,
    pub to: String,
    pub to_dir: String,
    pub mv: bool,
    pub files: usize,
    pub bytes: u64,
    steps: Vec<Step>,
    from_name: String,
    to_name: String,
    top: String,
}

impl Plan {
    /// The question the person answers: what, from where, to where, how big.
    pub fn question(&self) -> String {
        let verb = if self.mv { "Move" } else { "Copy" };
        let kb = if self.bytes < 1024 { format!("{} B", self.bytes) } else { format!("{} KB", self.bytes / 1024) };
        let to = if self.to_dir.is_empty() { self.to_name.clone() } else { format!("{} / {}", self.to_name, self.to_dir.replace('/', " / ")) };
        let tail = if self.mv { " The originals are removed only after everything arrived." } else { "" };
        format!("{verb} {} ({} file{}, {kb}) from {} to {to}?{tail}", self.top, self.files, if self.files == 1 { "" } else { "s" }, self.from_name)
    }
}

fn place_name(cx: &Ctx, id: &str) -> String {
    cx.places.list().into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_else(|| id.to_string())
}

/// Plan the copy or move of `path` in `from` into the folder `to_dir` of `to`. Refuses a bad path, a folder into itself, a name already there and a tree that is too big.
pub fn plan(cx: &mut Ctx, from: &str, path: &str, to: &str, to_dir: &str, mv: bool) -> Result<Plan, String> {
    if path.is_empty() || !plain_path(path) || !plain_path(to_dir) {
        return Err("That path is not allowed.".into());
    }
    if from == to && (to_dir == path || to_dir.starts_with(&format!("{path}/"))) {
        return Err("A folder cannot go into itself.".into());
    }
    let top = path.rsplit('/').next().unwrap_or(path).to_string();
    if cx.list(to, to_dir)?.entries.iter().any(|e| e.name == top) {
        return Err(format!("There is already {top} in {}: nothing was copied.", place_name(cx, to)));
    }
    let (from_name, to_name) = (place_name(cx, from), place_name(cx, to));
    let mut p = Plan { from: from.into(), from_path: path.into(), to: to.into(), to_dir: to_dir.into(), mv, files: 0, bytes: 0, steps: Vec::new(), from_name, to_name, top: top.clone() };
    // is the source a folder? Look in its parent's listing.
    let up = parent(path);
    let entry = cx.list(from, &up)?.entries.into_iter().find(|e| e.name == top).ok_or_else(|| "That is not there.".to_string())?;
    let dst = join(to_dir, &top);
    if entry.is_dir {
        walk(cx, &mut p, path, &dst, 0)?;
    } else {
        p.steps.push(Step::File { src: path.into(), dst });
        p.files = 1;
        p.bytes = entry.size;
    }
    Ok(p)
}

fn walk(cx: &mut Ctx, p: &mut Plan, src: &str, dst: &str, depth: usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("The folders go deeper than {MAX_DEPTH} levels: nothing was copied."));
    }
    p.steps.push(Step::Dir(dst.to_string()));
    let l = cx.list(&p.from.clone(), src)?;
    if l.truncated {
        return Err("A folder has more entries than can be listed: nothing was copied.".into());
    }
    for e in l.entries {
        if p.steps.len() >= MAX_STEPS {
            return Err(format!("More than {MAX_STEPS} items: copy it in parts."));
        }
        let (s, d) = (join(src, &e.name), join(dst, &e.name));
        if e.is_dir {
            walk(cx, p, &s, &d, depth + 1)?;
        } else {
            p.steps.push(Step::File { src: s, dst: d });
            p.files += 1;
            p.bytes += e.size;
        }
    }
    Ok(())
}

/// A running copy or move: `step` does one thing, `progress` says how far.
pub struct Job {
    plan: Plan,
    next: usize,
    done_files: usize,
    error: Option<String>,
    finished: bool,
    removed: bool,
}

impl Job {
    pub fn new(plan: Plan) -> Job {
        Job { plan, next: 0, done_files: 0, error: None, finished: false, removed: false }
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// (files copied, files in all)
    pub fn progress(&self) -> (usize, usize) {
        (self.done_files, self.plan.files)
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// One step. A failure ends the job and keeps the sentence; the original of a move is then left alone.
    pub fn step(&mut self, cx: &mut Ctx) {
        if self.finished {
            return;
        }
        let Some(s) = self.plan.steps.get(self.next).cloned() else {
            self.finish(cx);
            return;
        };
        let r = match &s {
            Step::Dir(d) => cx.mkdir(&self.plan.to.clone(), d),
            Step::File { src, dst } => cx.read(&self.plan.from.clone(), src).and_then(|b| cx.write(&self.plan.to.clone(), dst, &b)).map(|()| self.done_files += 1),
        };
        match r {
            Ok(()) => {
                self.next += 1;
                if self.next >= self.plan.steps.len() {
                    self.finish(cx);
                }
            }
            Err(e) => {
                let what = match &s {
                    Step::Dir(d) | Step::File { dst: d, .. } => d.clone(),
                };
                self.error = Some(format!("Stopped at {what}: {e} Nothing was removed from {}.", self.plan.from_name));
                self.finished = true;
            }
        }
    }

    fn finish(&mut self, cx: &mut Ctx) {
        if self.plan.mv {
            match cx.delete(&self.plan.from.clone(), &self.plan.from_path.clone()) {
                Ok(()) => self.removed = true,
                Err(e) => self.error = Some(format!("Copied, but the original could not be removed: {e}")),
            }
        }
        self.finished = true;
    }

    /// What happened, in a sentence.
    pub fn summary(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
        }
        let verb = if self.plan.mv && self.removed { "Moved" } else { "Copied" };
        format!("{verb} {} ({} file{}) to {}.", self.plan.top, self.done_files, if self.done_files == 1 { "" } else { "s" }, self.plan.to_name)
    }
}

/// The names a search found.
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// Paths relative to the place's top, folders before the files below them.
    pub hits: Vec<String>,
    /// More matched or more entries exist than were looked at.
    pub capped: bool,
    pub error: Option<String>,
}

/// Look for `query` (a part of a name, any case) in the folder `dir` of `place` and below it. An empty query finds nothing.
pub fn search(cx: &mut Ctx, place: &str, dir: &str, query: &str) -> Found {
    let mut out = Found::default();
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return out;
    }
    let mut queue = std::collections::VecDeque::from([dir.to_string()]);
    let mut looked = 0usize;
    while let Some(d) = queue.pop_front() {
        let l = match cx.list(place, &d) {
            Ok(l) => l,
            Err(e) => {
                out.error = Some(e);
                return out;
            }
        };
        out.capped |= l.truncated;
        for e in l.entries {
            looked += 1;
            if looked > MAX_LOOKED_AT {
                out.capped = true;
                return out;
            }
            let path = join(&d, &e.name);
            if e.name.to_lowercase().contains(&q) {
                if out.hits.len() >= MAX_HITS {
                    out.capped = true;
                    return out;
                }
                out.hits.push(path.clone());
            }
            if e.is_dir {
                queue.push_back(path);
            }
        }
    }
    out
}

/// The share link of `path` in `place`, as the provider gives it. My files are shared on the Sharing page, with its own question, so a link is refused here with that sentence.
pub fn share(cx: &mut Ctx, place: &str, path: &str) -> Result<String, String> {
    if place == OWN {
        return Err("Files in My files are shared on the Sharing page, which asks you first.".into());
    }
    cx.places.ready(place).map_err(|e| e.sentence())?.share_link(path).map_err(|e| e.sentence())
}
