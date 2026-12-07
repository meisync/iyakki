//! F-SDK-5900: a place that is a folder tree behind a [`FilesPort`] the core supplies: a remote server (SFTP or FTPS, once the core's port
//! reaches it), a host folder, or a drive once it is mounted. It is READ ONLY for now: the person must say yes on the consent card first (until
//! then nothing is listed or read), a sign-out closes it again, an offline place says why, a path with dots never reaches the port, and every
//! change is refused in words. A place that can change files is a later slice (the copy job of F-SDK-5900 and the write path of each core port).
//! WHY one adapter: the app must not care which place it shows; a port that lists and reads files is enough to show it. HOW to remove: delete
//! this file, `placeport_tests.rs` and the `pub mod placeport;` and `mod placeport_tests;` lines in `lib.rs`.

use super::files::{DirListing, FilesError, FilesPort};
use super::places::{plain_path, Place, PlaceConnector, PlaceError, PlaceKind, PlaceState};

/// The most a read of one file returns (the same bound as the copy of a file between places: 256 KB).
const READ_MAX: usize = 256 * 1024;

/// A place backed by a files port the core supplies.
pub struct PortPlace {
    id: String,
    name: String,
    kind: PlaceKind,
    port: Box<dyn FilesPort>,
    /// The person said yes on the card (and has not signed out since).
    allowed: bool,
    /// Why the place cannot be reached now, when it cannot.
    offline: Option<String>,
}

impl PortPlace {
    pub fn new(id: &str, name: &str, kind: PlaceKind, port: Box<dyn FilesPort>) -> PortPlace {
        PortPlace { id: id.into(), name: name.into(), kind, port, allowed: false, offline: None }
    }

    /// Mark the place unreachable with the sentence the person sees (the core reports it). Nothing clears it yet: a new `PortPlace` is made when the place comes back.
    pub fn set_offline(&mut self, why: &str) {
        self.offline = Some(why.into());
    }

    /// The name of the kind of place, in plain words for the consent card.
    fn kind_word(&self) -> &'static str {
        match self.kind {
            PlaceKind::Host => "this computer",
            PlaceKind::Remote => "the server",
            PlaceKind::Drive => "the drive",
            PlaceKind::Object => "the storage",
            PlaceKind::Own => "your files",
        }
    }

    /// Ready to read: the person allowed it and it is reachable.
    fn ready(&self) -> Result<(), PlaceError> {
        if !self.allowed {
            return Err(PlaceError::NotAllowed);
        }
        match &self.offline {
            Some(why) => Err(PlaceError::Refused(why.clone())),
            None => Ok(()),
        }
    }
}

/// The port's own answer in the place's words.
fn from_port(e: FilesError) -> PlaceError {
    match e {
        FilesError::Unavailable => PlaceError::Unavailable,
        FilesError::Refused(s) | FilesError::Waiting(s) => PlaceError::Refused(s),
    }
}

/// Every change is refused: the place is read only for now (after the person allowed it, so the card still comes first).
fn read_only(allowed: bool) -> PlaceError {
    if allowed {
        PlaceError::Refused("This place is read only in Files for now: nothing is changed here.".into())
    } else {
        PlaceError::NotAllowed
    }
}

impl PlaceConnector for PortPlace {
    fn place(&self) -> Place {
        let state = if !self.allowed {
            PlaceState::NeedsConsent(self.consent_card())
        } else if let Some(why) = &self.offline {
            PlaceState::Offline(why.clone())
        } else {
            PlaceState::Ready
        };
        Place { id: self.id.clone(), kind: self.kind, name: self.name.clone(), state }
    }

    fn consent_card(&self) -> String {
        format!(
            "Files may list and read the files of {} on {}. Nothing is changed or sent from it. The app keeps this until you sign out of it.",
            self.name,
            self.kind_word()
        )
    }

    fn grant(&mut self) -> Result<(), PlaceError> {
        self.allowed = true;
        Ok(())
    }

    fn sign_out(&mut self) {
        self.allowed = false;
    }

    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        if !plain_path(dir) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        self.ready()?;
        self.port.list(dir).map_err(from_port)
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError> {
        if !plain_path(path) {
            return Err(PlaceError::Refused("That path is not allowed.".into()));
        }
        self.ready()?;
        self.port.read_text(path, READ_MAX).map(String::into_bytes).map_err(from_port)
    }

    fn write(&mut self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), PlaceError> {
        Err(read_only(self.allowed))
    }

    fn make_dir(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(read_only(self.allowed))
    }

    fn delete(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(read_only(self.allowed))
    }

    fn share_link(&mut self, _path: &str) -> Result<String, PlaceError> {
        Err(read_only(self.allowed))
    }

    fn upload_begin(&mut self, _path: &str, _total: u64, _replace: bool) -> Result<String, PlaceError> {
        Err(read_only(self.allowed))
    }

    fn upload_chunk(&mut self, _session: &str, _offset: u64, _bytes: &[u8]) -> Result<u64, PlaceError> {
        Err(read_only(self.allowed))
    }

    fn upload_next(&mut self, _session: &str) -> Result<u64, PlaceError> {
        Err(read_only(self.allowed))
    }

    fn upload_finish(&mut self, _session: &str) -> Result<(), PlaceError> {
        Err(read_only(self.allowed))
    }
}
