//! F-SDK-9900: the "This computer" place of the one Files app for a window that is connected through the connector: the port the Files app talks to (`HostDoorPort`, the core's host
//! door in UI words), the place itself (`DoorPlace`, a `PlaceConnector` that lists and reads the offered folder and refuses every direct write: a copy goes through the queue with its card),
//! and an in-memory fake (`FakeHostDoor`) for tests. The real port is a thin client of the core's `Files::host_door` call (iyakki-apps). WHY here: the Files app depends on the SDK only.
//! HOW to remove: delete this file, `hostdoor_tests.rs`, their `mod` lines and the `with_host_door` parts of the Files app.

use std::cell::RefCell;
use std::rc::Rc;

use crate::files::{DirListing, EntryInfo};
use crate::places::{Place, PlaceConnector, PlaceError, PlaceKind, PlaceState};

/// The id of the place in the strip, the keys and the chat tools.
pub const DOOR_PLACE_ID: &str = "computer";

/// What the person may see of the door.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoorState {
    pub offered: bool,
    pub active: bool,
    pub computer: String,
    pub folder: String,
    /// The core's question that waits for the person's yes (`call`), and its words.
    pub card_call: Option<String>,
    pub card_words: String,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorJobState {
    Queued,
    Running,
    Paused,
    Cancelled,
    Done,
    Failed,
}

