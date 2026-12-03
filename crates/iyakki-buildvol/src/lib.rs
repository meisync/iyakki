//! The compressed build volume (F-SDK-7413, plan in docs/development/COMPRESSED-BUILD-VOLUME-PLAN.md): the part that makes no system call.
//!
//! A sparse image file under the data folder, formatted BTRFS (an empty template made at image-build time; no `btrfs-progs` in the image), attached
//! to a loop device and mounted with `compress=zstd:3`. The dev cluster's storage points at a folder of it, so a build's `target` folder takes 3 to 5
//! times less space and can never fill the disk that holds the person's data.
//!
//! This crate holds the [`Host`] trait (what the machine does), the checks, [`make`], [`status`], the local-path setting of the dev cluster
//! ([`point_cluster`]) and the handle ([`BuildVolume`]) that the core installs and that the chat tools and the UI socket call. The machine's own
//! `Host` (`Real`, the loop device, the mount, the BTRFS ioctl, `modprobe`, `k3s kubectl`) is in `iyakki-core` (`buildvol.rs`, listed in BOUNDARY.md),
//! because the agent and the UI socket may not reach the core crate and this crate must hold no system call.
//!
//! Rules (the caller names only the size in GiB; every path is fixed here):
//! * The size is at least [`MIN_BYTES`], at most [`MAX_BYTES`], and leaves [`FLOOR_FREE`] free on the data volume even if nothing compressed (a worst
//!   case guard: the image is sparse, but it must never be able to take the last room).
//! * Nothing that exists is overwritten: a volume that is mounted, or an image file already there, is refused by `make` in words; a volume is made larger
//!   only by [`grow`] (administrators, same bounds and room guard, larger only, nothing of the person's is undone on a failure).
//! * At every start the core mounts an existing image again ([`remount`], off the boot path, never fatal: the `nofail` rule).
//! * Every step is behind [`Host`] (tested with a fake); ANY failure undoes what this call did and says why. The person's data is never touched.
//! * The cluster step comes after the volume is made. When it fails, the volume stays and the words say what was done and what was not.
//! * Needs the BTRFS module (`btrfs.ko`, shipped in the kernel layer): a machine without it is told so.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Where the pieces are. Fixed: no path comes from a caller.
pub const IMAGE: &str = "/var/lib/iyakki/buildvol.img";
pub const MOUNT: &str = "/var/lib/iyakki/buildvol";
pub const TEMPLATE: &str = "/usr/share/iyakki/buildvol-template.img";
/// The folder inside the volume the dev cluster's local-path storage uses.
pub const STORAGE_DIR: &str = "storage";
pub const MOUNT_OPTIONS: &str = "compress=zstd:3,noatime";

/// The local-path provisioner of the dev cluster: the ConfigMap with its `nodePathMap` and the Deployment that reads it.
pub const PROVISIONER_NS: &str = "kube-system";
pub const PROVISIONER_CONFIG: &str = "local-path-config";
pub const PROVISIONER_DEPLOY: &str = "local-path-provisioner";

const GIB: u64 = 1 << 30;
pub const MIN_BYTES: u64 = 4 * GIB;
pub const MAX_BYTES: u64 = 1024 * GIB;
/// What must stay free on the data volume after the image has its full size.
pub const FLOOR_FREE: u64 = 20 * GIB;

