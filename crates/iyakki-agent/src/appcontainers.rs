//! F-SDK-9403 / F-SDK-9902: who calls `Containers::open` at an app's first open and `close_all` at sign-out, with the folder key from the person's vault. WHAT: [`AppContainers`] wraps
//! `iyakki_approot::Containers` for ONE signed-in person: [`AppContainers::open_for`] opens the container of an app whose manifest says `"storage": "encrypted"`, `"compressed"` or
//! `"encrypted+compressed"` (a plain app, or none, has no container and nothing happens), and [`AppContainers::sign_out`] is `close_all`. The key of an encrypted folder is 32 random bytes
//! kept in the person's OWN vault under `appdata-key-<app>` (so it is wrapped by the sign-in secret: the vault opens with the sign-in, the folder opens with the vault, and a locked vault
//! opens nothing); it is made the first time, before the file system exists, and never appears in a command line, a log or an audit line. Stricter choices (the plan was silent): a
//! vault that cannot be read NEVER makes a new key (it would hide the folder behind a key nobody can find again), and the key is zeroed after the call.
//! [`open_for_user`] and [`on_logout`] are the two call sites the core uses (the tile opener in `store::tilehub` and `Services::on_logout`). The real kernel (loop device, the in-house
//! dm-crypt path, mkfs, mount) exists on the IYAKKI system only; elsewhere the call says so in words. HOW to remove: delete this file, its `mod` line and the two call sites; folders stay plain.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use iyakki_approot::{ContainerKernel, Containers, OpenError, Roots, StorageMode};
use zeroize::Zeroizing;

/// What the container code needs from the person's vault: one named secret read and written. A vault that is locked or unreadable answers `Err`, never `Ok(None)`.
pub trait KeyVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<String>>, String>;
    fn set(&mut self, name: &str, value: &str) -> Result<(), String>;
}

impl KeyVault for crate::vault::LocalVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<String>>, String> {
        match crate::vault::LocalVault::get(self, name) {
            Ok(v) => Ok(Some(v)),
            Err(crate::vault::VaultError::NotFound(_)) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        crate::vault::LocalVault::set(self, name, value).map_err(|e| e.to_string())
    }
}

/// The vault name of an app's folder key.
pub fn key_name(app: &str) -> String {
    format!("appdata-key-{app}")
}

