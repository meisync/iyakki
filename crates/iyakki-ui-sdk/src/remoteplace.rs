//! A server of the Remote files port (SFTP, FTPS) as one place of the one Files app (F-SDK-5903): the saved connection `name` of the core's [`RemoteFilesPort`], BROWSED only for now.
//! A call that reaches the network never blocks: the first ask starts the work (the open of a session, then the listing) and answers [`PlaceError::Busy`]; the app asks again on its
//! beat and gets the folders once the core has them. A server whose identity the person has not pinned (or whose identity changed) is refused in words with its fingerprint: pinning
//! is a deliberate step of the Remote files app, never a side effect of looking at a folder. A failure is a sentence and the next ask tries again.
//! F-SDK-5903a: a file of the server is brought into the person's download folder by the CORE's transfer queue (the app never holds the bytes): [`PlaceConnector::fetch_card`] names the
//! server, the file, its size and the folder; after the person's yes [`PlaceConnector::fetch_start`] queues it and [`PlaceConnector::fetch_state`] reads its progress. Every change of the
//! server (the write side of a copy) is refused in words and waits for the owner's decision on its approval. HOW to remove: delete this file, its tests and the
//! `pub mod` lines of `lib.rs` (`PlaceError::Busy` stays: a place may be slow).

use crate::files::{DirListing, EntryInfo};
use crate::places::*;
use crate::remotefiles::{join, safe_name, State};
use crate::remotefiles::{sort_entries, Job, JobResult, Opened, RemoteFilesPort, SortBy};

/// The most entries of one folder the place carries.
const MAX_ENTRIES: usize = 5000;

/// What the place waits for.
enum Step {
    Idle,
    /// The open of the session was asked (ticket, the folder wanted).
    Opening(u64, String),
    /// The listing was asked (ticket, the folder wanted).
    Listing(u64, String),
}

pub struct RemotePlace {
    port: Box<dyn RemoteFilesPort>,
    name: String,
    proto: String,
    allowed: bool,
    session: Option<u64>,
    step: Step,
    /// The names of the folders last listed (dir -> names), to count what a copy would replace.
    seen: std::collections::HashMap<String, Vec<String>>,
    /// The copies whose result was already logged (first id).
    logged: Vec<u64>,
}

impl RemotePlace {
    pub fn new(mut port: Box<dyn RemoteFilesPort>, name: &str) -> RemotePlace {
        let proto = port.connections().iter().find(|c| c.name == name).map(|c| c.proto.label().to_string()).unwrap_or_else(|| "SFTP or FTPS".into());
        RemotePlace { port, name: name.to_string(), proto, allowed: false, session: None, step: Step::Idle, seen: Default::default(), logged: Vec::new() }
    }

    fn busy(&self, what: &str) -> PlaceError {
        PlaceError::Busy(format!("{what} {}\u{2026}", self.name))
    }

    fn start_list(&mut self, session: u64, dir: &str) -> PlaceError {
        let t = self.port.submit(Job::List(session, remote_path(dir)));
        self.step = Step::Listing(t, dir.to_string());
        self.busy("Reading")
    }
}

impl RemotePlace {
    /// The file name and the open session of a fetch; refuses a closed place, an odd path and a server that was not opened yet.
    fn fetch_target(&mut self, path: &str) -> Result<(String, u64), PlaceError> {
        if !self.allowed {
            return Err(PlaceError::NotAllowed);
        }
        if path.is_empty() || !plain_path(path) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        if safe_name(name).is_none() {
            return Err(PlaceError::Refused("That file name cannot be saved here.".into()));
        }
        let Some(session) = self.session else { return Err(PlaceError::Refused(format!("Open the server {} first: its folders are read before a file is brought.", self.name))) };
        Ok((name.to_string(), session))
    }
}

impl RemotePlace {
    /// The open session of a copy; refuses in words a closed place, nothing to copy, an odd folder or name, a server not opened yet.
    fn send_check(&mut self, dir: &str, files: &[SendFile]) -> Result<u64, PlaceError> {
        if !self.allowed {
            return Err(PlaceError::NotAllowed);
        }
        if files.is_empty() {
            return Err(PlaceError::Refused("Nothing to copy.".into()));
        }
        if !plain_path(dir) || files.iter().any(|f| f.name.is_empty() || !plain_path(&f.name)) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        self.session.ok_or_else(|| PlaceError::Refused(format!("Open the server {} first: its folders are read before a copy.", self.name)))
    }
}

/// A folder of the place as the server writes it: `""` is `/`.
fn remote_path(dir: &str) -> String {
    format!("/{dir}")
}

const READ_ONLY: &str = "This server is read only in Files for now: nothing is changed here. Use the Remote files app to send or change files.";

impl PlaceConnector for RemotePlace {
    fn place(&self) -> Place {
        let state = if self.allowed { PlaceState::Ready } else { PlaceState::NeedsConsent(self.consent_card()) };
        Place { id: format!("remote:{}", self.name), kind: PlaceKind::Remote, name: self.name.clone(), state }
    }

