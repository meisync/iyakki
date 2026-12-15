//! Places: the model of the one Files app (F-SDK-5900) and the contract of a cloud drive connector (F-SDK-5901). WHAT: a [`Place`] is somewhere files live (the person's own
//! files, the host computer, a remote server, object storage, a cloud drive); [`PlaceConnector`] is what every place beyond the person's own files answers (sign-in state and
//! the consent card in plain words, list, read, write, delete, make a folder, a share link, and an upload in chunks that can resume); [`Places`] is the list the app shows (the
//! person's own files first, then the connectors, each behind its own switch); [`MemDrive`] is the in-memory connector for tests and the browser preview, following the rules a
//! real drive follows (a path is plain, nothing is reached before the person consented, a chunk must arrive in order, a replace is asked for). WHY: the app must not care which
//! place it shows, and a vendor connector (Google Drive, OneDrive, Dropbox: PARKED, F-SDK-5901's real part) is one more implementation of the same trait, written in-house over
//! the vendor's public REST API with its tokens only in the vault. NOT here: any network, any token, the copy job between two places (the app's next slice).
//! HOW to remove: delete this file, `places_tests.rs` and the `pub mod places;` lines in `lib.rs`.

use crate::files::{DirListing, EntryInfo, FilesError, FilesPort, MAX_ENTRIES};
use std::collections::BTreeMap;

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    /// The person's own files (the Files tile and view today).
    Own,
    /// The computer the window runs on (HOST FILES).
    Host,
    /// A server over SFTP or FTPS (REMOTE FILES).
    Remote,
    /// Object storage (an S3-compatible bucket first).
    Object,
    /// A cloud drive (Google Drive, OneDrive, Dropbox, WebDAV, Nextcloud, ...).
    Drive,
}

/// Whether a place can be read now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceState {
    Ready,
    /// The person has not allowed the app to reach this place; the card says in plain words what it may reach.
    NeedsConsent(String),
    /// Signed out or the provider refused the token: the person signs in again.
    SignedOut,
    /// The place is not reachable now (the sentence says why).
    Offline(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// A short plain id (`own`, `drive-a`); never a path or a secret.
    pub id: String,
    pub kind: PlaceKind,
    /// The name the person sees.
    pub name: String,
    pub state: PlaceState,
}

/// An opened read in ranges ([`PlaceConnector::read_open`]): the session to read from, the size of the file and the md5 the provider reports (`None` when it says none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeOpen {
    pub session: String,
    pub size: u64,
    pub md5: Option<String>,
}

/// How far a file that a place fetches into the person's folder ([`PlaceConnector::fetch_start`]) has come: `end` is `None` while it runs, then `Ok(sentence)` or `Err(sentence)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    pub done: u64,
    pub total: u64,
    pub end: Option<Result<String, String>>,
}

/// One file of a copy INTO a place (D-BULKCOPY-1): `local` is a path in the person's files, `name` the path below the target folder (a folder copy brings `sub/x.txt`), `size` its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendFile {
    pub local: String,
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceError {
    /// In a sentence for the person.
    Refused(String),
    /// The person has not consented or is signed out: ask first.
    NotAllowed,
    NotFound,
    /// There is a file there and the call did not say replace.
    Exists,
    /// A chunk came at the wrong offset (the number says where the next one belongs: resume from there).
    WrongOffset(u64),
    /// This place does not do that.
    Unavailable,
    /// The place is working on it (a server far away): the words say what; ask again on the next beat. Never an empty answer.
    Busy(String),
}

impl PlaceError {
    pub fn sentence(&self) -> String {
        match self {
            PlaceError::Refused(s) => s.clone(),
            PlaceError::NotAllowed => "Allow this place first, then sign in.".into(),
            PlaceError::NotFound => "That is not there.".into(),
            PlaceError::Exists => "There is already a file with that name.".into(),
            PlaceError::WrongOffset(n) => format!("The upload continues from byte {n}."),
            PlaceError::Unavailable => "This place cannot do that.".into(),
            PlaceError::Busy(s) => s.clone(),
        }
    }
}