/// What the machine does for the volume (a fake in tests).
pub trait Host {
    fn exists(&self, p: &Path) -> bool;
    /// Free bytes of the volume that holds `p` (or its nearest folder that exists).
    fn free_bytes(&self, p: &Path) -> Result<u64, String>;
    fn is_mounted(&self, target: &Path) -> bool;
    /// Load the file-system module (`btrfs`); the error says why it could not be loaded.
    fn load_module(&self, name: &str) -> Result<(), String>;
    /// Copy the template to `to`, then give the copy exactly `len` bytes (sparse).
    fn make_image(&self, template: &Path, to: &Path, len: u64) -> Result<(), String>;
    fn rename(&self, from: &Path, to: &Path) -> Result<(), String>;
    fn remove_file(&self, p: &Path);
    fn loop_attach(&self, file: &Path) -> Result<String, String>;
    fn loop_detach(&self, dev: &str);
    fn mount(&self, dev: &str, target: &Path, fstype: &str, options: &str) -> Result<(), String>;
    fn unmount(&self, target: &Path);
    /// Grow the mounted file system to the whole device.
    fn resize_max(&self, mount: &Path) -> Result<(), String>;
    fn make_dir(&self, p: &Path) -> Result<(), String>;
    /// The data volume is mounted from a disk (not memory): only then is an image on it worth mounting again.
    fn data_volume_up(&self) -> bool;
    /// The apparent size of the image file.
    fn image_len(&self, image: &Path) -> Result<u64, String>;
    /// Give the (sparse) image file exactly `len` bytes: larger takes no room until data is written; also used to put the old size back.
    fn set_image_len(&self, image: &Path, len: u64) -> Result<(), String>;
    /// Tell the loop device under the volume mounted at `mount` that its file has a new size (`LOOP_SET_CAPACITY`).
    fn loop_resize(&self, mount: &Path) -> Result<(), String>;
    /// (size, used) of the mounted file system and the bytes the image really takes on the data volume.
    fn usage(&self, mount: &Path, image: &Path) -> Option<(u64, u64, u64)>;
    /// Run `kubectl` against the dev cluster with exactly these arguments (no shell); the answer is its output, the error is a sentence.
    fn kubectl(&self, args: &[&str]) -> Result<String, String>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Made {
    pub image: String,
    pub mount: String,
    pub storage: String,
    pub size: u64,
}

#[derive(Debug, PartialEq, Eq, Default)]
pub struct Status {
    pub mounted: bool,
    pub image_exists: bool,
    pub size: u64,
    pub used: u64,
    /// Bytes the image takes on the data volume (after compression).
    pub on_disk: u64,
}

impl Status {
    /// How many times smaller the data is on disk than as the file system sees it (1.0 when nothing is stored yet).
    pub fn ratio(&self) -> f64 {
        if self.on_disk == 0 || self.used == 0 { 1.0 } else { self.used as f64 / self.on_disk as f64 }
    }
}

/// The size the person may ask for on a data volume with `free` bytes free: `Err` says why not.
pub fn check_size(size: u64, free: u64) -> Result<(), String> {
    if size < MIN_BYTES {
        return Err(format!("the build volume is at least {} GB", MIN_BYTES / GIB));
    }
    if size > MAX_BYTES {
        return Err(format!("the build volume is at most {} GB", MAX_BYTES / GIB));
    }
    if free < FLOOR_FREE || size > free - FLOOR_FREE {
        let room = free.saturating_sub(FLOOR_FREE) / GIB;
        return Err(format!("this computer has room for a build volume of {room} GB at most: {} GB must stay free for your own data", FLOOR_FREE / GIB));
    }
    Ok(())
}

/// A sensible size when the person names none: a third of the room above the floor, between the least and 200 GB.
pub fn default_size(free: u64) -> u64 {
    (free.saturating_sub(FLOOR_FREE) / 3).clamp(MIN_BYTES, 200 * GIB)
}

/// The size in bytes of a count of GiB (a count too large for a size is the largest number, so the bounds refuse it).
pub fn gib_to_bytes(gib: u64) -> u64 {
    gib.checked_mul(GIB).unwrap_or(u64::MAX)
}

pub fn status(host: &dyn Host) -> Status {
    let (image, mount) = (Path::new(IMAGE), Path::new(MOUNT));
    let mounted = host.is_mounted(mount);
    let (size, used, on_disk) = if mounted { host.usage(mount, image).unwrap_or((0, 0, 0)) } else { (0, 0, 0) };
    Status { mounted, image_exists: host.exists(image), size, used, on_disk }
}

/// The status in words (what `build_volume_status` shows).
pub fn describe(host: &dyn Host) -> String {
    let s = status(host);
    let gb = |b: u64| format!("{:.1} GB", b as f64 / GIB as f64);
    if s.mounted {
        return format!(
            "The build volume is mounted at {MOUNT} (compress=zstd:3): {} in size, {} used, taking {} on the data volume ({:.1} times smaller). The dev cluster's storage is meant to point at {MOUNT}/{STORAGE_DIR}.",
            gb(s.size),
            gb(s.used),
            gb(s.on_disk),
            s.ratio()
        );
    }
    if s.image_exists {
        return "A build volume image is there but it is not mounted; it is kept and nothing was changed. The core mounts it again at every start (compress=zstd:3) once the data volume is up.".into();
    }
    match host.free_bytes(Path::new(IMAGE)) {
        Ok(free) => {
            let room = free.saturating_sub(FLOOR_FREE) / GIB;
            let template = if host.exists(Path::new(TEMPLATE)) { "" } else { " This image has no build volume template, so one cannot be made here." };
            format!("There is no build volume yet. This computer has room for one of {room} GB at most ({} to {} GB are allowed).{template}", MIN_BYTES / GIB, MAX_BYTES / GIB)
        }
        Err(e) => format!("There is no build volume yet, and the free room could not be read: {e}"),
    }
}

/// Make, attach and mount the volume. Never leaves a half-done state.
pub fn make(host: &dyn Host, size: u64) -> Result<Made, String> {
    let (image, mount, template) = (Path::new(IMAGE), Path::new(MOUNT), Path::new(TEMPLATE));
    if host.is_mounted(mount) {
        return Err("the build volume is already mounted".into());
    }
    if host.exists(image) {
        return Err("a build volume image is already there: it is kept (to make it larger use build_volume_grow)".into());
    }
    if !host.exists(template) {
        return Err("this image has no build volume template (it ships with the kernel layer)".into());
    }
    check_size(size, host.free_bytes(image)?)?;
    host.load_module("btrfs").map_err(|e| format!("the file system module for the build volume could not be loaded: {e}"))?;
    let part = PathBuf::from(format!("{IMAGE}.part"));
    host.remove_file(&part);
    host.make_image(template, &part, size).map_err(|e| format!("the image could not be made: {e}"))?;
    if let Err(e) = host.rename(&part, image) {
        host.remove_file(&part);
        return Err(format!("the image could not be put in place: {e}"));
    }
    let undo_image = |host: &dyn Host| host.remove_file(image);
    let dev = match host.loop_attach(image) {
        Ok(d) => d,
        Err(e) => {
            undo_image(host);
            return Err(format!("the image could not be attached: {e}"));
        }
    };
    if let Err(e) = host.make_dir(mount).and_then(|_| host.mount(&dev, mount, "btrfs", MOUNT_OPTIONS)) {
        host.loop_detach(&dev);
        undo_image(host);
        return Err(format!("the volume could not be mounted: {e}"));
    }
    let storage = mount.join(STORAGE_DIR);
    if let Err(e) = host.resize_max(mount).and_then(|_| host.make_dir(&storage)) {
        host.unmount(mount);
        host.loop_detach(&dev);
        undo_image(host);
        return Err(format!("the volume could not be prepared: {e}"));
    }
    Ok(Made { image: IMAGE.into(), mount: MOUNT.into(), storage: storage.display().to_string(), size })
}

// ------------------------------------------------------------------------------------------------------------ mounting again at start

/// What the start-up remount did, in words for the log. None of these ever stops the boot.
#[derive(Debug, PartialEq, Eq)]
pub enum Remount {
    /// Nothing to do, and why (no image, the data volume is not on a disk, already mounted).
    NotNeeded(&'static str),
    /// The image is mounted again; the text says what was done.
    Mounted(String),
    /// It could not be mounted: the image is kept as it was; the text says why.
    Failed(String),
}

impl Remount {
    pub fn words(&self) -> String {
        match self {
            Remount::NotNeeded(why) => format!("build volume: nothing to mount again ({why})"),
            Remount::Mounted(t) => format!("build volume: {t}"),
            Remount::Failed(t) => format!("build volume: NOT mounted again, boot goes on: {t}"),
        }
    }
}

/// Mount an existing image again with the options it was made with. The dev cluster's setting is not touched (it points there already); only the
/// folder `<mount>/storage` is made sure to exist. Every failure undoes what this call attached and leaves the image alone.
pub fn remount(host: &dyn Host) -> Remount {
    let (image, mount) = (Path::new(IMAGE), Path::new(MOUNT));
    if !host.exists(image) {
        return Remount::NotNeeded("no build volume image");
    }
    if !host.data_volume_up() {
        return Remount::NotNeeded("the data volume is not mounted from a disk");
    }
    if host.is_mounted(mount) {
        return Remount::NotNeeded("already mounted");
    }
    if let Err(e) = host.load_module("btrfs") {
        return Remount::Failed(format!("the file system module could not be loaded: {e}"));
    }
    let dev = match host.loop_attach(image) {
        Ok(d) => d,
        Err(e) => return Remount::Failed(format!("the image could not be attached: {e}")),
    };
    if let Err(e) = host.make_dir(mount).and_then(|_| host.mount(&dev, mount, "btrfs", MOUNT_OPTIONS)) {
        host.loop_detach(&dev);
        return Remount::Failed(format!("the image could not be mounted: {e}"));
    }
    let storage = mount.join(STORAGE_DIR);
    // a grow that stopped before the file system was resized is finished here; a failure is only a note
    let resized = match host.resize_max(mount) {
        Ok(()) => String::new(),
        Err(e) => format!(" (the file system could not be grown to its device: {e})"),
    };
    match host.make_dir(&storage) {
        Ok(()) => Remount::Mounted(format!("mounted again at {MOUNT} (compress=zstd:3); the dev cluster's setting was not touched{resized}")),
        Err(e) => Remount::Mounted(format!("mounted again at {MOUNT}, but its storage folder could not be made: {e}{resized}")),
    }
}

// ------------------------------------------------------------------------------------------------------------ growing

/// Make an existing, mounted volume larger: extend the sparse image, tell the loop device, grow the BTRFS file system. Larger only; the same bounds and
/// room guard as [`make`] (the room counts what the image takes already). A failure undoes nothing the person had; the words say what was done.
pub fn grow(host: &dyn Host, new_size: u64) -> Result<String, String> {
    let (image, mount) = (Path::new(IMAGE), Path::new(MOUNT));
    if !host.exists(image) {
        return Err("there is no build volume to make larger: make it first; nothing was changed".into());
    }
    if !host.is_mounted(mount) {
        return Err("the build volume is not mounted, so it is not made larger now (the core mounts it again at start); nothing was changed".into());
    }
    let cur = host.image_len(image).map_err(|e| format!("the size of the build volume could not be read: {e}; nothing was changed"))?;
    // what the image takes on the disk already counts as room: the worst case is that the whole new size is written
    let on_disk = host.usage(mount, image).map(|u| u.2).unwrap_or(0);
    let free = host.free_bytes(image)?;
    check_size(new_size, free.saturating_add(on_disk)).map_err(|e| format!("{e}; nothing was changed"))?;
    if new_size <= cur {
        return Err(format!("the build volume is {} GB now; growing asks for a larger size, {} GB is not larger (it is never made smaller); nothing was changed", cur / GIB, new_size / GIB));
    }
    host.set_image_len(image, new_size).map_err(|e| format!("the image file could not be made larger: {e}. NOT done: nothing was changed"))?;
    if let Err(e) = host.loop_resize(mount) {
        let back = match host.set_image_len(image, cur) {
            Ok(()) => "The image file was put back to its old size.".to_string(),
            Err(b) => format!("The image file could not be put back to its old size ({b}); it stays larger, which does no harm."),
        };
        return Err(format!("the loop device did not take the new size: {e}. NOT done: the volume was not made larger. {back} Your data was not touched"));
    }
    if let Err(e) = host.resize_max(mount) {
        return Err(format!(
            "the image file and the loop device are now {} GB, but the file system could not be grown to it: {e}. The volume keeps working at its old size, your data was not touched, and the file system is grown to the device the next time the volume is mounted (at the next start)",
            new_size / GIB
        ));
    }
    Ok(format!("Made the build volume larger: from {} GB to {} GB (the image file was extended, the loop device and the BTRFS file system were grown to it). Your data was not touched and the dev cluster's storage setting was not changed.", cur / GIB, new_size / GIB))
}

// ------------------------------------------------------------------------------------------------------------ the dev cluster's storage

/// The merge patch that points every `nodePathMap` entry of the provisioner's `config.json` at `storage`, from the ConfigMap as `kubectl get -o json`
/// printed it. `Ok(None)` when it points there already (nothing to change). Other keys of the configuration are kept as they are.
pub fn point_config(configmap_json: &str, storage: &str) -> Result<Option<String>, String> {
    use serde_json::{json, Value};
    let cm: Value = serde_json::from_str(configmap_json).map_err(|e| format!("the provisioner's ConfigMap could not be read: {e}"))?;
    let text = cm.pointer("/data/config.json").and_then(Value::as_str).ok_or("the provisioner's ConfigMap has no config.json")?;
    let mut conf: Value = serde_json::from_str(text).map_err(|e| format!("the provisioner's config.json could not be read: {e}"))?;
    let obj = conf.as_object_mut().ok_or("the provisioner's config.json is not an object")?;
    let want = json!([storage]);
    let map = obj.entry("nodePathMap").or_insert_with(|| json!([]));
    let list = map.as_array_mut().ok_or("the provisioner's nodePathMap is not a list")?;
    if list.is_empty() {
        list.push(json!({"node": "DEFAULT_PATH_FOR_NON_LISTED_NODES", "paths": []}));
    }
    let mut changed = false;
    for entry in list.iter_mut() {
        let e = entry.as_object_mut().ok_or("an entry of the provisioner's nodePathMap is not an object")?;
        if e.get("paths") != Some(&want) {
            e.insert("paths".into(), want.clone());
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    let body = serde_json::to_string_pretty(&conf).map_err(|e| e.to_string())?;
    Ok(Some(json!({"data": {"config.json": body}}).to_string()))
}

/// Point the dev cluster's local-path provisioner at `storage` and restart it, so NEW claims land on the volume (claims that exist do not move).
/// The answer says in words what was done; the error says what was not.
pub fn point_cluster(host: &dyn Host, storage: &str) -> Result<String, String> {
    let cm = host.kubectl(&["-n", PROVISIONER_NS, "get", "configmap", PROVISIONER_CONFIG, "-o", "json"]).map_err(|e| format!("the dev cluster's storage setting could not be read: {e}"))?;
    let Some(patch) = point_config(&cm, storage)? else {
        return Ok(format!("The dev cluster's storage already points at {storage}; the provisioner was not touched."));
    };
    host.kubectl(&["-n", PROVISIONER_NS, "patch", "configmap", PROVISIONER_CONFIG, "--type", "merge", "-p", &patch]).map_err(|e| format!("the dev cluster's storage setting could not be changed: {e}"))?;
    let deploy = format!("deployment/{PROVISIONER_DEPLOY}");
    host.kubectl(&["-n", PROVISIONER_NS, "rollout", "restart", &deploy]).map_err(|e| format!("the storage setting was changed to {storage}, but the provisioner could not be restarted ({e}): it reads the new setting when it next starts"))?;
    Ok(format!("The dev cluster's local-path storage now points at {storage} and the provisioner was restarted: new claims are made on the compressed volume (claims that exist stay where they are)."))
}

/// What a call to make the volume does: the volume (made, or kept when it is mounted already), then the dev cluster's storage. `Err` only when the
/// volume could not be made; when the volume is there and the cluster step failed, the text says so (`Ok`) and the volume stays.
pub fn make_and_point(host: &dyn Host, size: Option<u64>) -> Result<String, String> {
    let mount = Path::new(MOUNT);
    let (head, storage) = if host.is_mounted(mount) {
        let storage = mount.join(STORAGE_DIR);
        host.make_dir(&storage).map_err(|e| format!("the build volume is mounted, but its storage folder could not be made: {e}"))?;
        ("The build volume was already mounted: nothing was made.".to_string(), storage.display().to_string())
    } else {
        let size = match size {
            Some(s) => s,
            None => default_size(host.free_bytes(Path::new(IMAGE))?),
        };
        let m = make(host, size)?;
        (format!("Made the build volume: {} GB at {}, mounted with compress=zstd:3.", m.size / GIB, m.mount), m.storage)
    };
    Ok(match point_cluster(host, &storage) {
        Ok(done) => format!("{head} {done}"),
        Err(why) => format!("{head} NOT done: {why}. Nothing was undone: the volume is there; ask again to repeat the cluster step."),
    })
}

// ------------------------------------------------------------------------------------------------------------ the handle of the core

/// What the chat tools and the UI socket call. The core installs the machine's own ([`Volume`] over its `Real` host); a machine without one says so.
pub trait BuildVolume: Send + Sync {
    /// The state in words (free to read).
    fn status_text(&self) -> String;
    /// Make the volume (size in GiB, or the default when none) and point the dev cluster at it; the words say what was done and what was not.
    fn make_text(&self, gib: Option<u64>) -> Result<String, String>;
    /// Make the existing volume larger (the new size in GiB); the words say what was done and what was not.
    fn grow_text(&self, gib: u64) -> Result<String, String>;
}

/// A [`BuildVolume`] over a [`Host`].
pub struct Volume<H>(pub H);

impl<H: Host + Send + Sync> BuildVolume for Volume<H> {
    fn status_text(&self) -> String {
        describe(&self.0)
    }
    fn make_text(&self, gib: Option<u64>) -> Result<String, String> {
        make_and_point(&self.0, gib.map(gib_to_bytes))
    }
    fn grow_text(&self, gib: u64) -> Result<String, String> {
        grow(&self.0, gib_to_bytes(gib))
    }
}

/// What a machine without a build volume answers.
pub struct Unavailable(pub String);

impl BuildVolume for Unavailable {
    fn status_text(&self) -> String {
        self.0.clone()
    }
    fn make_text(&self, _: Option<u64>) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn grow_text(&self, _: u64) -> Result<String, String> {
        Err(self.0.clone())
    }
}

pub const NOT_ON_THIS_SYSTEM: &str = "this system has no build volume (it is made by the IYAKKI core on Linux)";

static INSTALLED: Mutex<Option<Arc<dyn BuildVolume>>> = Mutex::new(None);

/// The core calls this once at start with the machine's own handle.
pub fn install(v: Arc<dyn BuildVolume>) {
    *INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
}

/// The installed handle, or one that says in words there is none.
pub fn installed() -> Arc<dyn BuildVolume> {
    INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| Arc::new(Unavailable(NOT_ON_THIS_SYSTEM.into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        free: u64,
        has_template: bool,
        has_image: bool,
        mounted: bool,
        fail: Option<&'static str>,
        data_up: bool,
        back_fails: bool,
        /// The apparent size of the image file now (the fake keeps it in a cell so a grow and an undo can be seen).
        len: Mutex<u64>,
        /// What `kubectl get configmap` answers.
        config: String,
        log: Mutex<Vec<String>>,
    }

    const CONFIG: &str = r##"{"data":{"config.json":"{\n \"nodePathMap\":[{\"node\":\"DEFAULT_PATH_FOR_NON_LISTED_NODES\",\"paths\":[\"/var/lib/rancher/k3s/storage\"]}]\n}","setup":"#!/bin/sh"}}"##;

    fn fake() -> Fake {
        Fake { free: 100 * GIB, has_template: true, has_image: false, mounted: false, fail: None, data_up: true, back_fails: false, len: Mutex::new(40 * GIB), config: CONFIG.into(), log: Mutex::new(vec![]) }
    }

    impl Fake {
        fn step(&self, what: &'static str) -> Result<(), String> {
            self.log.lock().unwrap().push(what.to_string());
            if self.fail == Some(what) { Err("refused".into()) } else { Ok(()) }
        }
        fn said(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl Host for Fake {
        fn exists(&self, p: &Path) -> bool {
            (p == Path::new(TEMPLATE) && self.has_template) || (p == Path::new(IMAGE) && self.has_image)
        }
        fn free_bytes(&self, _: &Path) -> Result<u64, String> {
            Ok(self.free)
        }
        fn is_mounted(&self, _: &Path) -> bool {
            self.mounted
        }
        fn load_module(&self, _: &str) -> Result<(), String> {
            self.step("module")
        }
        fn make_image(&self, _: &Path, _: &Path, _: u64) -> Result<(), String> {
            self.step("make")
        }
        fn rename(&self, _: &Path, _: &Path) -> Result<(), String> {
            self.step("rename")
        }
        fn remove_file(&self, p: &Path) {
            self.log.lock().unwrap().push(format!("remove {}", p.display()));
        }
        fn loop_attach(&self, _: &Path) -> Result<String, String> {
            self.step("attach").map(|_| "/dev/loop7".into())
        }
        fn loop_detach(&self, d: &str) {
            self.log.lock().unwrap().push(format!("detach {d}"));
        }
        fn mount(&self, _: &str, _: &Path, fstype: &str, options: &str) -> Result<(), String> {
            assert_eq!((fstype, options), ("btrfs", MOUNT_OPTIONS));
            self.step("mount")
        }
        fn unmount(&self, _: &Path) {
            self.log.lock().unwrap().push("unmount".into());
        }
        fn resize_max(&self, _: &Path) -> Result<(), String> {
            self.step("resize")
        }
        fn make_dir(&self, _: &Path) -> Result<(), String> {
            self.log.lock().unwrap().push("dir".into());
            Ok(())
        }
        fn data_volume_up(&self) -> bool {
            self.data_up
        }
        fn image_len(&self, _: &Path) -> Result<u64, String> {
            Ok(*self.len.lock().unwrap())
        }
        fn set_image_len(&self, _: &Path, len: u64) -> Result<(), String> {
            let grows = len > *self.len.lock().unwrap();
            self.log.lock().unwrap().push(format!("set-len {}", len / GIB));
            if grows && self.fail == Some("extend") {
                return Err("no room".into());
            }
            if !grows && self.back_fails {
                return Err("busy".into());
            }
            *self.len.lock().unwrap() = len;
            Ok(())
        }
        fn loop_resize(&self, _: &Path) -> Result<(), String> {
            self.step("loop-resize")
        }
        fn usage(&self, _: &Path, _: &Path) -> Option<(u64, u64, u64)> {
            Some((50 * GIB, 30 * GIB, 8 * GIB))
        }
        fn kubectl(&self, args: &[&str]) -> Result<String, String> {
            let (what, out): (&'static str, String) = match args.get(2).copied() {
                Some("get") => ("kube-get", self.config.clone()),
                Some("patch") => ("kube-patch", String::new()),
                Some("rollout") => ("kube-restart", String::new()),
                other => panic!("an unexpected kubectl call {other:?}"),
            };
            assert_eq!(&args[..2], ["-n", PROVISIONER_NS], "always the provisioner's namespace");
            if what == "kube-patch" {
                self.log.lock().unwrap().push(format!("kube-patch {}", args.last().unwrap()));
                if self.fail == Some("kube-patch") {
                    return Err("forbidden".into());
                }
                return Ok(out);
            }
            self.step(what).map(|_| out)
        }
    }

    #[test]
    fn the_size_is_checked_against_the_least_the_most_and_the_room_the_data_needs() {
        assert!(check_size(2 * GIB, 500 * GIB).unwrap_err().contains("at least 4 GB"));
        assert!(check_size(2000 * GIB, 5000 * GIB).unwrap_err().contains("at most 1024 GB"));
        assert!(check_size(90 * GIB, 100 * GIB).unwrap_err().contains("room for a build volume of 80 GB at most"));
        assert!(check_size(10 * GIB, 25 * GIB).is_err(), "15 GB of room left is under the floor");
        assert!(check_size(80 * GIB, 100 * GIB).is_ok());
        assert!(check_size(4 * GIB, 10 * GIB).unwrap_err().contains("0 GB at most"), "a nearly full disk gets none");
    }

    #[test]
    fn a_count_of_gib_too_large_for_a_size_is_refused_by_the_bounds() {
        assert_eq!(gib_to_bytes(60), 60 * GIB);
        assert_eq!(gib_to_bytes(u64::MAX), u64::MAX);
        assert!(check_size(gib_to_bytes(u64::MAX), u64::MAX).unwrap_err().contains("at most 1024 GB"));
        assert!(check_size(gib_to_bytes(0), 500 * GIB).unwrap_err().contains("at least 4 GB"));
    }

    #[test]
    fn the_default_is_a_third_of_the_room_above_the_floor_between_the_least_and_200_gb() {
        assert_eq!(default_size(500 * GIB), 160 * GIB);
        assert_eq!(default_size(2000 * GIB), 200 * GIB);
        assert_eq!(default_size(30 * GIB), MIN_BYTES);
    }

    #[test]
    fn a_volume_is_made_in_order_and_the_storage_folder_is_the_clusters() {
        let h = fake();
        let m = make(&h, 60 * GIB).unwrap();
        assert_eq!(m, Made { image: IMAGE.into(), mount: MOUNT.into(), storage: format!("{MOUNT}/{STORAGE_DIR}"), size: 60 * GIB });
        let log = h.said();
        let order: Vec<&str> = log.iter().map(String::as_str).filter(|l| !l.starts_with("remove")).collect();
        assert_eq!(order, ["module", "make", "rename", "attach", "dir", "mount", "resize", "dir"]);
    }

    #[test]
    fn nothing_that_exists_is_overwritten_and_a_missing_template_is_said_in_words() {
        let mut h = fake();
        h.mounted = true;
        assert!(make(&h, 60 * GIB).unwrap_err().contains("already mounted"));
        let mut h = fake();
        h.has_image = true;
        assert!(make(&h, 60 * GIB).unwrap_err().contains("is kept"));
        let mut h = fake();
        h.has_template = false;
        assert!(make(&h, 60 * GIB).unwrap_err().contains("no build volume template"));
        assert!(h.said().is_empty(), "nothing was done");
    }

    #[test]
    fn a_missing_module_stops_before_any_file_is_made() {
        let mut h = fake();
        h.fail = Some("module");
        assert!(make(&h, 60 * GIB).unwrap_err().contains("module for the build volume could not be loaded"));
        assert_eq!(h.said().as_slice(), ["module"]);
    }

    #[test]
    fn every_failure_after_the_image_exists_undoes_what_was_done() {
        for (step, expect_undo) in [("attach", vec!["remove /var/lib/iyakki/buildvol.img"]), ("mount", vec!["detach /dev/loop7", "remove /var/lib/iyakki/buildvol.img"]), ("resize", vec!["unmount", "detach /dev/loop7", "remove /var/lib/iyakki/buildvol.img"])] {
            let mut h = fake();
            h.fail = Some(step);
            assert!(make(&h, 60 * GIB).is_err(), "{step}");
            let log = h.said();
            let tail: Vec<&str> = log[log.len() - expect_undo.len()..].iter().map(String::as_str).collect();
            assert_eq!(tail, expect_undo, "{step}");
        }
        let mut h = fake();
        h.fail = Some("make");
        assert!(make(&h, 60 * GIB).unwrap_err().contains("image could not be made"));
        assert!(!h.said().iter().any(|l| l.starts_with("attach")), "no loop device for an image that was not made");
    }

    #[test]
    fn the_status_says_how_much_smaller_the_data_is_on_disk() {
        let mut h = fake();
        let s = status(&h);
        assert_eq!(s, Status::default());
        assert!(describe(&h).contains("room for one of 80 GB at most"), "{}", describe(&h));
        h.mounted = true;
        h.has_image = true;
        let s = status(&h);
        assert_eq!((s.mounted, s.size, s.used, s.on_disk), (true, 50 * GIB, 30 * GIB, 8 * GIB));
        assert!((s.ratio() - 3.75).abs() < 1e-9);
        assert_eq!(Status::default().ratio(), 1.0);
        let words = describe(&h);
        assert!(words.contains("50.0 GB in size") && words.contains("30.0 GB used") && words.contains("3.8 times smaller"), "{words}");
        let mut h = fake();
        h.has_template = false;
        assert!(describe(&h).contains("no build volume template"));
        let mut h = fake();
        h.has_image = true;
        assert!(describe(&h).contains("not mounted"));
    }

    // ---- the dev cluster's storage

    fn patched_paths(patch: &str) -> serde_json::Value {
        let p: serde_json::Value = serde_json::from_str(patch).unwrap();
        let conf: serde_json::Value = serde_json::from_str(p["data"]["config.json"].as_str().unwrap()).unwrap();
        conf["nodePathMap"].clone()
    }

    #[test]
    fn the_provisioner_config_is_pointed_at_the_storage_folder_and_nothing_else_changes() {
        let patch = point_config(CONFIG, "/var/lib/iyakki/buildvol/storage").unwrap().unwrap();
        let map = patched_paths(&patch);
        assert_eq!(map[0]["paths"], serde_json::json!(["/var/lib/iyakki/buildvol/storage"]));
        assert_eq!(map[0]["node"], "DEFAULT_PATH_FOR_NON_LISTED_NODES", "the node name is kept");
        assert!(!patch.contains("setup"), "a merge patch carries config.json only; the other keys of the map are kept by the cluster");
        // already there: nothing to change
        let again = CONFIG.replace("/var/lib/rancher/k3s/storage", "/var/lib/iyakki/buildvol/storage");
        assert_eq!(point_config(&again, "/var/lib/iyakki/buildvol/storage").unwrap(), None);
    }

    #[test]
    fn a_config_with_other_keys_and_several_nodes_keeps_them_and_a_bad_one_is_said_in_words() {
        let cm = r#"{"data":{"config.json":"{\"nodePathMap\":[{\"node\":\"a\",\"paths\":[\"/x\"]},{\"node\":\"b\",\"paths\":[\"/y\",\"/z\"]}],\"sharedFileSystemPath\":\"\"}"}}"#;
        let patch = point_config(cm, "/s").unwrap().unwrap();
        let p: serde_json::Value = serde_json::from_str(&patch).unwrap();
        let conf: serde_json::Value = serde_json::from_str(p["data"]["config.json"].as_str().unwrap()).unwrap();
        assert_eq!(conf["nodePathMap"][1]["paths"], serde_json::json!(["/s"]));
        assert_eq!(conf["sharedFileSystemPath"], "");
        assert!(point_config("not json", "/s").unwrap_err().contains("could not be read"));
        assert!(point_config(r#"{"data":{}}"#, "/s").unwrap_err().contains("no config.json"));
        assert!(point_config(r#"{"data":{"config.json":"[]"}}"#, "/s").unwrap_err().contains("not an object"));
        // an empty configuration gets the default entry
        let empty = r#"{"data":{"config.json":"{}"}}"#;
        let map = patched_paths(&point_config(empty, "/s").unwrap().unwrap());
        assert_eq!(map[0]["paths"], serde_json::json!(["/s"]));
    }

    #[test]
    fn the_cluster_step_reads_patches_then_restarts_in_that_order() {
        let h = fake();
        let said = point_cluster(&h, "/var/lib/iyakki/buildvol/storage").unwrap();
        assert!(said.contains("now points at /var/lib/iyakki/buildvol/storage") && said.contains("claims that exist stay where they are"), "{said}");
        let order: Vec<String> = h.said().iter().map(|l| l.split(' ').next().unwrap().to_string()).collect();
        assert_eq!(order, ["kube-get", "kube-patch", "kube-restart"]);
    }

    #[test]
    fn a_provisioner_that_points_there_already_is_not_touched() {
        let mut h = fake();
        h.config = CONFIG.replace("/var/lib/rancher/k3s/storage", "/s");
        let said = point_cluster(&h, "/s").unwrap();
        assert!(said.contains("already points at /s") && said.contains("not touched"), "{said}");
        assert_eq!(h.said(), ["kube-get"], "no patch and no restart");
    }

    #[test]
    fn each_cluster_failure_is_said_in_words_with_what_was_and_was_not_done() {
        let mut h = fake();
        h.fail = Some("kube-get");
        assert!(point_cluster(&h, "/s").unwrap_err().contains("could not be read: refused"));
        let mut h = fake();
        h.fail = Some("kube-patch");
        let e = point_cluster(&h, "/s").unwrap_err();
        assert!(e.contains("could not be changed: forbidden"), "{e}");
        assert!(!h.said().iter().any(|l| l == "kube-restart"), "no restart after a failed patch");
        let mut h = fake();
        h.fail = Some("kube-restart");
        let e = point_cluster(&h, "/s").unwrap_err();
        assert!(e.contains("was changed to /s, but the provisioner could not be restarted"), "{e}");
    }

    #[test]
    fn making_the_volume_points_the_cluster_and_says_both_in_words() {
        let h = fake();
        let said = make_and_point(&h, Some(60 * GIB)).unwrap();
        assert!(said.contains("Made the build volume: 60 GB") && said.contains("now points at /var/lib/iyakki/buildvol/storage"), "{said}");
        let log = h.said();
        let pos = |what: &str| log.iter().position(|l| l.starts_with(what)).unwrap();
        assert!(pos("resize") < pos("kube-get") && pos("kube-get") < pos("kube-patch") && pos("kube-patch") < pos("kube-restart"), "{log:?}");
    }

    #[test]
    fn no_size_means_the_default_size() {
        let h = fake();
        // free 100 GB: a third of 80 GB is 26 GB (rounded down in bytes)
        let said = make_and_point(&h, None).unwrap();
        assert!(said.contains("Made the build volume: 26 GB"), "{said}");
    }

    #[test]
    fn a_failed_cluster_step_keeps_the_volume_and_says_what_was_not_done() {
        let mut h = fake();
        h.fail = Some("kube-get");
        let said = make_and_point(&h, Some(60 * GIB)).unwrap();
        assert!(said.contains("Made the build volume") && said.contains("NOT done:") && said.contains("the volume is there"), "{said}");
        assert!(!h.said().iter().any(|l| l.starts_with("unmount") || l.starts_with("detach")), "the volume was not undone for a cluster failure");
    }

    #[test]
    fn a_failed_make_stops_before_the_cluster_is_touched() {
        let mut h = fake();
        h.fail = Some("mount");
        assert!(make_and_point(&h, Some(60 * GIB)).unwrap_err().contains("could not be mounted"));
        assert!(!h.said().iter().any(|l| l.starts_with("kube")), "{:?}", h.said());
        let h = fake();
        assert!(make_and_point(&h, Some(2 * GIB)).unwrap_err().contains("at least 4 GB"));
        assert!(h.said().is_empty());
    }

    #[test]
    fn a_volume_that_is_mounted_already_only_repeats_the_cluster_step() {
        let mut h = fake();
        h.mounted = true;
        let said = make_and_point(&h, Some(60 * GIB)).unwrap();
        assert!(said.contains("already mounted: nothing was made") && said.contains("now points at"), "{said}");
        assert!(!h.said().iter().any(|l| l == "make" || l == "module"), "{:?}", h.said());
    }

    // ---- mounting again at start

    fn left_over() -> Fake {
        let mut h = fake();
        h.has_image = true;
        h
    }

    #[test]
    fn at_start_a_missing_image_or_a_data_volume_not_on_a_disk_or_a_mounted_volume_changes_nothing() {
        let h = fake();
        assert_eq!(remount(&h), Remount::NotNeeded("no build volume image"));
        let mut h = left_over();
        h.data_up = false;
        assert_eq!(remount(&h), Remount::NotNeeded("the data volume is not mounted from a disk"));
        let mut h = left_over();
        h.mounted = true;
        assert_eq!(remount(&h), Remount::NotNeeded("already mounted"));
        assert!(h.said().is_empty(), "nothing was done by any of the three");
    }

    #[test]
    fn at_start_an_existing_image_is_mounted_again_with_the_same_options_and_the_cluster_is_not_touched() {
        let h = left_over();
        let r = remount(&h);
        assert!(matches!(&r, Remount::Mounted(t) if t.contains("mounted again at /var/lib/iyakki/buildvol") && t.contains("not touched")), "{r:?}");
        let log = h.said();
        assert_eq!(log, ["module", "attach", "dir", "mount", "resize", "dir"], "the mount asserts btrfs and compress=zstd:3,noatime");
        assert!(!log.iter().any(|l| l.starts_with("kube")), "the cluster setting is not touched: {log:?}");
        assert!(!log.iter().any(|l| l == "make" || l == "rename" || l.starts_with("remove")), "no image is made or removed");
    }

    #[test]
    fn at_start_every_failure_is_said_in_words_keeps_the_image_and_lets_the_boot_go_on() {
        for (step, undo) in [("module", None), ("attach", None), ("mount", Some("detach /dev/loop7"))] {
            let mut h = left_over();
            h.fail = Some(step);
            let r = remount(&h);
            assert!(matches!(&r, Remount::Failed(t) if t.contains("refused")), "{step}: {r:?}");
            assert!(r.words().contains("NOT mounted again, boot goes on"), "{step}");
            let log = h.said();
            assert!(!log.iter().any(|l| l.starts_with("remove") || l.starts_with("kube") || l == "unmount"), "{step}: {log:?}");
            if let Some(u) = undo {
                assert_eq!(log.last().unwrap(), u, "a loop device attached for a failed mount is detached");
            }
        }
        // a file system that cannot be grown to its device is only a note: the volume is mounted
        let mut h = left_over();
        h.fail = Some("resize");
        assert!(matches!(remount(&h), Remount::Mounted(t) if t.contains("could not be grown to its device")));
    }

    // ---- growing

    fn mounted() -> Fake {
        let mut h = fake();
        h.has_image = true;
        h.mounted = true;
        h
    }

    #[test]
    fn a_volume_is_grown_in_order_and_says_what_was_done() {
        let h = mounted();
        let said = grow(&h, 80 * GIB).unwrap();
        assert!(said.contains("from 40 GB to 80 GB") && said.contains("data was not touched"), "{said}");
        assert_eq!(h.said(), ["set-len 80", "loop-resize", "resize"]);
        assert_eq!(*h.len.lock().unwrap(), 80 * GIB);
        // through the handle, in GiB
        let v = Volume(mounted());
        assert!(v.grow_text(60).unwrap().contains("to 60 GB"));
        assert!(v.grow_text(0).unwrap_err().contains("at least 4 GB"));
    }

    #[test]
    fn growing_refuses_a_smaller_or_the_same_size_a_missing_image_and_an_unmounted_volume() {
        for size in [30 * GIB, 40 * GIB] {
            let h = mounted();
            let e = grow(&h, size).unwrap_err();
            assert!(e.contains("is not larger") && e.contains("never made smaller") && e.contains("nothing was changed"), "{e}");
            assert!(h.said().is_empty(), "nothing was done for {size}");
        }
        let mut h = mounted();
        h.mounted = false;
        assert!(grow(&h, 80 * GIB).unwrap_err().contains("not mounted"));
        let mut h = mounted();
        h.has_image = false;
        assert!(grow(&h, 80 * GIB).unwrap_err().contains("no build volume to make larger"));
        assert!(h.said().is_empty());
    }

    #[test]
    fn growing_keeps_the_bounds_and_the_room_guard_of_making() {
        let h = mounted();
        assert!(grow(&h, 2 * GIB).unwrap_err().contains("at least 4 GB"));
        assert!(grow(&h, 2000 * GIB).unwrap_err().contains("at most 1024 GB"));
        assert!(grow(&h, u64::MAX).unwrap_err().contains("at most 1024 GB"));
        // 100 GB free and 8 GB already taken by the image: 88 GB is the most, 20 GB stay free
        let e = grow(&h, 90 * GIB).unwrap_err();
        assert!(e.contains("room for a build volume of 88 GB at most") && e.contains("nothing was changed"), "{e}");
        assert!(h.said().is_empty());
        assert!(grow(&h, 88 * GIB).is_ok());
    }

    #[test]
    fn a_failed_grow_undoes_nothing_the_person_had_and_says_what_was_and_was_not_done() {
        // the file could not be extended: nothing changed
        let mut h = mounted();
        h.fail = Some("extend");
        let e = grow(&h, 80 * GIB).unwrap_err();
        assert!(e.contains("could not be made larger") && e.contains("nothing was changed"), "{e}");
        assert_eq!(h.said(), ["set-len 80"]);
        assert_eq!(*h.len.lock().unwrap(), 40 * GIB);
        // the loop device refused: the file goes back to its old size, the mount is never touched
        let mut h = mounted();
        h.fail = Some("loop-resize");
        let e = grow(&h, 80 * GIB).unwrap_err();
        assert!(e.contains("did not take the new size") && e.contains("put back to its old size") && e.contains("data was not touched"), "{e}");
        assert_eq!(h.said(), ["set-len 80", "loop-resize", "set-len 40"]);
        assert_eq!(*h.len.lock().unwrap(), 40 * GIB);
        // the loop step took the size, the file system step failed: the device is larger, the file is NOT shrunk under it
        let mut h = mounted();
        h.fail = Some("resize");
        let e = grow(&h, 80 * GIB).unwrap_err();
        assert!(e.contains("now 80 GB") && e.contains("could not be grown to it") && e.contains("keeps working at its old size") && e.contains("next time the volume is mounted"), "{e}");
        assert_eq!(h.said(), ["set-len 80", "loop-resize", "resize"], "no unmount, no detach, no shrinking under a larger device");
        // the loop device refused and the old size cannot be put back either: said, and harmless
        let mut h = mounted();
        h.fail = Some("loop-resize");
        h.back_fails = true;
        let e = grow(&h, 80 * GIB).unwrap_err();
        assert!(e.contains("could not be put back to its old size (busy)") && e.contains("does no harm"), "{e}");
    }

    #[test]
    fn a_grow_that_stopped_before_the_file_system_was_resized_is_finished_when_the_volume_is_mounted_again() {
        let h = left_over();
        remount(&h);
        assert!(h.said().iter().any(|l| l == "resize"));
    }

    #[test]
    fn the_handle_is_installed_once_and_a_machine_without_one_says_so() {
        // (this crate's tests are the only ones that install; the order of the two checks is fixed inside one test)
        assert!(installed().make_text(Some(10)).unwrap_err().contains("no build volume"));
        install(Arc::new(Volume(fake())));
        assert!(installed().status_text().contains("room for one of 80 GB"));
        assert!(installed().make_text(Some(60)).unwrap().contains("Made the build volume: 60 GB"));
        assert!(installed().make_text(Some(0)).unwrap_err().contains("at least 4 GB"), "GiB are turned into bytes inside the bounds");
    }
}