fn hex(b: &[u8]) -> Zeroizing<String> {
    Zeroizing::new(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn unhex(s: &str) -> Option<Zeroizing<Vec<u8>>> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    (0..32).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect::<Option<Vec<u8>>>().map(Zeroizing::new)
}

/// The open containers of one signed-in person.
pub struct AppContainers {
    containers: Containers,
}

impl AppContainers {
    /// Over a kernel (a made-up one in tests, the real one in [`AppContainers::real`]).
    pub fn new(home: &Path, kernel: Box<dyn ContainerKernel>) -> AppContainers {
        AppContainers { containers: Containers::new(Roots::new(home), kernel) }
    }

    /// The real kernel steps (`losetup`, `iyakki_storage::dm`, `mkfs`, `mount`): on the IYAKKI system only.
    pub fn real(home: &Path) -> Result<AppContainers, String> {
        if !Path::new("/etc/iyakki").is_dir() {
            return Err("app folders in a container run on the IYAKKI system only".into());
        }
        let kernel = iyakki_approot::CommandKernel::new(iyakki_core_local::appcontainer::ProcessRunner, iyakki_core_local::appcontainer::DmCrypt);
        Ok(AppContainers::new(home, Box::new(kernel)))
    }

    /// The key of an encrypted folder: read from the vault, or made and stored there the first time. An unreadable vault is an error, never a new key.
    fn key_of(&self, app: &str, vault: &mut dyn KeyVault) -> Result<Zeroizing<Vec<u8>>, String> {
        let name = key_name(app);
        match vault.get(&name).map_err(|e| format!("the folder key of {app} could not be read ({e}); sign in again"))? {
            Some(v) => unhex(&v).ok_or_else(|| format!("the folder key of {app} in your vault is damaged; it was not replaced")),
            None => {
                let mut raw = Zeroizing::new(vec![0u8; 32]);
                iyakki_sec::random_fill(&mut raw).map_err(|e| format!("no random bytes for the folder key: {e}"))?;
                // stored BEFORE the folder is made: a crash after this loses nothing, a crash before it leaves no folder
                vault.set(&name, &hex(&raw)).map_err(|e| format!("the folder key could not be kept in your vault ({e}); the folder was not made"))?;
                Ok(raw)
            }
        }
    }

    /// Open the container of `app` at its first open. `mode` is the manifest's `storage` word (`None` or `plain`: nothing to open). Opening an open one does nothing.
    pub fn open_for(&self, app: &str, mode: Option<&str>, vault: &mut dyn KeyVault) -> Result<(), String> {
        let Some(word) = mode else { return Ok(()) };
        let mode = StorageMode::parse(word).map_err(|e| e.to_string())?;
        if mode == StorageMode::Plain {
            return Ok(());
        }
        let key = if mode.encrypted() && !self.containers.is_open(app) { Some(self.key_of(app, vault)?) } else { None };
        self.containers.open(app, mode, key.as_deref().map(Vec::as_slice)).map_err(|e: OpenError| e.to_string())
    }

    /// The apps whose container is open.
    pub fn open_apps(&self) -> Vec<String> {
        self.containers.open_apps()
    }

    /// Sign-out: unmount and close everything this person had open.
    pub fn sign_out(&self) -> Result<(), String> {
        self.containers.close_all().map_err(|e| e.to_string())
    }
}

static BY_USER: Mutex<Option<HashMap<String, Arc<AppContainers>>>> = Mutex::new(None);

/// The core's call at an app's first open: open its container for `user` (made on the first call from the real kernel). The vault is the person's own, already unlocked at sign-in.
pub fn open_for_user(user: &str, home: &Path, app: &str, mode: Option<&str>, vault: &mut dyn KeyVault) -> Result<(), String> {
    if mode.is_none_or(|m| m.trim().eq_ignore_ascii_case("plain")) {
        return Ok(());
    }
    let mine = {
        let mut all = BY_USER.lock().unwrap_or_else(|e| e.into_inner());
        let map = all.get_or_insert_with(HashMap::new);
        match map.get(user) {
            Some(c) => c.clone(),
            None => {
                let c = Arc::new(AppContainers::real(home)?);
                map.insert(user.to_string(), c.clone());
                c
            }
        }
    };
    mine.open_for(app, mode, vault)
}

/// F-SDK-9987: apply what the app's manifest says about storage before its container is opened: the app's root is made, its `size_limit_mb` becomes the app's size limit, and a word
/// of a container with no usable limit is refused in words. An app that says neither word nor limit is not touched.
pub fn apply_manifest(home: &Path, app: &str, word: Option<&str>, limit_mb: Option<u32>) -> Result<(), String> {
    if word.is_none_or(|w| w.trim().is_empty()) && limit_mb.is_none() {
        return Ok(());
    }
    let roots = Roots::new(home);
    roots.ensure(app).map_err(|e| e.to_string())?;
    roots.apply_manifest_storage(app, word.unwrap_or(""), limit_mb.unwrap_or(0)).map(|_| ()).map_err(|e| e.to_string())
}

/// The core's call at sign-out: close what `user` had open. A failure is reported in words and the entry is kept so a later call can try again.
pub fn on_logout(user: &str) -> Result<(), String> {
    let mine = BY_USER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(user).cloned());
    let Some(c) = mine else { return Ok(()) };
    c.sign_out()?;
    if let Some(m) = BY_USER.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(user);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A made-up vault: names to values, locked or not.
    #[derive(Default)]
    struct FakeVault {
        secrets: BTreeMap<String, String>,
        locked: bool,
        full: bool,
    }
    impl KeyVault for FakeVault {
        fn get(&self, name: &str) -> Result<Option<Zeroizing<String>>, String> {
            if self.locked {
                return Err("the vault is locked".into());
            }
            Ok(self.secrets.get(name).map(|v| Zeroizing::new(v.clone())))
        }
        fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
            if self.locked || self.full {
                return Err("the vault cannot be written".into());
            }
            self.secrets.insert(name.into(), value.into());
            Ok(())
        }
    }

    /// A made-up kernel: it records the steps and the key it was given (a test may look at the key; a real kernel never prints it).
    struct FakeKernel {
        log: Arc<Mutex<Vec<String>>>,
        keys: Arc<Mutex<Vec<Vec<u8>>>>,
    }
    impl ContainerKernel for FakeKernel {
        fn make_file(&self, file: &Path, _size: u64) -> Result<(), String> {
            std::fs::write(file, b"container").map_err(|e| e.to_string())?;
            self.log.lock().unwrap().push("make".into());
            Ok(())
        }
        fn attach(&self, _f: &Path) -> Result<String, String> {
            self.log.lock().unwrap().push("attach".into());
            Ok("/dev/loop3".into())
        }
        fn crypt_format(&self, _d: &str, k: &[u8]) -> Result<(), String> {
            self.keys.lock().unwrap().push(k.to_vec());
            self.log.lock().unwrap().push("format".into());
            Ok(())
        }
        fn crypt_open(&self, _d: &str, n: &str, k: &[u8]) -> Result<String, String> {
            self.keys.lock().unwrap().push(k.to_vec());
            self.log.lock().unwrap().push("cryptopen".into());
            Ok(format!("/dev/mapper/{n}"))
        }
        fn crypt_close(&self, _n: &str) -> Result<(), String> {
            self.log.lock().unwrap().push("cryptclose".into());
            Ok(())
        }
        fn mkfs(&self, _d: &str, fs: &str) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("mkfs {fs}"));
            Ok(())
        }
        fn mount(&self, _d: &str, _a: &Path, fs: &str, _o: &str) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("mount {fs}"));
            Ok(())
        }
        fn unmount(&self, _a: &Path) -> Result<(), String> {
            self.log.lock().unwrap().push("unmount".into());
            Ok(())
        }
        fn detach(&self, _d: &str) -> Result<(), String> {
            self.log.lock().unwrap().push("detach".into());
            Ok(())
        }
    }

    type Fixture = (AppContainers, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<Vec<u8>>>>);

    fn fixture(tag: &str) -> Fixture {
        let h = std::env::temp_dir().join(format!("iyakki-appcont-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        let roots = Roots::new(&h);
        roots.ensure("notes").unwrap();
        roots.set_quota("notes", &iyakki_approot::Quota { total: Some(32 << 20), folders: vec![] }).unwrap();
        let (log, keys) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
        (AppContainers::new(&h, Box::new(FakeKernel { log: log.clone(), keys: keys.clone() })), log, keys)
    }

    #[test]
    fn an_encrypted_app_gets_a_key_made_once_kept_in_the_vault_and_the_same_key_opens_it_again_after_sign_out() {
        let (c, log, keys) = fixture("enc");
        let mut v = FakeVault::default();
        c.open_for("notes", Some("encrypted"), &mut v).unwrap();
        let stored = v.secrets.get(&key_name("notes")).expect("the key is in the vault").clone();
        assert_eq!(stored.len(), 64);
        assert_eq!(*log.lock().unwrap(), ["make", "attach", "format", "cryptopen", "mkfs ext4", "mount ext4"]);
        assert_eq!(keys.lock().unwrap()[0], unhex(&stored).unwrap().to_vec(), "the vault's key is the folder's key");
        // sign-out closes it, the next open reads the SAME key and formats nothing
        c.sign_out().unwrap();
        assert!(c.open_apps().is_empty());
        log.lock().unwrap().clear();
        c.open_for("notes", Some("encrypted"), &mut v).unwrap();
        assert_eq!(v.secrets[&key_name("notes")], stored, "the key was not made again");
        assert_eq!(*log.lock().unwrap(), ["attach", "cryptopen", "mount ext4"]);
        let seen = keys.lock().unwrap().clone();
        assert_eq!(seen[1], seen[0]);
    }

    /// F-SDK-9403 and F-SDK-9902 (lane sdk70z): the folder key lives in the person's REAL vault, the one `Services` opens at sign-in and wraps with the sign-in secret (a file on the
    /// disk, not a made-up map). Only the kernel steps are made up. The key made at the first open is the same after a sign-out and a new sign-in with the password, a person whose vault is
    /// not open gets a sentence and no folder and no key, and another person's vault does not hold it.
    #[test]
    fn the_folder_key_is_kept_in_the_real_vault_of_the_person_and_comes_back_after_a_new_sign_in() {
        use crate::services::Services;
        use iyakki_proxy::{Upstream, UpstreamResponse};
        struct Dead;
        impl Upstream for Dead {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
                Err("offline".into())
            }
        }
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-appcont-realvault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let s = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        /// The person's vault as `Services` serves it (the file vault that sign-in opened), the way the core's own call hands it over.
        struct Of<'a>(&'a Services, &'a str);
        impl KeyVault for Of<'_> {
            fn get(&self, name: &str) -> Result<Option<Zeroizing<String>>, String> {
                match self.0.user_get(self.1, name) {
                    Ok(v) => Ok(Some(v)),
                    Err(crate::vault::VaultError::NotFound(_)) => Ok(None),
                    Err(e) => Err(e.to_string()),
                }
            }
            fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
                self.0.user_set(self.1, name, value).map_err(|e| e.to_string())
            }
        }
        let (c, log, keys) = fixture("realvault");
        let home = d.join("home");
        std::fs::create_dir_all(&home).unwrap();
        // nobody signed in: the core's own call says so in words and makes nothing
        let e = s.open_app_container("pat", &home, "notes", Some("encrypted")).unwrap_err();
        assert!(e.contains("vault is not open"), "{e}");
        s.on_login("pat", "correct horse battery", false);
        assert!(s.user_vault_unlocked("pat"), "signing in opened pat's vault");
        c.open_for("notes", Some("encrypted"), &mut Of(&s, "pat")).unwrap();
        let first = keys.lock().unwrap()[0].clone();
        assert_eq!(first.len(), 32);
        assert_eq!(*log.lock().unwrap(), ["make", "attach", "format", "cryptopen", "mkfs ext4", "mount ext4"]);
        // the key is in the vault FILE, not in the clear anywhere on the disk
        let hexed: String = first.iter().map(|x| format!("{x:02x}")).collect();
        fn scan(dir: &Path, needle: &str, hits: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    scan(&p, needle, hits);
                } else if std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).contains(needle)).unwrap_or(false) {
                    hits.push(p.display().to_string());
                }
            }
        }
        let mut hits = Vec::new();
        scan(&d, &hexed, &mut hits);
        assert!(hits.is_empty(), "the key must not be readable on the disk: {hits:?}");
        // sign out and sign in again: the same key opens the folder, nothing is formatted again
        c.sign_out().unwrap();
        s.on_logout("pat", false);
        assert!(!s.user_vault_unlocked("pat"));
        s.on_login("pat", "correct horse battery", false);
        log.lock().unwrap().clear();
        c.open_for("notes", Some("encrypted"), &mut Of(&s, "pat")).unwrap();
        assert_eq!(*log.lock().unwrap(), ["attach", "cryptopen", "mount ext4"]);
        assert_eq!(keys.lock().unwrap()[1], first, "the vault gave back the same key after a new sign-in");
        // a locked vault makes no new key and opens nothing; another person's vault does not hold pat's key
        c.sign_out().unwrap();
        s.lock_user_vault("pat");
        let e = s.open_app_container("pat", &home, "notes", Some("encrypted")).unwrap_err();
        assert!(e.contains("vault is not open"), "{e}");
        s.on_login("sam", "another password", false);
        let (c2, log2, keys2) = fixture("realvault2");
        c2.open_for("notes", Some("encrypted"), &mut Of(&s, "sam")).unwrap();
        assert_eq!(log2.lock().unwrap().len(), 6, "sam's first open formats a folder of his own");
        assert_ne!(keys2.lock().unwrap()[0], first, "sam got a key of his own");
    }

    #[test]
    fn a_plain_app_or_none_opens_nothing_and_a_compressed_one_needs_no_key() {
        let (c, log, _) = fixture("plain");
        let mut v = FakeVault::default();
        c.open_for("notes", None, &mut v).unwrap();
        c.open_for("notes", Some("plain"), &mut v).unwrap();
        assert!(log.lock().unwrap().is_empty() && v.secrets.is_empty());
        c.open_for("notes", Some("compressed"), &mut v).unwrap();
        assert!(v.secrets.is_empty(), "a compressed folder has no key");
        assert_eq!(log.lock().unwrap().last().unwrap(), "mount btrfs");
        assert!(c.open_for("notes", Some("secret"), &mut v).unwrap_err().contains("storage mode"));
    }

    #[test]
    fn a_vault_that_cannot_be_read_or_written_never_makes_a_key_or_a_folder_and_a_damaged_key_is_never_replaced() {
        let (c, log, _) = fixture("locked");
        let mut locked = FakeVault { locked: true, ..Default::default() };
        let e = c.open_for("notes", Some("encrypted"), &mut locked).unwrap_err();
        assert!(e.contains("locked") && e.contains("sign in again"), "{e}");
        assert!(locked.secrets.is_empty() && log.lock().unwrap().is_empty());
        let mut full = FakeVault { full: true, ..Default::default() };
        assert!(c.open_for("notes", Some("encrypted"), &mut full).unwrap_err().contains("the folder was not made"));
        assert!(log.lock().unwrap().is_empty());
        let mut damaged = FakeVault::default();
        damaged.secrets.insert(key_name("notes"), "not a key".into());
        assert!(c.open_for("notes", Some("encrypted"), &mut damaged).unwrap_err().contains("damaged"));
        assert_eq!(damaged.secrets[&key_name("notes")], "not a key");
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn the_per_person_entry_points_say_where_a_container_cannot_run_and_sign_out_with_nothing_open_is_fine() {
        let h = std::env::temp_dir().join(format!("iyakki-appcont-user-{}", std::process::id()));
        let mut v = FakeVault::default();
        // a plain app never reaches the kernel
        assert!(open_for_user("amy", &h, "notes", None, &mut v).is_ok());
        assert!(open_for_user("amy", &h, "notes", Some("plain"), &mut v).is_ok());
        assert!(on_logout("nobody-opened-anything").is_ok());
        // off the IYAKKI system the real kernel is refused in words (on it, the call runs)
        if !Path::new("/etc/iyakki").is_dir() {
            assert!(open_for_user("amy", &h, "notes", Some("encrypted"), &mut v).unwrap_err().contains("IYAKKI system only"));
            assert!(v.secrets.is_empty());
        }
    }

    /// F-SDK-9987 (test first): the manifest's size limit becomes the app's quota (and its root is made) before the container is planned; no word and no limit touches nothing; a container
    /// without a usable limit is refused in words.
    #[test]
    fn the_manifest_limit_becomes_the_apps_quota_and_no_word_touches_nothing() {
        let h = std::env::temp_dir().join(format!("iyakki-appcont-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        apply_manifest(&h, "vault-app", Some("encrypted"), Some(64)).unwrap();
        assert_eq!(Roots::new(&h).quota("vault-app").and_then(|q| q.total), Some(64 << 20));
        apply_manifest(&h, "plain-app", Some("plain"), Some(20)).unwrap();
        assert_eq!(Roots::new(&h).quota("plain-app").and_then(|q| q.total), Some(20 << 20));
        apply_manifest(&h, "quiet-app", None, None).unwrap();
        assert!(Roots::new(&h).quota("quiet-app").is_none() && Roots::new(&h).root_of("quiet-app").is_err(), "an app that says nothing gets no root from this call");
        assert!(apply_manifest(&h, "no-limit", Some("compressed"), None).unwrap_err().contains("size limit"));
        assert!(apply_manifest(&h, "bad-word", Some("zip"), Some(64)).is_err());
        let _ = std::fs::remove_dir_all(&h);
    }
}