/// What every place beyond the person's own files answers. Paths are relative to the place's top (`""` is the top) and never contain `..`.
pub trait PlaceConnector {
    fn place(&self) -> Place;
    /// What the app may reach, in plain words: shown on the consent card before the first sign-in.
    fn consent_card(&self) -> String;
    /// The person said yes on the card. A real drive then opens the provider's own sign-in page in the Browser (device code where it offers one) and the core keeps the token in
    /// the vault; the app never sees it.
    fn grant(&mut self) -> Result<(), PlaceError>;
    fn sign_out(&mut self);
    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError>;
    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError>;
    fn write(&mut self, path: &str, bytes: &[u8], replace: bool) -> Result<(), PlaceError>;
    fn make_dir(&mut self, path: &str) -> Result<(), PlaceError>;
    fn delete(&mut self, path: &str) -> Result<(), PlaceError>;
    /// A link the person can share (the provider's own sharing model, shown as it is).
    fn share_link(&mut self, path: &str) -> Result<String, PlaceError>;
    /// Start a chunked upload of `total` bytes to `path`; the session id.
    fn upload_begin(&mut self, path: &str, total: u64, replace: bool) -> Result<String, PlaceError>;
    /// Send the bytes that begin at `offset`; the next offset. A wrong offset answers [`PlaceError::WrongOffset`] with the right one.
    fn upload_chunk(&mut self, session: &str, offset: u64, bytes: &[u8]) -> Result<u64, PlaceError>;
    /// Where a cut upload continues.
    fn upload_next(&mut self, session: &str) -> Result<u64, PlaceError>;
    /// The last byte arrived: the file appears.
    fn upload_finish(&mut self, session: &str) -> Result<(), PlaceError>;

    // ---- F-SDK-9910: what a real vendor drive (Google Drive) adds. Every method has a default, so a connector that needs none of it (the made-up drive, a port place) stays as it is. ----

