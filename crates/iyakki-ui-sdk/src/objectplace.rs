//! F-SDK-5902: object storage (an S3-compatible bucket) as a place of the one Files app. The app sees only an [`ObjectPort`] (list, get, put, delete, a link): the
//! core holds the keys, signs the requests and reaches the server; this file never sees a key. Prefixes are folders one level at a time, a write never replaces
//! unless told, a share link is a question first (it says who can read and for how long), and an upload in pieces is kept until the last byte so the key appears
//! whole or not at all. [`MemObjects`] is the made-up bucket of the tests. NOT here: the core call that serves a real bucket to the Files app (F-SDK-9576).
//! HOW to remove: delete this file, `objectplace_tests.rs` and their lines in `lib.rs`.

use std::collections::BTreeMap;

use super::files::{DirListing, EntryInfo};
use super::places::{plain_path, Place, PlaceConnector, PlaceError, PlaceKind, PlaceState};

/// The most a share link lives when the app asks for one: one hour.
pub const LINK_SECS: u64 = 3600;

/// What the core gives the app for one bucket.
pub trait ObjectPort {
    /// The bucket's name, for the card and the details (never a key).
    fn bucket(&self) -> String;
    /// One level under `prefix` (`""` is the top): folders first, then objects.
    fn list(&mut self, prefix: &str) -> Result<Vec<EntryInfo>, PlaceError>;
    fn get(&mut self, key: &str) -> Result<Vec<u8>, PlaceError>;
    fn exists(&mut self, key: &str) -> Result<bool, PlaceError>;
    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), PlaceError>;
    fn delete(&mut self, key: &str) -> Result<(), PlaceError>;
    /// A link that reads `key` for `secs` seconds.
    fn link(&mut self, key: &str, secs: u64) -> Result<String, PlaceError>;
}

/// The place: consent first, then the port.
pub struct ObjectPlace {
    id: String,
    name: String,
    port: Box<dyn ObjectPort>,
    allowed: bool,
    uploads: BTreeMap<String, (String, u64, bool, Vec<u8>)>,
    asks: BTreeMap<String, String>,
    n: u32,
}

impl ObjectPlace {
    pub fn new(id: &str, name: &str, port: Box<dyn ObjectPort>) -> ObjectPlace {
        ObjectPlace { id: id.into(), name: name.into(), port, allowed: false, uploads: BTreeMap::new(), asks: BTreeMap::new(), n: 0 }
    }

    fn ready(&self) -> Result<(), PlaceError> {
        if self.allowed { Ok(()) } else { Err(PlaceError::NotAllowed) }
    }

    fn checked(&self, path: &str) -> Result<(), PlaceError> {
        if plain_path(path) { Ok(()) } else { Err(PlaceError::Refused("That path is not allowed.".into())) }
    }
}

fn hours(secs: u64) -> String {
    if secs.is_multiple_of(3600) {
        let h = secs / 3600;
        format!("{h} hour{}", if h == 1 { "" } else { "s" })
    } else {
        format!("{} minutes", secs / 60)
    }
}

impl PlaceConnector for ObjectPlace {
    fn place(&self) -> Place {
        let state = if self.allowed { PlaceState::Ready } else { PlaceState::NeedsConsent(self.consent_card()) };
        Place { id: self.id.clone(), kind: PlaceKind::Object, name: self.name.clone(), state }
    }

    fn consent_card(&self) -> String {
        format!("Files may list, read, write and delete the objects of the bucket {} ({}). The core signs each request with the keys in the vault; this app never sees them. It keeps this until you sign out of it.", self.port.bucket(), self.name)
    }

    fn grant(&mut self) -> Result<(), PlaceError> {
        self.allowed = true;
        Ok(())
    }

    fn sign_out(&mut self) {
        self.allowed = false;
        self.uploads.clear();
        self.asks.clear();
    }

    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        self.checked(dir)?;
        self.ready()?;
        Ok(DirListing { dir: dir.into(), entries: self.port.list(dir)?, truncated: false })
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError> {
        self.checked(path)?;
        self.ready()?;
        self.port.get(path)
    }

    fn write(&mut self, path: &str, bytes: &[u8], replace: bool) -> Result<(), PlaceError> {
        self.checked(path)?;
        self.ready()?;
        if !replace && self.port.exists(path)? {
            return Err(PlaceError::Exists);
        }
        self.port.put(path, bytes)
    }

    fn make_dir(&mut self, path: &str) -> Result<(), PlaceError> {
        self.checked(path)?;
        self.ready()?;
        self.port.put(&format!("{path}/"), &[])
    }

    fn delete(&mut self, path: &str) -> Result<(), PlaceError> {
        self.checked(path)?;
        self.ready()?;
        if !self.port.exists(path)? {
            return Err(PlaceError::NotFound);
        }
        self.port.delete(path)
    }

    fn share_link(&mut self, path: &str) -> Result<String, PlaceError> {
        self.checked(path)?;
        self.ready()?;
        self.port.link(path, LINK_SECS)
    }

    fn share_ask(&mut self, path: &str) -> Result<Option<(String, String)>, PlaceError> {
        self.checked(path)?;
        self.ready()?;
        if !self.port.exists(path)? {
            return Err(PlaceError::NotFound);
        }
        self.n += 1;
        let call = format!("link{}", self.n);
        self.asks.insert(call.clone(), path.into());
        Ok(Some((call, format!("Make a link to `{path}`? Anyone who holds the link can read it for {}, with no sign-in. The link is not kept.", hours(LINK_SECS)))))
    }

