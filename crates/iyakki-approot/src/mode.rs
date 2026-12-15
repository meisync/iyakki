//! F-APPFS-06: the storage mode of an app's folder, the part that needs no kernel. WHAT: [`StorageMode`] is what an app's manifest asks for (`plain`, `encrypted`, `compressed`
//! or `encrypted+compressed`); [`Roots::container_plan`] says where the container file lives (`<home>/.data/.containers/<appid>.img`), how big it is (THE APP'S OWN SIZE
//! LIMIT: a container needs one, F-APPFS-03), which file system goes in it (`btrfs` with zstd compression for a compressed folder, `ext4` otherwise) and where it is mounted
//! (the app's root); [`Roots::remove_container`] deletes the file (the app id typed) or moves it to the retention list. WHY: the plan and the removal rules can be decided and
//! tested without a loop device; the steps that need the kernel and a privilege (format, the in-house dm-crypt path of `iyakki-enchome` with a key wrapped by the sign-in secret in
//! the vault, mount at the first open, unmount at sign-out) are the new row F-SDK-9403. Stricter choice (the plan was silent): a size under 16 MB is refused.
//! HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`; folders are plain as before.

use super::*;

/// What an app asks for in its manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    Plain,
    Encrypted,
    Compressed,
    EncryptedCompressed,
}

/// The smallest container: a file system needs room for its own bookkeeping.
pub const MIN_CONTAINER: u64 = 16 << 20;
const CONTAINERS: &str = ".containers";
const RETAINED_DIR: &str = ".retained";

impl StorageMode {
    /// The manifest's word for the mode (case and spaces around it do not matter; `both` is `encrypted+compressed`).
    pub fn parse(s: &str) -> Result<StorageMode, RootError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "plain" => Ok(StorageMode::Plain),
            "encrypted" => Ok(StorageMode::Encrypted),
            "compressed" => Ok(StorageMode::Compressed),
            "encrypted+compressed" | "both" => Ok(StorageMode::EncryptedCompressed),
            _ => Err(RootError::Io("the storage mode is plain, encrypted, compressed or encrypted+compressed".into())),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            StorageMode::Plain => "plain",
            StorageMode::Encrypted => "encrypted",
            StorageMode::Compressed => "compressed",
            StorageMode::EncryptedCompressed => "encrypted+compressed",
        }
    }

    pub fn encrypted(self) -> bool {
        matches!(self, StorageMode::Encrypted | StorageMode::EncryptedCompressed)
    }

    pub fn compressed(self) -> bool {
        matches!(self, StorageMode::Compressed | StorageMode::EncryptedCompressed)
    }
}

/// What a container needs; the kernel steps read it (F-SDK-9403).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerPlan {
    /// The container file.
    pub file: PathBuf,
    /// Its size in bytes (the app's size limit).
    pub size: u64,
    pub mode: StorageMode,
    /// Where it is mounted: the app's root.
    pub mount_point: PathBuf,
    /// `btrfs` for a compressed folder (the kernel needs btrfs added), `ext4` otherwise.
    pub fs: &'static str,
    pub mount_options: &'static str,
}

impl Roots {
    fn container_file(&self, app: &str) -> PathBuf {
        self.base.join(CONTAINERS).join(format!("{app}.img"))
    }

    /// The plan of an app's container, or `None` for a plain folder. Refused: a bad app id, an app with no root yet, no size limit set, a limit under [`MIN_CONTAINER`].
    pub fn container_plan(&self, app: &str, mode: StorageMode) -> Result<Option<ContainerPlan>, RootError> {
        let root = self.root_of(app)?;
        if mode == StorageMode::Plain {
            return Ok(None);
        }
        let size = self.quota(app).and_then(|q| q.total).ok_or_else(|| RootError::OverQuota("A container needs the app's size limit: set one first.".into()))?;
        if size < MIN_CONTAINER {
            return Err(RootError::OverQuota(format!("A container needs a size limit of at least {} MB.", MIN_CONTAINER >> 20)));
        }
        let (fs, mount_options) = if mode.compressed() { ("btrfs", "noatime,compress=zstd") } else { ("ext4", "noatime") };
        Ok(Some(ContainerPlan { file: self.container_file(app), size, mode, mount_point: root.dir().to_path_buf(), fs, mount_options }))
    }

    /// F-SDK-9987: apply what the app's manifest says about storage: a limit (MB, 0 for none given) becomes the app's size limit, and the word gives the plan of the container (`None` for
    /// a plain folder or no word). A bad word, a limit under [`MIN_CONTAINER`] for a container, a bad id or an app with no root is refused in words, and then nothing is set.
    pub fn apply_manifest_storage(&self, app: &str, word: &str, limit_mb: u32) -> Result<Option<ContainerPlan>, RootError> {
        let mode = if word.trim().is_empty() { StorageMode::Plain } else { StorageMode::parse(word)? };
        self.root_of(app)?;
        let old = self.quota(app);
        let total = if limit_mb == 0 { old.as_ref().and_then(|q| q.total) } else { Some(u64::from(limit_mb) << 20) };
        if mode != StorageMode::Plain && total.is_none_or(|t| t < MIN_CONTAINER) {
            return Err(RootError::OverQuota(format!("A container needs a size limit of at least {} MB.", MIN_CONTAINER >> 20)));
        }
        if limit_mb != 0 {
            self.set_quota(app, &Quota { total, folders: old.map(|q| q.folders).unwrap_or_default() })?;
        }
        self.container_plan(app, mode)
    }

    /// Remove an app's container file: delete it (the app id typed) or keep it in the retention list (`.retained/<appid>.img`, replacing an older kept one). Nothing else is touched.
    pub fn remove_container(&self, app: &str, how: &RemoveData) -> Result<(), RootError> {
        if !id_ok(app) {
            return Err(RootError::BadId);
        }
        let file = self.container_file(app);
        if !std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            return Err(RootError::NoRoot);
        }
        match how {
            RemoveData::Keep => {
                mkdir_private(&self.base.join(RETAINED_DIR))?;
                std::fs::rename(&file, self.base.join(RETAINED_DIR).join(format!("{app}.img"))).map_err(io)
            }
            RemoveData::Delete { typed } => {
                if typed != app {
                    return Err(RootError::NotConfirmed);
                }
                std::fs::remove_file(&file).map_err(io)
            }
        }
    }
}