    /// After `grant`: the address of the provider's own sign-in page, to be shown on the open-address card and opened in the Browser only after the person's yes. `None`: no page is needed.
    fn sign_in_address(&mut self) -> Option<String> {
        None
    }
    /// The person said no on the open-address card, or closed it: stop the sign-in that waits.
    fn sign_in_cancel(&mut self) {}
    /// While a sign-in waits: `None` until it ends, then once `Ok(account)` or `Err(sentence)`.
    fn poll_sign_in(&mut self) -> Option<Result<String, String>> {
        None
    }
    /// A question to put to the person before a share link is made: `(call, the card in words)`. `None`: no question of its own (the link is made at once, as before).
    fn share_ask(&mut self, _path: &str) -> Result<Option<(String, String)>, PlaceError> {
        Ok(None)
    }
    /// The person's answer to the share card: the link only for a yes.
    fn share_answer(&mut self, _call: &str, _yes: bool) -> Result<Option<String>, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// Delete `path` and say in words where it went. The default deletes and says so; a drive that moves to a trash says that (and for how long).
    fn delete_words(&mut self, path: &str) -> Result<String, PlaceError> {
        self.delete(path)?;
        Ok(format!("Deleted {path}."))
    }
    /// What the place can tell about itself in short lines (the account, the access it holds, the space used, the switches). Empty for most places.
    fn details(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Turn one of the place's own switches on or off (`share`, `readonly`); the sentence says what changed.
    fn switch(&mut self, _which: &str, _on: bool) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// Remove the drive for good: the grant is revoked at the provider and the saved sign-in deleted. `None`: this place has no such action.
    fn remove(&mut self) -> Option<Result<String, PlaceError>> {
        None
    }

    // ---- F-SDK-9950a / b: what a real vendor drive adds for rename, move and big reads. Defaults say "this place cannot do that", so a connector that needs none of it stays as it is. ----

    /// Whether this place renames and moves inside itself (the Files app shows its Rename button and moves with one call instead of copy and delete).
    fn renames(&self) -> bool {
        false
    }
    /// Whether the place may be changed now: `Err` with the sentence when it is read only (a drive connected read only, a service account without full access).
    /// Asked BEFORE a card is shown, so the person is never asked to agree to something that will be refused.
    fn allows_changes(&mut self) -> Result<(), PlaceError> {
        Ok(())
    }
    /// Give `path` a new name in the same folder (`new_name` is one plain name); the sentence says what changed.
    fn rename(&mut self, _path: &str, _new_name: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// Move `path` to `to` (a path in the same place; its folder may differ, its last name may too); the sentence says what changed.
    fn move_within(&mut self, _path: &str, _to: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// Open `path` for a read in ranges (any size). `resume_at` bytes are already held by the reader. A place that cannot do it says [`PlaceError::Unavailable`].
    fn read_open(&mut self, _path: &str, _resume_at: u64) -> Result<RangeOpen, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// The next bytes of an opened read, at most `len`, exactly from `offset` (a wrong offset answers [`PlaceError::WrongOffset`]); the last range ends the read and the place checks the whole.
    fn read_range(&mut self, _session: &str, _offset: u64, _len: usize) -> Result<Vec<u8>, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    // ---- F-SDK-5903a: a place whose bytes the CORE brings into the person's folder through its own transfer queue (a server of Remote files). Defaults: none. ----

    /// Whether a file of this place is brought to the person's folder by the core's transfer queue (the app then needs no local sink of its own).
    fn fetches(&self) -> bool {
        false
    }
    /// The card before one fetch: it names the server (host and port), the file, its size and the folder it lands in. Refuses in words (not open yet, a name that is already there).
    fn fetch_card(&mut self, _path: &str, _size: u64) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// The person said yes to the card: queue the file; the id of the transfer.
    fn fetch_start(&mut self, _path: &str) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// How far the transfer is (`None`: the core does not know that id).
    fn fetch_state(&mut self, _id: u64) -> Option<Fetch> {
        None
    }
    /// Whether a copy of files INTO this place goes through the core's transfer queue (D-BULKCOPY-1).
    fn sends(&self) -> bool {
        false
    }
    /// The ONE warning card of a copy of `files` into `dir`: server, host:port, folder, count, bytes, that files there WILL BE REPLACED (and how many, when known). Queues and logs nothing.
    fn send_card(&mut self, _dir: &str, _files: &[SendFile]) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// The person said yes to that card (it covers this copy only): queue every file, log the approval; the ids of the transfers.
    fn send_start(&mut self, _dir: &str, _files: &[SendFile]) -> Result<Vec<u64>, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    /// How far the whole copy is; its end is said once and logged once (`None`: no ids).
    fn send_state(&mut self, _ids: &[u64]) -> Option<Fetch> {
        None
    }
    /// A sentence to show where the top folder lists nothing (a service account that nothing was shared with: what to do), or `None`. Asked after an empty listing.
    fn empty_note(&mut self, _dir: &str) -> Option<String> {
        None
    }
    /// The place is signed in through a page of the provider: the app shows Connect while it is not connected, Disconnect and Reconnect while it is.
    fn connects(&self) -> bool {
        false
    }
}

/// One files port shared by two holders (the places list and the embedded `FilesView` of the one Files app): a clone is another handle on the same port, so a change asked in the
/// view and a listing asked by the list see the same files. Single threaded, like every view.
#[derive(Clone)]
pub struct SharedFiles(std::rc::Rc<std::cell::RefCell<Box<dyn FilesPort>>>);

impl SharedFiles {
    pub fn new(port: Box<dyn FilesPort>) -> SharedFiles {
        SharedFiles(std::rc::Rc::new(std::cell::RefCell::new(port)))
    }
}

impl FilesPort for SharedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.borrow_mut().list(dir)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.0.borrow_mut().read_text(path, max)
    }
    fn change(&mut self, c: &crate::files::Change) -> Result<crate::files::Ask, FilesError> {
        self.0.borrow_mut().change(c)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.0.borrow_mut().decide(call, approve)
    }
    // F-SDK-9904: the home permission of the app's own files port passes through the shared handle (a wrapper that forgot these would hide the card)
    fn root_label(&self) -> String {
        self.0.borrow().root_label()
    }
    fn home_first_use(&mut self) -> Option<crate::files::Ask> {
        self.0.borrow_mut().home_first_use()
    }
    fn home_offer(&mut self) -> Option<String> {
        self.0.borrow_mut().home_offer()
    }
    fn request_home(&mut self, folder: &str) -> Result<crate::files::Ask, FilesError> {
        self.0.borrow_mut().request_home(folder)
    }
}

/// A path a place accepts: plain names only (no `..`, no empty part, no NUL or control character, no `\`).
pub fn plain_path(path: &str) -> bool {
    path.is_empty() || path.split('/').all(|n| !n.is_empty() && n != "." && n != ".." && !n.contains('\\') && !n.chars().any(char::is_control))
}

/// The places the app shows: the person's own files first, then each connector. A connector the person has not allowed shows its card and is never called.
pub struct Places {
    own: Box<dyn FilesPort>,
    connectors: Vec<Box<dyn PlaceConnector>>,
}

impl Places {
    pub fn new(own: Box<dyn FilesPort>) -> Places {
        Places { own, connectors: Vec::new() }
    }

