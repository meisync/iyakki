//! F-SDK-9902 and F-SDK-9403: the core opens and closes an app's container. WHAT: [`Containers`] runs the steps of F-APPFS-06 in a fixed order over a [`ContainerKernel`]:
//! make the container file (the app's size limit), attach it to a loop device, for an encrypted folder format and open dm-crypt with the key it was handed, make the file system
//! (`btrfs` with zstd for a compressed folder, `ext4` otherwise, from [`Roots::container_plan`]) the first time only, and mount it on the app's root; [`Containers::close`]
//! undoes them in the reverse order and [`Containers::close_all`] is the sign-out. A step that fails undoes the steps before it and a half-made file is deleted, so the next
//! open starts clean. Removing an open container closes it first (and checks the typed name BEFORE anything closes).
//! WHY a trait: the kernel steps need a loop device, a privilege and a kernel with btrfs, so they run only on a device; the order, the undo and the rules are tested here on a
//! made-up kernel. The real kernel over `losetup`, the in-house dm-crypt path of `iyakki-enchome`, `mkfs` and `mount` is the device part of the rows (Manual needed), and the key
//! (wrapped by the sign-in secret in the vault) is handed in by the caller: this crate never sees a password or the vault.
//! Stricter choice (the plan was silent): an encrypted folder with no key is refused before anything is touched; a plain folder has no container.
//! HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`; folders stay plain.

use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// What a kernel must be able to do for a container. Every call returns a sentence on failure (never a secret).
pub trait ContainerKernel: Send + Sync {
    /// Make the container file of `size` bytes, private (mode 0600), sparse.
    fn make_file(&self, file: &Path, size: u64) -> Result<(), String>;
    /// Attach the file to a loop device; the device path.
    fn attach(&self, file: &Path) -> Result<String, String>;
    /// Write the dm-crypt header with the key (first open of an encrypted folder only).
    fn crypt_format(&self, dev: &str, key: &[u8]) -> Result<(), String>;
    /// Open dm-crypt on `dev` under `name`; the mapped device path.
    fn crypt_open(&self, dev: &str, name: &str, key: &[u8]) -> Result<String, String>;
    fn crypt_close(&self, name: &str) -> Result<(), String>;
    /// Make the file system (`ext4` or `btrfs`).
    fn mkfs(&self, dev: &str, fs: &str) -> Result<(), String>;
    fn mount(&self, dev: &str, at: &Path, fs: &str, options: &str) -> Result<(), String>;
    fn unmount(&self, at: &Path) -> Result<(), String>;
    fn detach(&self, dev: &str) -> Result<(), String>;
}

/// Why a container did not open or close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// A plain folder has no container.
    Plain,
    /// The plan refused (no root, no size limit, a limit that is too small): the sentence.
    Plan(String),
    /// An encrypted folder was asked for without its key.
    NeedsKey,
    /// A kernel step failed; the steps before it were undone.
    Step(String),
    /// Removing the file failed (the typed name, no container).
    Remove(RootError),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Plain => write!(f, "A plain folder has no container."),
            OpenError::Plan(s) | OpenError::Step(s) => write!(f, "{s}"),
            OpenError::NeedsKey => write!(f, "An encrypted folder needs its key: sign in with your password."),
            OpenError::Remove(e) => write!(f, "{e}"),
        }
    }
}

/// What is open for one app.
struct Open {
    mount_point: PathBuf,
    loop_dev: String,
    /// The dm-crypt name, when the folder is encrypted.
    mapped: Option<String>,
}

/// The containers a core has open.
pub struct Containers {
    roots: Roots,
    kernel: Box<dyn ContainerKernel>,
    open: Mutex<BTreeMap<String, Open>>,
}

impl Containers {
    pub fn new(roots: Roots, kernel: Box<dyn ContainerKernel>) -> Containers {
        Containers { roots, kernel, open: Mutex::new(BTreeMap::new()) }
    }

    pub fn is_open(&self, app: &str) -> bool {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(app)
    }

    /// The apps whose container is open, by name.
    pub fn open_apps(&self) -> Vec<String> {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect()
    }

