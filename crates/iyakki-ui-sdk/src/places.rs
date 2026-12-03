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
}

impl MemDrive {
    pub fn new(id: &str, name: &str) -> MemDrive {
        MemDrive { id: id.into(), name: name.into(), allowed: false, files: BTreeMap::new(), uploads: BTreeMap::new(), n: 0, max_chunk: 1 << 20 }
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