    /// Add a connector (each is behind its own switch: the caller adds only the ones the person switched on). An id used before is refused.
    pub fn add(&mut self, c: Box<dyn PlaceConnector>) -> bool {
        let id = c.place().id;
        if id == "own" || self.connectors.iter().any(|x| x.place().id == id) {
            return false;
        }
        self.connectors.push(c);
        true
    }

    /// The list: own files first, then the connectors in the order they were added.
    pub fn list(&self) -> Vec<Place> {
        let mut v = vec![Place { id: "own".into(), kind: PlaceKind::Own, name: "My files".into(), state: PlaceState::Ready }];
        v.extend(self.connectors.iter().map(|c| c.place()));
        v
    }

    fn connector(&mut self, id: &str) -> Result<&mut Box<dyn PlaceConnector>, PlaceError> {
        self.connectors.iter_mut().find(|c| c.place().id == id).ok_or(PlaceError::NotFound)
    }

    /// The consent card of a place (empty for the person's own files).
    pub fn consent_card(&self, id: &str) -> String {
        self.connectors.iter().find(|c| c.place().id == id).map(|c| c.consent_card()).unwrap_or_default()
    }

    pub fn grant(&mut self, id: &str) -> Result<(), PlaceError> {
        self.connector(id)?.grant()
    }

    /// Open a folder of a place. The own place goes through the files port; any other place must be ready, so a call never reaches a place the person did not allow.
    pub fn open(&mut self, id: &str, dir: &str) -> Result<DirListing, PlaceError> {
        if !plain_path(dir) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if id == "own" {
            return self.own.list(dir).map_err(|e| match e {
                FilesError::Unavailable => PlaceError::Unavailable,
                other => PlaceError::Refused(other.sentence()),
            });
        }
        let c = self.connector(id)?;
        if c.place().state != PlaceState::Ready {
            return Err(PlaceError::NotAllowed);
        }
        c.list(dir)
    }

    /// F-SDK-9910: the sign-in address a place wants opened after `grant` (see [`PlaceConnector::sign_in_address`]).
    pub fn sign_in_address(&mut self, id: &str) -> Option<String> {
        self.connector(id).ok()?.sign_in_address()
    }

    pub fn sign_in_cancel(&mut self, id: &str) {
        if let Ok(c) = self.connector(id) {
            c.sign_in_cancel();
        }
    }

    pub fn poll_sign_in(&mut self, id: &str) -> Option<Result<String, String>> {
        self.connector(id).ok()?.poll_sign_in()
    }

    /// The question before a share link, for a place that has one (the place must be ready).
    pub fn share_ask(&mut self, id: &str, path: &str) -> Result<Option<(String, String)>, PlaceError> {
        self.ready(id)?.share_ask(path)
    }

    pub fn share_answer(&mut self, id: &str, call: &str, yes: bool) -> Result<Option<String>, PlaceError> {
        self.ready(id)?.share_answer(call, yes)
    }

    /// The short lines a ready place tells about itself.
    pub fn details(&mut self, id: &str) -> Vec<String> {
        match self.ready(id) {
            Ok(c) => c.details(),
            Err(_) => Vec::new(),
        }
    }

    pub fn switch(&mut self, id: &str, which: &str, on: bool) -> Result<String, PlaceError> {
        self.connector(id)?.switch(which, on)
    }