    fn consent_card(&self) -> String {
        format!("Files may list the folders of the server {} ({}), read only. It is opened only when its identity is pinned in the Remote files app. Nothing is changed or sent to it. A file is brought to your folder only after a card of its own names the server, the file and its size. The app keeps this until you sign out of it.", self.name, self.proto)
    }

    fn grant(&mut self) -> Result<(), PlaceError> {
        self.allowed = true;
        Ok(())
    }

    fn sign_out(&mut self) {
        self.allowed = false;
        self.step = Step::Idle;
        if let Some(s) = self.session.take() {
            self.port.close(s);
        }
    }

    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        if !plain_path(dir) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if !self.allowed {
            return Err(PlaceError::NotAllowed);
        }
        match std::mem::replace(&mut self.step, Step::Idle) {
            Step::Idle => {
                let saved = self.port.connections();
                if !saved.is_empty() && !saved.iter().any(|c| c.name == self.name) {
                    return Err(PlaceError::Refused(format!("{} is not a saved connection of Remote files any more: add it there again.", self.name)));
                }
                match self.session {
                    Some(s) => Err(self.start_list(s, dir)),
                    None => {
                        let t = self.port.submit(Job::Open(self.name.clone()));
                        self.step = Step::Opening(t, dir.to_string());
                        Err(self.busy("Connecting to"))
                    }
                }
            }
            Step::Opening(t, want) => {
                if want != dir {
                    return self.list(dir);
                }
                match self.port.take(t) {
                    None => {
                        self.step = Step::Opening(t, want);
                        Err(self.busy("Connecting to"))
                    }
                    Some(JobResult::Opened(Opened::Ready(s))) => {
                        self.session = Some(s);
                        Err(self.start_list(s, dir))
                    }
                    Some(JobResult::Opened(Opened::Unknown(c))) => Err(PlaceError::Refused(format!("The server {} is not pinned yet: its fingerprint is {}. Compare it and pin it in the Remote files app, then open it here.", self.name, c.fingerprint))),
                    Some(JobResult::Opened(Opened::Changed(c))) => Err(PlaceError::Refused(format!("The server {} changed its identity: it shows {} but {} was pinned. Nothing was opened. Check with the server's owner in the Remote files app.", self.name, c.fingerprint, c.pinned.unwrap_or_default()))),
                    Some(JobResult::Failed(e)) => Err(PlaceError::Refused(e)),
                    Some(_) => Err(PlaceError::Refused("The core answered in a way this version does not know.".into())),
                }
            }
            Step::Listing(t, want) => {
                if want != dir {
                    return self.list(dir);
                }
                match self.port.take(t) {
                    None => {
                        self.step = Step::Listing(t, want);
                        Err(self.busy("Reading"))
                    }
                    Some(JobResult::Listing(_, mut entries)) => {
                        sort_entries(&mut entries, SortBy::Name, true);
                        let truncated = entries.len() > MAX_ENTRIES;
                        entries.truncate(MAX_ENTRIES);
                        self.seen.insert(dir.to_string(), entries.iter().map(|e| e.name.clone()).collect());
                        Ok(DirListing { dir: dir.to_string(), entries: entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated })
                    }
                    Some(JobResult::Failed(e)) => {
                        // the session may be the thing that died: the next ask opens a new one
                        self.session = None;
                        Err(PlaceError::Refused(e))
                    }
                    Some(_) => Err(PlaceError::Refused("The core answered in a way this version does not know.".into())),
                }
            }
        }
    }

    fn read(&mut self, _path: &str) -> Result<Vec<u8>, PlaceError> {
        Err(PlaceError::Refused("A file of this server is brought to your folder with Download (one card for each file), or with the Remote files app.".into()))
    }

    fn fetches(&self) -> bool {
        true
    }

    fn fetch_card(&mut self, path: &str, size: u64) -> Result<String, PlaceError> {
        let (name, _) = self.fetch_target(path)?;
        let dir = self.port.download_dir();
        if self.port.files().list(&dir).is_ok_and(|l| l.entries.iter().any(|e| e.name == name)) {
            return Err(PlaceError::Refused(format!("{name} is already in {dir}: move it away first.")));
        }
        let (host, port) = self.port.connections().into_iter().find(|c| c.name == self.name).map(|c| (c.host, c.port)).unwrap_or_default();
        Ok(format!("Download {name} ({}) from the server {} ({host}:{port}, {}) to {dir}? The core brings it through its transfer queue; nothing on the server is changed.", crate::filesview::size_text(size), self.name, self.proto))
    }

    fn fetch_start(&mut self, path: &str) -> Result<u64, PlaceError> {
        let (name, session) = self.fetch_target(path)?;
        let dir = self.port.download_dir();
        let req = crate::remotefiles::TransferReq { session, download: true, remote: remote_path(path), local: join(&dir, &name), overwrite: false };
        self.port.start_transfer(&req).map_err(PlaceError::Refused)
    }

    fn fetch_state(&mut self, id: u64) -> Option<Fetch> {
        let t = self.port.transfers().into_iter().find(|t| t.id == id)?;
        let end = match t.state {
            State::Queued | State::Running => None,
            State::Done => Some(Ok(format!("Saved as {}.", t.local))),
            State::Failed => Some(Err(if t.note.is_empty() { "The transfer failed.".to_string() } else { t.note.clone() })),
            State::Cancelled => Some(Err("The transfer was cancelled.".to_string())),
        };
        Some(Fetch { done: t.done, total: t.total, end })
    }

    fn sends(&self) -> bool {
        true
    }

    fn send_card(&mut self, dir: &str, files: &[SendFile]) -> Result<String, PlaceError> {
        self.send_check(dir, files)?;
        let bytes: u64 = files.iter().map(|f| f.size).sum();
        let (host, port) = self.port.connections().into_iter().find(|c| c.name == self.name).map(|c| (c.host, c.port)).unwrap_or_default();
        let folder = if dir.is_empty() { "/".to_string() } else { remote_path(dir) };
        let replaced = match self.seen.get(dir) {
            Some(names) => {
                let n = files.iter().filter(|f| names.iter().any(|x| *x == f.name)).count();
                format!("{n} file{} in that folder now.", if n == 1 { " is" } else { "s are" })
            }
            None => "which of them are there now is not known: that folder was not listed.".to_string(),
        };
        Ok(format!("Copy {} file{} ({}) to the server {} ({host}:{port}, {}), folder {folder}? Files of the same name on the server WILL BE REPLACED: {replaced} This Allow covers only this copy; nothing is remembered. The core brings them through its transfer queue and records the approval and the result in the activity log.", files.len(), if files.len() == 1 { "" } else { "s" }, crate::filesview::size_text(bytes), self.name, self.proto))
    }

    fn send_start(&mut self, dir: &str, files: &[SendFile]) -> Result<Vec<u64>, PlaceError> {
        let session = self.send_check(dir, files)?;
        let bytes: u64 = files.iter().map(|f| f.size).sum();
        let n = files.len();
        let word = if n == 1 { "file" } else { "files" };
        self.port.audit(&format!("remote copy to {} {}: approved {n} {word}, {bytes} bytes; files of the same name are replaced", self.name, remote_path(dir)));
        let mut ids = Vec::new();
        for f in files {
            let req = crate::remotefiles::TransferReq { session, download: false, remote: remote_path(&crate::files::join(dir, &f.name)), local: f.local.clone(), overwrite: true };
            match self.port.start_transfer(&req) {
                Ok(id) => ids.push(id),
                Err(e) => {
                    self.port.audit(&format!("remote copy to {} {}: failed to queue {}: {e}", self.name, remote_path(dir), f.name));
                    return Err(PlaceError::Refused(format!("{} could not be queued ({} of {n} were): {e}", f.name, ids.len())));
                }
            }
        }
        Ok(ids)
    }

    fn send_state(&mut self, ids: &[u64]) -> Option<Fetch> {
        let first = *ids.first()?;
        let rows: Vec<_> = self.port.transfers().into_iter().filter(|t| ids.contains(&t.id)).collect();
        if rows.is_empty() {
            return None;
        }
        let (done, total) = (rows.iter().map(|t| t.done).sum(), rows.iter().map(|t| t.total).sum());
        let n = ids.len();
        let word = if n == 1 { "file" } else { "files" };
        let end = if rows.iter().any(|t| t.state == State::Failed) {
            let note = rows.iter().find(|t| t.state == State::Failed).map(|t| t.note.clone()).unwrap_or_default();
            Some(Err(if note.is_empty() { "The copy failed.".to_string() } else { note }))
        } else if rows.iter().any(|t| t.state == State::Cancelled) {
            Some(Err("The copy was cancelled.".to_string()))
        } else if rows.len() == n && rows.iter().all(|t| t.state == State::Done) {
            Some(Ok(format!("Copied {n} {word} to {}.", self.name)))
        } else {
            None
        };
        if let Some(e) = &end {
            if !self.logged.contains(&first) {
                self.logged.push(first);
                let line = match e {
                    Ok(_) => format!("remote copy to {}: done, {n} {word}", self.name),
                    Err(w) => format!("remote copy to {}: failed: {w}", self.name),
                };
                self.port.audit(&line);
            }
        }
        Some(Fetch { done, total, end })
    }

    fn write(&mut self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn make_dir(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn delete(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn share_link(&mut self, _path: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }

    fn upload_begin(&mut self, _path: &str, _total: u64, _replace: bool) -> Result<String, PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn upload_chunk(&mut self, _session: &str, _offset: u64, _bytes: &[u8]) -> Result<u64, PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn upload_next(&mut self, _session: &str) -> Result<u64, PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }

    fn upload_finish(&mut self, _session: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
}
