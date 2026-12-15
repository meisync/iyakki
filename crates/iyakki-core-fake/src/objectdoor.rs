//! A made-up object storage for the tests of apps (F-SDK-9580): the same door as the real core's (`Files::object_store`), in memory, with the rules the apps rely on (only the Files app, a saved store
//! before anything else, a write never replaces, a delete of what is not there says so, a link only for a key that is there, a key shown to nobody). It is NOT a bucket and speaks to no network; the real code's
//! protocol tests are in `iyakki-agent` against a made-up server. Test handles: [`FakeObjectStore::add_store`], [`FakeObjectStore::put`], [`FakeObjectStore::log`].

use std::collections::BTreeMap;
use std::sync::Mutex;

use iyakki_core_api::objectdoor::{GONE, TAKEN, b64_decode, b64_encode, check_object_req, ObjectEntry, ObjectReply, ObjectReq, MAX_OBJECT_LIST, NO_OBJECT_DOOR};

#[derive(Default)]
struct Inner {
    /// label -> (bucket, key -> bytes)
    stores: BTreeMap<String, (String, BTreeMap<String, Vec<u8>>)>,
    log: Vec<String>,
}

#[derive(Default)]
pub struct FakeObjectStore(Mutex<Inner>);

fn lk(m: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeObjectStore {
    /// A saved store (what the vault's four entries make in the real core).
    pub fn add_store(&self, label: &str, bucket: &str) {
        lk(&self.0).stores.insert(label.into(), (bucket.into(), BTreeMap::new()));
    }

    pub fn put(&self, label: &str, key: &str, bytes: &[u8]) {
        if let Some(s) = lk(&self.0).stores.get_mut(label) {
            s.1.insert(key.into(), bytes.to_vec());
        }
    }

    pub fn bytes_of(&self, label: &str, key: &str) -> Option<Vec<u8>> {
        lk(&self.0).stores.get(label).and_then(|s| s.1.get(key).cloned())
    }

    /// The audit lines so far (names only: a label, a key, a size; never a byte of a file or a key of the person).
    pub fn log(&self) -> Vec<String> {
        lk(&self.0).log.clone()
    }

    pub fn call(&self, app: &str, req: &ObjectReq) -> Result<ObjectReply, String> {
        if app != "files" {
            return Err("only the Files app may use object storage".into());
        }
        check_object_req(req)?;
        let mut i = lk(&self.0);
        if let ObjectReq::Places = req {
            return Ok(ObjectReply::Places { labels: i.stores.keys().cloned().collect() });
        }
        if let ObjectReq::Save { label, .. } = req {
            i.log.push(format!("save {label}"));
            i.stores.entry(label.clone()).or_insert_with(|| (label.clone(), BTreeMap::new()));
            return Ok(ObjectReply::Done { words: format!("The storage {label} is saved in your vault.") });
        }
        let label = req.label().unwrap_or_default().to_string();
        let not_set = || format!("The storage {label} is not set up: add its address and keys in Settings.");
        if let ObjectReq::Forget { .. } = req {
            if i.stores.remove(&label).is_none() {
                return Err(not_set());
            }
            i.log.push(format!("forget {label}"));
            return Ok(ObjectReply::Done { words: format!("The storage {label} is taken out of your vault.") });
        }
        let (bucket, files) = i.stores.get_mut(&label).ok_or_else(not_set)?;
        let bucket = bucket.clone();
        match req {
            ObjectReq::List { prefix, .. } => {
                let pre = if prefix.is_empty() || prefix.ends_with('/') { prefix.clone() } else { format!("{prefix}/") };
                let mut dirs = std::collections::BTreeSet::new();
                let mut objs = Vec::new();
                for (k, v) in files.iter() {
                    let Some(rest) = k.strip_prefix(&pre) else { continue };
                    match rest.split_once('/') {
                        Some((d, _)) => {
                            dirs.insert(d.to_string());
                        }
                        None => objs.push(ObjectEntry { name: rest.to_string(), is_dir: false, size: v.len() as u64 }),
                    }
                }
                let mut entries: Vec<ObjectEntry> = dirs.into_iter().map(|d| ObjectEntry { name: d, is_dir: true, size: 0 }).collect();
                entries.extend(objs);
                let truncated = entries.len() > MAX_OBJECT_LIST;
                entries.truncate(MAX_OBJECT_LIST);
                Ok(ObjectReply::Entries { bucket, entries, truncated })
            }
            ObjectReq::Get { key, .. } => files.get(key).map(|b| ObjectReply::Bytes { bytes_b64: b64_encode(b) }).ok_or_else(|| GONE.to_string()),
            ObjectReq::Exists { key, .. } => Ok(ObjectReply::Flag { yes: files.contains_key(key) }),
            ObjectReq::Put { key, bytes_b64, .. } => {
                if files.contains_key(key) {
                    return Err(TAKEN.into());
                }
                let bytes = b64_decode(bytes_b64).ok_or("The file bytes are not valid base64.")?;
                let n = bytes.len();
                files.insert(key.clone(), bytes);
                i.log.push(format!("put {label} {key} {n}"));
                Ok(ObjectReply::Done { words: format!("Saved {key}.") })
            }
            ObjectReq::Delete { key, .. } => {
                if files.remove(key).is_none() {
                    return Err(GONE.into());
                }
                i.log.push(format!("delete {label} {key}"));
                Ok(ObjectReply::Done { words: format!("Deleted {key}.") })
            }
            ObjectReq::Link { key, secs, .. } => {
                if !files.contains_key(key) {
                    return Err(GONE.into());
                }
                i.log.push(format!("link {label} {key} {secs}"));
                Ok(ObjectReply::Text { text: format!("https://{bucket}.example.test/{key}?expires={secs}") })
            }
            ObjectReq::Places | ObjectReq::Save { .. } | ObjectReq::Forget { .. } => Err(NO_OBJECT_DOOR.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::objectdoor::SecretText;

    fn req_put(label: &str, key: &str, b: &[u8]) -> ObjectReq {
        ObjectReq::Put { label: label.into(), key: key.into(), bytes_b64: b64_encode(b) }
    }

    fn store() -> FakeObjectStore {
        let s = FakeObjectStore::default();
        s.add_store("nas", "backup");
        s
    }

    #[test]
    fn only_the_files_app_may_use_the_door_and_a_store_that_is_not_saved_is_named() {
        let s = store();
        assert!(s.call("chat", &ObjectReq::Places).unwrap_err().contains("only the Files app"));
        let e = s.call("files", &ObjectReq::List { label: "other".into(), prefix: String::new() }).unwrap_err();
        assert!(e.contains("other") && e.contains("not set up"), "{e}");
        assert_eq!(s.call("files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec!["nas".into()] });
    }

    #[test]
    fn a_listing_is_one_level_with_folders_first_and_a_write_never_replaces() {
        let s = store();
        s.call("files", &req_put("nas", "docs/a.txt", b"a")).unwrap();
        s.call("files", &req_put("nas", "docs/deep/b.txt", b"bb")).unwrap();
        s.call("files", &req_put("nas", "top.txt", b"ccc")).unwrap();
        let ObjectReply::Entries { bucket, entries, .. } = s.call("files", &ObjectReq::List { label: "nas".into(), prefix: String::new() }).unwrap() else { panic!() };
        assert_eq!(bucket, "backup");
        assert_eq!(entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), vec![("docs", true), ("top.txt", false)]);
        let ObjectReply::Entries { entries, .. } = s.call("files", &ObjectReq::List { label: "nas".into(), prefix: "docs/".into() }).unwrap() else { panic!() };
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["deep", "a.txt"]);
        assert!(s.call("files", &req_put("nas", "top.txt", b"new")).unwrap_err().contains("already a file"));
        assert_eq!(s.bytes_of("nas", "top.txt").unwrap(), b"ccc", "the old file is untouched");
    }

    #[test]
    fn read_exists_delete_and_link_say_what_happened_and_the_audit_has_names_only() {
        let s = store();
        s.put("nas", "a.txt", b"hello");
        assert_eq!(s.call("files", &ObjectReq::Get { label: "nas".into(), key: "a.txt".into() }).unwrap(), ObjectReply::Bytes { bytes_b64: b64_encode(b"hello") });
        assert_eq!(s.call("files", &ObjectReq::Exists { label: "nas".into(), key: "zz".into() }).unwrap(), ObjectReply::Flag { yes: false });
        assert!(s.call("files", &ObjectReq::Link { label: "nas".into(), key: "zz".into(), secs: 60 }).is_err(), "no link for a key that is not there");
        assert!(matches!(s.call("files", &ObjectReq::Link { label: "nas".into(), key: "a.txt".into(), secs: 60 }).unwrap(), ObjectReply::Text { .. }));
        s.call("files", &ObjectReq::Delete { label: "nas".into(), key: "a.txt".into() }).unwrap();
        assert!(s.call("files", &ObjectReq::Delete { label: "nas".into(), key: "a.txt".into() }).is_err());
        assert_eq!(s.log(), vec!["link nas a.txt 60".to_string(), "delete nas a.txt".to_string()]);
    }

    #[test]
    fn saving_and_forgetting_a_store_changes_the_places_and_the_keys_are_in_no_audit_line() {
        let s = FakeObjectStore::default();
        let save = ObjectReq::Save { label: "nas".into(), address: "https://h/b".into(), access_key: SecretText("AKIASECRETKEY".into()), secret_key: SecretText("wJalrSECRETVALUE".into()), region: String::new() };
        s.call("files", &save).unwrap();
        assert_eq!(s.call("files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec!["nas".into()] });
        s.call("files", &ObjectReq::Forget { label: "nas".into() }).unwrap();
        assert_eq!(s.call("files", &ObjectReq::Places).unwrap(), ObjectReply::Places { labels: vec![] });
        let log = s.log().join("\n");
        assert!(!log.contains("SECRET") && log.contains("save nas") && log.contains("forget nas"), "{log}");
        assert!(s.call("files", &ObjectReq::Forget { label: "nas".into() }).is_err());
    }
}