    /// F-SDK-9950a: does this place rename and move inside itself (the Files app then shows Rename and moves in one call).
    /// F-SDK-5903a: whether the place brings its files to the person's folder through the core's queue (see [`PlaceConnector::fetches`]).
    pub fn fetches(&self, id: &str) -> bool {
        self.connectors.iter().find(|c| c.place().id == id).is_some_and(|c| c.fetches())
    }

    /// F-SDK-5903a (D-BULKCOPY-1): does this place take a copy of files INTO it through the core's queue.
    pub fn sends(&self, id: &str) -> bool {
        self.connectors.iter().find(|c| c.place().id == id).is_some_and(|c| c.sends())
    }

    pub fn renames(&self, id: &str) -> bool {
        self.connectors.iter().find(|c| c.place().id == id).is_some_and(|c| c.renames())
    }

    /// F-SDK-9950d: does this place sign in through a page of its provider (Connect, Disconnect and Reconnect instead of Allow).
    pub fn connects(&self, id: &str) -> bool {
        self.connectors.iter().find(|c| c.place().id == id).is_some_and(|c| c.connects())
    }

    /// F-SDK-9978a: what the ready place says where `dir` lists nothing (what to do), or `None`.
    pub fn empty_note(&mut self, id: &str, dir: &str) -> Option<String> {
        self.ready(id).ok()?.empty_note(dir)
    }

    /// F-SDK-9950a: rename `path` of a ready place.
    pub fn rename(&mut self, id: &str, path: &str, new_name: &str) -> Result<String, PlaceError> {
        self.ready(id)?.rename(path, new_name)
    }

    /// F-SDK-9950a: move `path` of a ready place to `to`, inside the same place.
    pub fn move_within(&mut self, id: &str, path: &str, to: &str) -> Result<String, PlaceError> {
        self.ready(id)?.move_within(path, to)
    }

    /// F-SDK-9950a: may the ready place be changed now (`Err` says why not, in words).
    pub fn allows_changes(&mut self, id: &str) -> Result<(), PlaceError> {
        self.ready(id)?.allows_changes()
    }

    /// Remove a drive (no readiness needed: a drive that is waiting for sign-in can be removed too).
    pub fn remove(&mut self, id: &str) -> Option<Result<String, PlaceError>> {
        self.connector(id).ok()?.remove()
    }

    /// The connector of a ready place, for the app's calls (read, write, delete, share).
    pub fn ready(&mut self, id: &str) -> Result<&mut Box<dyn PlaceConnector>, PlaceError> {
        let c = self.connector(id)?;
        if c.place().state != PlaceState::Ready {
            return Err(PlaceError::NotAllowed);
        }
        Ok(c)
    }
}

/// A made-up cloud drive: files in memory, a consent step, chunked uploads that can resume.
pub struct MemDrive {
    id: String,
    name: String,
    allowed: bool,
    files: BTreeMap<String, Option<Vec<u8>>>,
    uploads: BTreeMap<String, (String, u64, bool, Vec<u8>)>,
    n: u32,
    /// The provider's chunk size limit; a bigger chunk is refused.
    pub max_chunk: usize,
    /// F-SDK-9950b: the opened ranged reads: session -> (path, the next byte).
    reads: BTreeMap<String, (String, u64)>,
}

impl MemDrive {
    pub fn new(id: &str, name: &str) -> MemDrive {
        MemDrive { id: id.into(), name: name.into(), allowed: false, files: BTreeMap::new(), uploads: BTreeMap::new(), n: 0, max_chunk: 1 << 20, reads: BTreeMap::new() }
    }

    /// A file already in the drive (the folders above it appear).
    pub fn put(&mut self, path: &str, bytes: &[u8]) {
        let mut p = crate::files::parent(path);
        while !p.is_empty() {
            self.files.entry(p.clone()).or_insert(None);
            p = crate::files::parent(&p);
        }
        self.files.insert(path.into(), Some(bytes.to_vec()));
    }

    pub fn bytes_of(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).and_then(|b| b.clone())
    }

    fn gate(&self) -> Result<(), PlaceError> {
        if self.allowed { Ok(()) } else { Err(PlaceError::NotAllowed) }
    }
}