    fn share_answer(&mut self, call: &str, yes: bool) -> Result<Option<String>, PlaceError> {
        let Some(path) = self.asks.remove(call) else { return Err(PlaceError::Unavailable) };
        if !yes {
            return Ok(None);
        }
        self.port.link(&path, LINK_SECS).map(Some)
    }

    fn upload_begin(&mut self, path: &str, total: u64, replace: bool) -> Result<String, PlaceError> {
        self.checked(path)?;
        self.ready()?;
        if !replace && self.port.exists(path)? {
            return Err(PlaceError::Exists);
        }
        self.n += 1;
        let id = format!("up{}", self.n);
        self.uploads.insert(id.clone(), (path.into(), total, replace, Vec::new()));
        Ok(id)
    }

    fn upload_chunk(&mut self, session: &str, offset: u64, bytes: &[u8]) -> Result<u64, PlaceError> {
        self.ready()?;
        let Some((_, total, _, held)) = self.uploads.get_mut(session) else { return Err(PlaceError::NotFound) };
        if offset != held.len() as u64 {
            return Err(PlaceError::WrongOffset(held.len() as u64));
        }
        if held.len() as u64 + bytes.len() as u64 > *total {
            return Err(PlaceError::Refused("More bytes came than the upload announced.".into()));
        }
        held.extend_from_slice(bytes);
        Ok(held.len() as u64)
    }

    fn upload_next(&mut self, session: &str) -> Result<u64, PlaceError> {
        self.uploads.get(session).map(|u| u.3.len() as u64).ok_or(PlaceError::NotFound)
    }

    fn upload_finish(&mut self, session: &str) -> Result<(), PlaceError> {
        self.ready()?;
        let Some((path, total, _, held)) = self.uploads.remove(session) else { return Err(PlaceError::NotFound) };
        if held.len() as u64 != total {
            self.uploads.insert(session.into(), (path, total, false, held));
            return Err(PlaceError::Refused("The last bytes have not arrived yet.".into()));
        }
        self.port.put(&path, &held)
    }

    fn details(&mut self) -> Vec<String> {
        vec![format!("Bucket: {}", self.port.bucket()), "Requests are signed by the core with the keys in the vault.".into()]
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the made-up bucket
// ---------------------------------------------------------------------------------------------------------------------

/// A made-up bucket in memory (the tests'); `offline` answers every call with one sentence.
pub struct MemObjects {
    bucket: String,
    objects: BTreeMap<String, Vec<u8>>,
    down: Option<String>,
}

impl MemObjects {
    pub fn new(bucket: &str) -> MemObjects {
        MemObjects { bucket: bucket.into(), objects: BTreeMap::new(), down: None }
    }

    pub fn offline(bucket: &str, why: &str) -> MemObjects {
        MemObjects { bucket: bucket.into(), objects: BTreeMap::new(), down: Some(why.into()) }
    }

    pub fn put_object(&mut self, key: &str, bytes: &[u8]) {
        self.objects.insert(key.into(), bytes.to_vec());
    }

    fn up(&self) -> Result<(), PlaceError> {
        match &self.down {
            Some(w) => Err(PlaceError::Refused(w.clone())),
            None => Ok(()),
        }
    }
}

impl ObjectPort for MemObjects {
    fn bucket(&self) -> String {
        self.bucket.clone()
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<EntryInfo>, PlaceError> {
        self.up()?;
        let prefix = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
        let mut dirs: Vec<String> = Vec::new();
        let mut files: Vec<EntryInfo> = Vec::new();
        for (k, v) in self.objects.iter().filter(|(k, _)| k.starts_with(&prefix)) {
            let rel = &k[prefix.len()..];
            match rel.split_once('/') {
                Some((d, _)) => {
                    if !dirs.iter().any(|x| x == d) {
                        dirs.push(d.to_string());
                    }
                }
                None if !rel.is_empty() => files.push(EntryInfo { name: rel.into(), is_dir: false, size: v.len() as u64 }),
                None => {}
            }
        }
        let mut out: Vec<EntryInfo> = dirs.into_iter().map(|d| EntryInfo { name: d, is_dir: true, size: 0 }).collect();
        out.extend(files);
        Ok(out)
    }

    fn get(&mut self, key: &str) -> Result<Vec<u8>, PlaceError> {
        self.up()?;
        self.objects.get(key).cloned().ok_or(PlaceError::NotFound)
    }

    fn exists(&mut self, key: &str) -> Result<bool, PlaceError> {
        self.up()?;
        Ok(self.objects.contains_key(key))
    }

    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), PlaceError> {
        self.up()?;
        self.objects.insert(key.into(), bytes.to_vec());
        Ok(())
    }

    fn delete(&mut self, key: &str) -> Result<(), PlaceError> {
        self.up()?;
        self.objects.remove(key).map(|_| ()).ok_or(PlaceError::NotFound)
    }

    fn link(&mut self, key: &str, secs: u64) -> Result<String, PlaceError> {
        self.up()?;
        if !self.objects.contains_key(key) {
            return Err(PlaceError::NotFound);
        }
        Ok(format!("mem://{}/{key}?expires={secs}", self.bucket))
    }
}
