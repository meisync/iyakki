//! F-SDK-9580: object storage (an S3-compatible bucket) as places of the one Files app, over the core. WHAT: [`CoreObjectPort`] is an [`ObjectPort`] that is a THIN CLIENT of the core's object storage door
//! (`Files::object_store`): every list, read, write, delete and link is one request to the core, which reads the address and the keys from the vault, signs the request and sends it through its
//! network door. This file holds no key, no address and no network; it turns the core's sentences into the places contract. [`object_places`] makes one place for each store saved in the vault
//! (nothing is added when none is saved, and nothing is asked of the network to make the strip). The place asks for the person's yes first (`ObjectPlace`). HOW to remove: delete this file, its
//! `mod` line and the `drives.extend(...object_places...)` line in `make_files`.

use std::cell::RefCell;
use std::sync::Arc;

use iyakki_core_api::objectdoor::{b64_decode, b64_encode, ObjectReply, ObjectReq, GONE, NO_OBJECT_DOOR, TAKEN};
use iyakki_core_api::Core;
use iyakki_ui_sdk::files::EntryInfo;
use iyakki_ui_sdk::objectplace::{ObjectPlace, ObjectPort};
use iyakki_ui_sdk::places::{PlaceConnector, PlaceError};

/// The id of a store's place in the strip and in the chat tools.
pub fn place_id(label: &str) -> String {
    format!("object-{label}")
}

pub struct CoreObjectPort {
    core: Arc<dyn Core>,
    user: String,
    label: String,
    /// The bucket's name, known after the first listing; the label until then.
    bucket: RefCell<String>,
}

/// The core's sentence as the places contract has it.
fn to_err(e: String) -> PlaceError {
    if e == GONE {
        PlaceError::NotFound
    } else if e == TAKEN {
        PlaceError::Exists
    } else if e == NO_OBJECT_DOOR {
        PlaceError::Unavailable
    } else {
        PlaceError::Refused(e)
    }
}

impl CoreObjectPort {
    fn new(core: Arc<dyn Core>, user: &str, label: &str) -> CoreObjectPort {
        CoreObjectPort { core, user: user.into(), label: label.into(), bucket: RefCell::new(label.into()) }
    }

    fn call(&self, req: ObjectReq) -> Result<ObjectReply, PlaceError> {
        self.core.files().object_store(&self.user, iyakki_app_files::ID, &req).map_err(to_err)
    }

    fn odd() -> PlaceError {
        PlaceError::Refused("The storage answered in a way this version does not know.".into())
    }
}

impl ObjectPort for CoreObjectPort {
    fn bucket(&self) -> String {
        self.bucket.borrow().clone()
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<EntryInfo>, PlaceError> {
        match self.call(ObjectReq::List { label: self.label.clone(), prefix: prefix.into() })? {
            ObjectReply::Entries { bucket, entries, .. } => {
                *self.bucket.borrow_mut() = bucket;
                Ok(entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect())
            }
            _ => Err(Self::odd()),
        }
    }

    fn get(&mut self, key: &str) -> Result<Vec<u8>, PlaceError> {
        match self.call(ObjectReq::Get { label: self.label.clone(), key: key.into() })? {
            ObjectReply::Bytes { bytes_b64 } => b64_decode(&bytes_b64).ok_or_else(Self::odd),
            _ => Err(Self::odd()),
        }
    }

    fn exists(&mut self, key: &str) -> Result<bool, PlaceError> {
        match self.call(ObjectReq::Exists { label: self.label.clone(), key: key.into() })? {
            ObjectReply::Flag { yes } => Ok(yes),
            _ => Err(Self::odd()),
        }
    }

    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), PlaceError> {
        match self.call(ObjectReq::Put { label: self.label.clone(), key: key.into(), bytes_b64: b64_encode(bytes) })? {
            ObjectReply::Done { .. } => Ok(()),
            _ => Err(Self::odd()),
        }
    }

