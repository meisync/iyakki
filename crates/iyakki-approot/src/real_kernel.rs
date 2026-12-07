//! F-SDK-9902 / F-SDK-9403: the real `ContainerKernel`, built from commands. WHAT: it makes the container file, attaches it with `losetup`,
//! formats it with `mkfs.ext4` or `mkfs.btrfs`, mounts it with `mount -t <fs> -o <options>` and undoes each in the reverse order. WHY over a
//! [`Runner`]: the exact command lines are the part a test can check without a device; the dm-crypt step goes through a [`CryptBackend`] (the
//! agent gives one over the in-house `iyakki_storage::dm`, never `cryptsetup`) so this crate stays std only. HOW to remove: delete this file,
//! `tests_real.rs` and their two lines in `lib.rs`.
//!
//! Stricter choices: the key never appears in a command line or a sentence (it only goes to the backend); a device name that is not
//! `/dev/loopN` or `/dev/mapper/<name>` is refused before a command runs; the container file is made with mode 0600 and never over an
//! existing file. Note: `mkfs.btrfs` is not in the image (no btrfs-progs): on the image the runner is given the template route of
//! `iyakki-buildvol`; this kernel names the command it needs.

use crate::container::ContainerKernel;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

/// Runs one program and returns what it printed (trimmed), or a sentence. No shell: the arguments are separate.
pub trait Runner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String>;
}

/// The dm-crypt step (raw mapping with a 32 or 64 byte key, no header: the in-house path has none).
pub trait CryptBackend: Send + Sync {
    /// Map `dev` (`sectors` of 512 bytes) as `name`; the mapped device path.
    fn open(&self, dev: &str, name: &str, key: &[u8], sectors: u64) -> Result<String, String>;
    fn close(&self, name: &str) -> Result<(), String>;
}

/// The real kernel steps over a runner and a dm-crypt backend.
pub struct CommandKernel<R: Runner, C: CryptBackend> {
    runner: R,
    crypt: C,
    /// The size of each attached file in bytes, by loop device, for the dm-crypt length.
    sizes: Mutex<BTreeMap<String, u64>>,
}

impl<R: Runner, C: CryptBackend> CommandKernel<R, C> {
    pub fn new(runner: R, crypt: C) -> Self {
        CommandKernel { runner, crypt, sizes: Mutex::new(BTreeMap::new()) }
    }
}

/// A device path this kernel may pass to a command.
fn device_ok(dev: &str) -> bool {
    let tail = dev.strip_prefix("/dev/loop").or_else(|| dev.strip_prefix("/dev/mapper/"));
    tail.is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

impl<R: Runner, C: CryptBackend> ContainerKernel for CommandKernel<R, C> {
    fn make_file(&self, file: &Path, size: u64) -> Result<(), String> {
        use std::os::unix::fs::OpenOptionsExt;
        let f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(file).map_err(|e| format!("the container file could not be made: {e}"))?;
        f.set_len(size).map_err(|e| format!("the container file could not get its size: {e}"))
    }
    fn attach(&self, file: &Path) -> Result<String, String> {
        let size = std::fs::metadata(file).map_err(|e| format!("the container file could not be read: {e}"))?.len();
        let path = file.to_str().ok_or("the container file name is not text")?;
        let dev = self.runner.run("losetup", &["--find", "--show", path]).map_err(|e| format!("the container could not be attached: {e}"))?;
        if !device_ok(&dev) {
            return Err("the container could not be attached: the loop device is not a plain name".into());
        }
        self.sizes.lock().unwrap_or_else(|e| e.into_inner()).insert(dev.clone(), size);
        Ok(dev)
    }
    fn crypt_format(&self, _dev: &str, key: &[u8]) -> Result<(), String> {
        // The in-house mapping has no header to write: only the key is checked, so a wrong key length fails at the first step and not at the mount.
        if key.len() == 32 || key.len() == 64 {
            Ok(())
        } else {
            Err("the folder key must be 32 or 64 bytes".into())
        }
    }
    fn crypt_open(&self, dev: &str, name: &str, key: &[u8]) -> Result<String, String> {
        let bytes = self.sizes.lock().unwrap_or_else(|e| e.into_inner()).get(dev).copied().ok_or("the device was not attached by this kernel")?;
        self.crypt.open(dev, name, key, bytes / 512)
    }
    fn crypt_close(&self, name: &str) -> Result<(), String> {
        self.crypt.close(name)
    }
    fn mkfs(&self, dev: &str, fs: &str) -> Result<(), String> {
        if !device_ok(dev) {
            return Err("the device is not a plain name".into());
        }
        let r = match fs {
            "ext4" => self.runner.run("mkfs.ext4", &["-q", "-F", dev]),
            "btrfs" => self.runner.run("mkfs.btrfs", &["-q", "-f", dev]),
            other => return Err(format!("the file system `{other}` is not one of ext4 or btrfs")),
        };
        r.map(|_| ()).map_err(|e| format!("the file system could not be made: {e}"))
    }
    fn mount(&self, dev: &str, at: &Path, fs: &str, options: &str) -> Result<(), String> {
        if !device_ok(dev) {
            return Err("the device is not a plain name".into());
        }
        let at = at.to_str().ok_or("the mount point is not text")?;
        let mut args = vec!["-t", fs];
        if !options.is_empty() {
            args.extend(["-o", options]);
        }
        args.extend([dev, at]);
        self.runner.run("mount", &args).map(|_| ()).map_err(|e| format!("the folder could not be mounted: {e}"))
    }
    fn unmount(&self, at: &Path) -> Result<(), String> {
        let at = at.to_str().ok_or("the mount point is not text")?;
        self.runner.run("umount", &[at]).map(|_| ()).map_err(|e| format!("the folder could not be unmounted: {e}"))
    }
    fn detach(&self, dev: &str) -> Result<(), String> {
        if !device_ok(dev) {
            return Err("the device is not a plain name".into());
        }
        self.runner.run("losetup", &["-d", dev]).map_err(|e| format!("the container could not be detached: {e}"))?;
        self.sizes.lock().unwrap_or_else(|e| e.into_inner()).remove(dev);
        Ok(())
    }
}