impl PlaceConnector for MemDrive {
    fn place(&self) -> Place {
        Place { id: self.id.clone(), kind: PlaceKind::Drive, name: self.name.clone(), state: if self.allowed { PlaceState::Ready } else { PlaceState::NeedsConsent(self.consent_card()) } }
    }

    fn consent_card(&self) -> String {
        format!("Files may list, read, write, copy and delete the files in your {} and make share links. It cannot see anything else on your account. You can sign out at any time.", self.name)
    }

    fn grant(&mut self) -> Result<(), PlaceError> {
        self.allowed = true;
        Ok(())
    }

    fn sign_out(&mut self) {
        self.allowed = false;
        self.uploads.clear();
    }

    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        self.gate()?;
        if !plain_path(dir) || (!dir.is_empty() && !matches!(self.files.get(dir), Some(None))) {
            return Err(PlaceError::NotFound);
        }
        let mut entries: Vec<EntryInfo> = self
            .files
            .iter()
            .filter(|(p, _)| !p.is_empty() && crate::files::parent(p) == dir)
            .map(|(p, b)| EntryInfo { name: p.rsplit('/').next().unwrap_or(p).to_string(), is_dir: b.is_none(), size: b.as_ref().map_or(0, |b| b.len() as u64) })
            .collect();
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let truncated = entries.len() > MAX_ENTRIES;
        entries.truncate(MAX_ENTRIES);
        Ok(DirListing { dir: dir.into(), entries, truncated })
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError> {
        self.gate()?;
        match self.files.get(path) {
            Some(Some(b)) if plain_path(path) => Ok(b.clone()),
            _ => Err(PlaceError::NotFound),
        }
    }