    fn delete(&mut self, key: &str) -> Result<(), PlaceError> {
        match self.call(ObjectReq::Delete { label: self.label.clone(), key: key.into() })? {
            ObjectReply::Done { .. } => Ok(()),
            _ => Err(Self::odd()),
        }
    }

    fn link(&mut self, key: &str, secs: u64) -> Result<String, PlaceError> {
        match self.call(ObjectReq::Link { label: self.label.clone(), key: key.into(), secs })? {
            ObjectReply::Text { text } => Ok(text),
            _ => Err(Self::odd()),
        }
    }
}

/// One place for each store saved in the vault of `user`; none when the core serves no object storage or none is saved.
pub fn object_places(core: &Arc<dyn Core>, user: &str) -> Vec<Box<dyn PlaceConnector>> {
    let Ok(ObjectReply::Places { labels }) = core.files().object_store(user, iyakki_app_files::ID, &ObjectReq::Places) else { return Vec::new() };
    labels.into_iter().map(|l| Box::new(ObjectPlace::new(&place_id(&l), &format!("Storage: {l}"), Box::new(CoreObjectPort::new(core.clone(), user, &l)))) as Box<dyn PlaceConnector>).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_app_files::FilesApp;
    use iyakki_ui_sdk::places::PlaceState;

    fn rig(tag: &str) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        (cx, core, user)
    }

    #[test]
    fn no_place_is_added_until_a_store_is_saved_and_then_one_for_each() {
        let (cx, core, user) = rig("obj-places");
        assert!(object_places(&cx.core, &user).is_empty());
        let app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files"]);
        core.file_tree_fake().objects.add_store("nas", "backup");
        core.file_tree_fake().objects.add_store("cloud", "photos");
        let places = object_places(&cx.core, &user);
        assert_eq!(places.iter().map(|p| p.place().name).collect::<Vec<_>>(), ["Storage: cloud", "Storage: nas"]);
        let app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files", "Storage: cloud", "Storage: nas"], "the strip has them");
    }

    #[test]
    fn a_place_asks_first_and_then_lists_writes_reads_links_and_deletes_through_the_core() {
        let (cx, core, user) = rig("obj-flow");
        core.file_tree_fake().objects.add_store("nas", "backup");
        let mut p = object_places(&cx.core, &user).remove(0);
        assert!(matches!(p.place().state, PlaceState::NeedsConsent(_)));
        assert_eq!(p.list("").unwrap_err(), PlaceError::NotAllowed, "nothing is asked of the core before the yes");
        p.grant().unwrap();
        p.write("docs/a.txt", b"hello", false).unwrap();
        assert_eq!(core.file_tree_fake().objects.bytes_of("nas", "docs/a.txt").unwrap(), b"hello");
        assert_eq!(p.list("").unwrap().entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), vec![("docs", true)]);
        assert_eq!(p.read("docs/a.txt").unwrap(), b"hello");
        assert_eq!(p.write("docs/a.txt", b"new", false).unwrap_err(), PlaceError::Exists, "a write never replaces");
        assert!(p.consent_card().contains("backup"), "{}", p.consent_card());
        let link = p.share_link("docs/a.txt").unwrap();
        assert!(link.contains("docs/a.txt"));
        p.delete("docs/a.txt").unwrap();
        assert_eq!(p.read("docs/a.txt").unwrap_err(), PlaceError::NotFound);
        let log = core.file_tree_fake().objects.log().join("\n");
        assert!(log.contains("put nas docs/a.txt 5") && log.contains("delete nas docs/a.txt"), "{log}");
    }

    #[test]
    fn the_cores_sentences_become_the_places_errors() {
        assert_eq!(to_err(GONE.into()), PlaceError::NotFound);
        assert_eq!(to_err(TAKEN.into()), PlaceError::Exists);
        assert_eq!(to_err(NO_OBJECT_DOOR.into()), PlaceError::Unavailable, "a core without object storage adds no place and an old one says this place cannot do that");
        assert_eq!(to_err("The storage refused the keys.".into()), PlaceError::Refused("The storage refused the keys.".into()));
    }
}