impl DoorJobState {
    pub fn word(self) -> &'static str {
        match self {
            DoorJobState::Queued => "queued",
            DoorJobState::Running => "running",
            DoorJobState::Paused => "paused",
            DoorJobState::Cancelled => "cancelled",
            DoorJobState::Done => "done",
            DoorJobState::Failed => "failed",
        }
    }
    pub fn finished(self) -> bool {
        matches!(self, DoorJobState::Cancelled | DoorJobState::Done | DoorJobState::Failed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorJobView {
    pub id: u64,
    pub state: DoorJobState,
    /// From the window's computer into the person's files.
    pub inbound: bool,
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    pub words: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorAction {
    Pause,
    Resume,
    Cancel,
    RunNow,
}

impl DoorAction {
    pub fn word(self) -> &'static str {
        match self {
            DoorAction::Pause => "Pause",
            DoorAction::Resume => "Resume",
            DoorAction::Cancel => "Cancel",
            DoorAction::RunNow => "Run now",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorExists {
    Fail,
    KeepBoth,
    Replace,
}

/// The core's host door as the Files app uses it. Every answer that fails is a sentence for the person.
pub trait HostDoorPort {
    fn state(&self) -> Result<DoorState, String>;
    fn answer_offer(&self, call: &str, yes: bool) -> Result<String, String>;
    fn revoke(&self) -> Result<String, String>;
    fn list(&self, dir: &str) -> Result<DirListing, String>;
    fn read(&self, path: &str) -> Result<Vec<u8>, String>;
    /// Ask for a copy: `(call, the card in words)`. Nothing starts.
    fn copy_ask(&self, inbound: bool, paths: &[String], dest: &str, exists: DoorExists) -> Result<(String, String), String>;
    fn copy_answer(&self, call: &str, yes: bool) -> Result<String, String>;
    fn jobs(&self) -> Result<Vec<DoorJobView>, String>;
    /// Do the next small step of every running copy; the queue as it is after that.
    fn step(&self) -> Result<Vec<DoorJobView>, String>;
    fn control(&self, job: u64, action: DoorAction) -> Result<String, String>;
}

/// The place "This computer": Ready while a folder is open, a consent card (the core's own words) while an offer waits for the yes, offline (with the way to offer one) otherwise.
pub struct DoorPlace {
    port: Rc<dyn HostDoorPort>,
}

impl DoorPlace {
    pub fn new(port: Rc<dyn HostDoorPort>) -> DoorPlace {
        DoorPlace { port }
    }
}

fn refuse(e: String) -> PlaceError {
    PlaceError::Refused(e)
}

const NO_DIRECT: &str = "Copies to and from this computer go through the queue: copy, open the other place and press Paste here.";

impl PlaceConnector for DoorPlace {
    fn place(&self) -> Place {
        let state = match self.port.state() {
            Err(e) => PlaceState::Offline(e),
            Ok(s) if s.active => PlaceState::Ready,
            Ok(s) if s.offered => PlaceState::NeedsConsent(s.card_words),
            Ok(s) => PlaceState::Offline(if s.note.is_empty() { "No folder of this computer is offered. Pick one in the connector.".into() } else { s.note }),
        };
        Place { id: DOOR_PLACE_ID.into(), kind: PlaceKind::Host, name: "This computer".into(), state }
    }
    fn consent_card(&self) -> String {
        self.port.state().map(|s| s.card_words).unwrap_or_default()
    }
    fn grant(&mut self) -> Result<(), PlaceError> {
        let s = self.port.state().map_err(refuse)?;
        let call = s.card_call.ok_or_else(|| refuse("No folder of this computer is waiting for your yes.".into()))?;
        self.port.answer_offer(&call, true).map(|_| ()).map_err(refuse)
    }
    fn sign_out(&mut self) {
        let _ = self.port.revoke();
    }
    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        self.port.list(dir).map_err(refuse)
    }
    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError> {
        self.port.read(path).map_err(refuse)
    }
    fn write(&mut self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), PlaceError> {
        Err(refuse(NO_DIRECT.into()))
    }
    fn make_dir(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(refuse(NO_DIRECT.into()))
    }
    fn delete(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(refuse("Nothing on this computer is deleted from here.".into()))
    }
    fn share_link(&mut self, _path: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_begin(&mut self, _path: &str, _total: u64, _replace: bool) -> Result<String, PlaceError> {
        Err(refuse(NO_DIRECT.into()))
    }
    fn upload_chunk(&mut self, _session: &str, _offset: u64, _bytes: &[u8]) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_next(&mut self, _session: &str) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_finish(&mut self, _session: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn details(&mut self) -> Vec<String> {
        match self.port.state() {
            Ok(s) if s.active => vec![format!("Only the folder \"{}\" of {} is open. Keys and the ssh folder are never sent.", s.folder, s.computer)],
            _ => Vec::new(),
        }
    }
    fn remove(&mut self) -> Option<Result<String, PlaceError>> {
        Some(self.port.revoke().map_err(refuse))
    }
}

/// An in-memory door for tests: one folder with a few names, an offer card, and a queue that moves one file per `step` (the real rules are the core's; this only lets the app be tried).
pub struct FakeHostDoor {
    inner: RefCell<FakeInner>,
}

struct FakeInner {
    state: DoorState,
    entries: Vec<EntryInfo>,
    jobs: Vec<DoorJobView>,
    pending: Vec<(String, DoorJobView)>,
    next_call: u64,
    next_job: u64,
    /// What the app did, for the tests: `ask`, `answer yes`, `pause 1` ...
    pub log: Vec<String>,
}

impl FakeHostDoor {
    pub fn new(entries: &[(&str, bool, u64)]) -> Rc<FakeHostDoor> {
        let state = DoorState { offered: true, active: true, computer: "Ann's laptop".into(), folder: "Photos".into(), ..DoorState::default() };
        let entries = entries.iter().map(|(n, d, s)| EntryInfo { name: (*n).into(), is_dir: *d, size: *s }).collect();
        Rc::new(FakeHostDoor { inner: RefCell::new(FakeInner { state, entries, jobs: Vec::new(), pending: Vec::new(), next_call: 0, next_job: 0, log: Vec::new() }) })
    }
    /// An offer that waits for the person's yes.
    pub fn waiting(entries: &[(&str, bool, u64)]) -> Rc<FakeHostDoor> {
        let d = FakeHostDoor::new(entries);
        {
            let mut i = d.inner.borrow_mut();
            i.state.active = false;
            i.state.card_call = Some("door-1".into());
            i.state.card_words = "Ann's laptop offers its folder \"Photos\". If you say yes, IYAKKI can list and read only that folder.".into();
        }
        d
    }
    pub fn log(&self) -> Vec<String> {
        self.inner.borrow().log.clone()
    }
    pub fn job_states(&self) -> Vec<(u64, DoorJobState)> {
        self.inner.borrow().jobs.iter().map(|j| (j.id, j.state)).collect()
    }
    fn promote(i: &mut FakeInner) {
        if !i.jobs.iter().any(|j| j.state == DoorJobState::Running) {
            if let Some(j) = i.jobs.iter_mut().find(|j| j.state == DoorJobState::Queued) {
                j.state = DoorJobState::Running;
            }
        }
    }
}

impl HostDoorPort for FakeHostDoor {
    fn state(&self) -> Result<DoorState, String> {
        Ok(self.inner.borrow().state.clone())
    }
    fn answer_offer(&self, call: &str, yes: bool) -> Result<String, String> {
        let mut i = self.inner.borrow_mut();
        if i.state.card_call.as_deref() != Some(call) {
            return Err("There is no such question waiting.".into());
        }
        i.log.push(format!("offer {}", if yes { "yes" } else { "no" }));
        i.state.card_call = None;
        if yes {
            i.state.active = true;
            Ok("Open.".into())
        } else {
            i.state.offered = false;
            Ok("Not opened: you said no.".into())
        }
    }
    fn revoke(&self) -> Result<String, String> {
        let mut i = self.inner.borrow_mut();
        i.log.push("revoke".into());
        i.state.offered = false;
        i.state.active = false;
        Ok("The folder was let go.".into())
    }
    fn list(&self, dir: &str) -> Result<DirListing, String> {
        let i = self.inner.borrow();
        if !i.state.active {
            return Err("The offered folder waits for your yes.".into());
        }
        Ok(DirListing { dir: dir.into(), entries: i.entries.clone(), truncated: false })
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let i = self.inner.borrow();
        i.entries.iter().find(|e| e.name == path && !e.is_dir).map(|e| vec![b'x'; e.size as usize]).ok_or_else(|| "no such file".to_string())
    }
    fn copy_ask(&self, inbound: bool, paths: &[String], dest: &str, _exists: DoorExists) -> Result<(String, String), String> {
        let mut i = self.inner.borrow_mut();
        i.next_call += 1;
        let call = format!("copy-{}", i.next_call);
        let files = paths.len();
        let words = format!("Copy {files} file{} from {} to {}? Nothing starts before you say yes.", if files == 1 { "" } else { "s" }, if inbound { "Ann's laptop" } else { "your files" }, if inbound { format!("your files, folder {dest}") } else { "Ann's laptop".to_string() });
        let view = DoorJobView { id: 0, state: DoorJobState::Queued, inbound, files, bytes: files as u64 * 10, done_files: 0, done_bytes: 0, words: words.clone() };
        i.pending.push((call.clone(), view));
        i.log.push(format!("ask {}", paths.join(",")));
        Ok((call, words))
    }
    fn copy_answer(&self, call: &str, yes: bool) -> Result<String, String> {
        let mut i = self.inner.borrow_mut();
        let p = i.pending.iter().position(|(c, _)| c == call).ok_or("There is no such question waiting.")?;
        let (_, mut v) = i.pending.remove(p);
        i.log.push(format!("answer {}", if yes { "yes" } else { "no" }));
        if !yes {
            return Ok("Not copied: you said no.".into());
        }
        i.next_job += 1;
        let id = i.next_job;
        v.id = id;
        i.jobs.push(v);
        FakeHostDoor::promote(&mut i);
        Ok(format!("Copy {id} is queued."))
    }
    fn jobs(&self) -> Result<Vec<DoorJobView>, String> {
        Ok(self.inner.borrow().jobs.clone())
    }
    fn step(&self) -> Result<Vec<DoorJobView>, String> {
        let mut i = self.inner.borrow_mut();
        for j in i.jobs.iter_mut().filter(|j| j.state == DoorJobState::Running) {
            j.done_files += 1;
            j.done_bytes += 10;
            if j.done_files >= j.files {
                j.state = DoorJobState::Done;
                j.words = format!("Copied {} files.", j.done_files);
            }
        }
        FakeHostDoor::promote(&mut i);
        Ok(i.jobs.clone())
    }
    fn control(&self, job: u64, action: DoorAction) -> Result<String, String> {
        let mut i = self.inner.borrow_mut();
        i.log.push(format!("{} {job}", action.word().to_lowercase().replace(' ', "_")));
        let j = i.jobs.iter_mut().find(|j| j.id == job).ok_or("There is no such copy.")?;
        if j.state.finished() {
            return Err(format!("Copy {job} is already {}.", j.state.word()));
        }
        j.state = match action {
            DoorAction::Pause => DoorJobState::Paused,
            DoorAction::Resume => DoorJobState::Queued,
            DoorAction::Cancel => DoorJobState::Cancelled,
            DoorAction::RunNow => DoorJobState::Running,
        };
        FakeHostDoor::promote(&mut i);
        Ok(format!("Copy {job}: {}.", action.word().to_lowercase()))
    }
}