    /// Open the container of `app` for `mode` (at the app's first open). `key` is the folder key for an encrypted mode. Opening an open container does nothing.
    pub fn open(&self, app: &str, mode: StorageMode, key: Option<&[u8]>) -> Result<(), OpenError> {
        let plan = self.roots.container_plan(app, mode).map_err(|e| OpenError::Plan(e.to_string()))?.ok_or(OpenError::Plain)?;
        if mode.encrypted() && key.is_none_or(<[u8]>::is_empty) {
            return Err(OpenError::NeedsKey);
        }
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if open.contains_key(app) {
            return Ok(());
        }
        let first = !std::fs::symlink_metadata(&plan.file).is_ok_and(|m| m.is_file());
        if first {
            mkdir_private(plan.file.parent().unwrap_or(&self.roots.base)).map_err(|e| OpenError::Step(e.to_string()))?;
            self.kernel.make_file(&plan.file, plan.size).map_err(OpenError::Step)?;
        }
        // what was done so far, so a failure undoes it in the reverse order
        let undo = |loop_dev: Option<&str>, mapped: Option<&str>| {
            if let Some(m) = mapped {
                let _ = self.kernel.crypt_close(m);
            }
            if let Some(d) = loop_dev {
                let _ = self.kernel.detach(d);
            }
            if first {
                let _ = std::fs::remove_file(&plan.file);
            }
        };
        let loop_dev = match self.kernel.attach(&plan.file) {
            Ok(d) => d,
            Err(e) => {
                undo(None, None);
                return Err(OpenError::Step(e));
            }
        };
        let mut device = loop_dev.clone();
        let mut mapped = None;
        if let Some(key) = key.filter(|_| mode.encrypted()) {
            let name = format!("iyakki-app-{app}");
            if first {
                if let Err(e) = self.kernel.crypt_format(&loop_dev, key) {
                    undo(Some(&loop_dev), None);
                    return Err(OpenError::Step(e));
                }
            }
            match self.kernel.crypt_open(&loop_dev, &name, key) {
                Ok(d) => {
                    device = d;
                    mapped = Some(name);
                }
                Err(e) => {
                    undo(Some(&loop_dev), None);
                    return Err(OpenError::Step(e));
                }
            }
        }
        if first {
            if let Err(e) = self.kernel.mkfs(&device, plan.fs) {
                undo(Some(&loop_dev), mapped.as_deref());
                return Err(OpenError::Step(e));
            }
        }
        if let Err(e) = self.kernel.mount(&device, &plan.mount_point, plan.fs, plan.mount_options) {
            undo(Some(&loop_dev), mapped.as_deref());
            return Err(OpenError::Step(e));
        }
        open.insert(app.to_string(), Open { mount_point: plan.mount_point, loop_dev, mapped });
        Ok(())
    }

    /// Close the container of `app` (nothing when it is not open): unmount, close dm-crypt, detach. A step that fails leaves the container open and says so.
    pub fn close(&self, app: &str) -> Result<(), OpenError> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let Some(o) = open.get(app) else { return Ok(()) };
        self.kernel.unmount(&o.mount_point).map_err(OpenError::Step)?;
        if let Some(m) = &o.mapped {
            self.kernel.crypt_close(m).map_err(OpenError::Step)?;
        }
        self.kernel.detach(&o.loop_dev).map_err(OpenError::Step)?;
        open.remove(app);
        Ok(())
    }

    /// Sign-out: close every open container; the first failure is returned after the others were tried.
    pub fn close_all(&self) -> Result<(), OpenError> {
        let mut first_error = None;
        for app in self.open_apps() {
            if let Err(e) = self.close(&app) {
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Remove an app's container file: the typed name is checked first (nothing closes on a wrong name), an open container is closed, then the file is deleted or kept.
    pub fn remove(&self, app: &str, how: &RemoveData) -> Result<(), OpenError> {
        if let RemoveData::Delete { typed } = how {
            if typed != app {
                return Err(OpenError::Remove(RootError::NotConfirmed));
            }
        }
        self.close(app)?;
        self.roots.remove_container(app, how).map_err(OpenError::Remove)
    }
}