    fn write(&mut self, path: &str, bytes: &[u8], replace: bool) -> Result<(), PlaceError> {
        self.gate()?;
        if !plain_path(path) || path.is_empty() {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if self.files.contains_key(path) && !replace {
            return Err(PlaceError::Exists);
        }
        self.put(path, bytes);
        Ok(())
    }

    fn make_dir(&mut self, path: &str) -> Result<(), PlaceError> {
        self.gate()?;
        if !plain_path(path) || path.is_empty() {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if self.files.contains_key(path) {
            return Err(PlaceError::Exists);
        }
        let mut up = crate::files::parent(path);
        while !up.is_empty() {
            self.files.entry(up.clone()).or_insert(None);
            up = crate::files::parent(&up);
        }
        self.files.insert(path.into(), None);
        Ok(())
    }

    fn delete(&mut self, path: &str) -> Result<(), PlaceError> {
        self.gate()?;
        if !self.files.contains_key(path) || path.is_empty() {
            return Err(PlaceError::NotFound);
        }
        let below = format!("{path}/");
        self.files.retain(|p, _| p != path && !p.starts_with(&below));
        Ok(())
    }

    fn share_link(&mut self, path: &str) -> Result<String, PlaceError> {
        self.gate()?;
        if !self.files.contains_key(path) || path.is_empty() {
            return Err(PlaceError::NotFound);
        }
        Ok(format!("https://drive.example/{}/share/{}", self.id, path.replace(' ', "%20")))
    }

    fn upload_begin(&mut self, path: &str, total: u64, replace: bool) -> Result<String, PlaceError> {
        self.gate()?;
        if !plain_path(path) || path.is_empty() {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if self.files.contains_key(path) && !replace {
            return Err(PlaceError::Exists);
        }
        self.n += 1;
        let id = format!("up{}", self.n);
        self.uploads.insert(id.clone(), (path.into(), total, replace, Vec::new()));
        Ok(id)
    }

    fn upload_chunk(&mut self, session: &str, offset: u64, bytes: &[u8]) -> Result<u64, PlaceError> {
        self.gate()?;
        let max = self.max_chunk;
        let (_, total, _, got) = self.uploads.get_mut(session).ok_or(PlaceError::NotFound)?;
        if bytes.len() > max {
            return Err(PlaceError::Refused(format!("A chunk is at most {max} bytes.")));
        }
        if offset != got.len() as u64 {
            return Err(PlaceError::WrongOffset(got.len() as u64));
        }
        if got.len() as u64 + bytes.len() as u64 > *total {
            return Err(PlaceError::Refused("More bytes arrived than the upload announced.".into()));
        }
        got.extend_from_slice(bytes);
        Ok(got.len() as u64)
    }

    fn upload_next(&mut self, session: &str) -> Result<u64, PlaceError> {
        self.gate()?;
        self.uploads.get(session).map(|u| u.3.len() as u64).ok_or(PlaceError::NotFound)
    }

    fn renames(&self) -> bool {
        true
    }

    fn rename(&mut self, path: &str, new_name: &str) -> Result<String, PlaceError> {
        self.gate()?;
        if new_name.is_empty() || new_name.contains('/') || !plain_path(new_name) || path.is_empty() {
            return Err(PlaceError::Refused("A new name is one plain name.".into()));
        }
        let to = crate::files::join(&crate::files::parent(path), new_name);
        self.move_within(path, &to)?;
        Ok(format!("Renamed {path} to {new_name}."))
    }

    fn move_within(&mut self, path: &str, to: &str) -> Result<String, PlaceError> {
        self.gate()?;
        if !plain_path(path) || !plain_path(to) || path.is_empty() || to.is_empty() {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        if !self.files.contains_key(path) {
            return Err(PlaceError::NotFound);
        }
        if to == path || to.starts_with(&format!("{path}/")) {
            return Err(PlaceError::Refused("A folder cannot go into itself.".into()));
        }
        if self.files.contains_key(to) {
            return Err(PlaceError::Exists);
        }
        let below = format!("{path}/");
        let moved: Vec<(String, Option<Vec<u8>>)> = self.files.iter().filter(|(p, _)| *p == path || p.starts_with(&below)).map(|(p, b)| (p.clone(), b.clone())).collect();
        self.files.retain(|p, _| p != path && !p.starts_with(&below));
        let mut up = crate::files::parent(to);
        while !up.is_empty() {
            self.files.entry(up.clone()).or_insert(None);
            up = crate::files::parent(&up);
        }
        for (p, b) in moved {
            self.files.insert(format!("{to}{}", &p[path.len()..]), b);
        }
        Ok(format!("Moved {path} to {to}."))
    }

    fn read_open(&mut self, path: &str, resume_at: u64) -> Result<RangeOpen, PlaceError> {
        self.gate()?;
        let Some(Some(b)) = self.files.get(path).filter(|_| plain_path(path)) else { return Err(PlaceError::NotFound) };
        if resume_at > b.len() as u64 {
            return Err(PlaceError::Refused(format!("{path} holds {} bytes: a read cannot continue from byte {resume_at}.", b.len())));
        }
        let size = b.len() as u64;
        self.n += 1;
        let id = format!("rd{}", self.n);
        self.reads.insert(id.clone(), (path.into(), resume_at));
        Ok(RangeOpen { session: id, size, md5: None })
    }

    fn read_range(&mut self, session: &str, offset: u64, len: usize) -> Result<Vec<u8>, PlaceError> {
        self.gate()?;
        let (path, next) = self.reads.get(session).cloned().ok_or(PlaceError::NotFound)?;
        if offset != next {
            return Err(PlaceError::WrongOffset(next));
        }
        let b = self.files.get(&path).cloned().flatten().ok_or(PlaceError::NotFound)?;
        let end = (next as usize).saturating_add(len).min(b.len());
        let piece = b[next as usize..end].to_vec();
        if end == b.len() {
            self.reads.remove(session);
        } else {
            self.reads.insert(session.into(), (path, end as u64));
        }
        Ok(piece)
    }

    fn upload_finish(&mut self, session: &str) -> Result<(), PlaceError> {
        self.gate()?;
        let (path, total, _replace, got) = self.uploads.get(session).cloned().ok_or(PlaceError::NotFound)?;
        if got.len() as u64 != total {
            return Err(PlaceError::Refused(format!("{} of {} bytes arrived: send the rest first.", got.len(), total)));
        }
        self.uploads.remove(session);
        self.put(&path, &got);
        Ok(())
    }
}

#[cfg(test)]
mod places_tests;
