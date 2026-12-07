//! The machine's own end of the compressed build volume (F-SDK-7413, plan in docs/development/COMPRESSED-BUILD-VOLUME-PLAN.md).
//!
//! The Host trait, the checks, `make`, `status` and the dev cluster's storage setting are in the crate `iyakki-buildvol` (no system call there, tested with
//! a fake), because the chat tools of the agent and the UI socket reach the volume through it and may not reach this crate. What stays here is [`Real`]:
//! the loop device, the mount (`boot::mount_raw`), the BTRFS resize ioctl, `modprobe -b btrfs` and `k3s kubectl` against the dev cluster, every path and
//! argument list fixed (no shell, nothing from a caller but a size in GiB inside the bounds of the crate). [`install`] hands the core's handle to the crate
//! at start. Listed in BOUNDARY.md.

#[cfg(target_os = "linux")]
use std::path::Path;

pub use iyakki_buildvol::*;

/// Where the dev cluster's own kubeconfig is (the one `boot.rs` exports for the shell): fixed.
pub const DEV_KUBECONFIG: &str = "/var/lib/iyakki/k3s-dev/kubeconfig";

/// Give the crate the machine's own volume handle (Linux); other systems keep the crate's answer "no build volume here".
pub fn install() {
    #[cfg(target_os = "linux")]
    iyakki_buildvol::install(std::sync::Arc::new(Volume(Real)));
}

#[cfg(target_os = "linux")]
pub struct Real;

#[cfg(target_os = "linux")]
impl Host for Real {
    fn exists(&self, p: &Path) -> bool {
        p.exists()
    }
    fn free_bytes(&self, p: &Path) -> Result<u64, String> {
        use std::os::unix::ffi::OsStrExt;
        let mut dir = p.to_path_buf();
        while !dir.exists() {
            if !dir.pop() {
                break;
            }
        }
        let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).map_err(|_| "a path with a NUL".to_string())?;
        // SAFETY: a valid NUL-terminated path and a zeroed out-parameter.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return Err(format!("the free space could not be read: {}", std::io::Error::last_os_error()));
        }
        Ok(s.f_bavail as u64 * s.f_frsize as u64)
    }
    fn is_mounted(&self, target: &Path) -> bool {
        std::fs::read_to_string("/proc/self/mounts").is_ok_and(|t| t.lines().any(|l| l.split_whitespace().nth(1).is_some_and(|m| Path::new(m) == target)))
    }
    fn load_module(&self, name: &str) -> Result<(), String> {
        // already there: built in, or loaded before
        if std::fs::read_to_string("/proc/filesystems").is_ok_and(|t| t.lines().any(|l| l.split_whitespace().last() == Some(name))) {
            return Ok(());
        }
        let out = std::process::Command::new("modprobe").arg("-b").arg(name).output().map_err(|e| format!("modprobe did not run: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(200).collect());
        }
        Ok(())
    }
    fn make_image(&self, template: &Path, to: &Path, len: u64) -> Result<(), String> {
        std::fs::copy(template, to).map_err(|e| e.to_string())?;
        let f = std::fs::OpenOptions::new().write(true).open(to).map_err(|e| e.to_string())?;
        if f.metadata().map_err(|e| e.to_string())?.len() > len {
            return Err("the template is larger than the volume asked for".into());
        }
        f.set_len(len).map_err(|e| e.to_string())
    }
    fn rename(&self, from: &Path, to: &Path) -> Result<(), String> {
        std::fs::rename(from, to).map_err(|e| e.to_string())
    }
    fn remove_file(&self, p: &Path) {
        let _ = std::fs::remove_file(p);
    }
    fn loop_attach(&self, file: &Path) -> Result<String, String> {
        use iyakki_storage::dm::DmKernel;
        iyakki_storage::dm::SysKernel.loop_attach(file).map_err(|e| e.to_string())
    }
    fn loop_detach(&self, dev: &str) {
        use iyakki_storage::dm::DmKernel;
        let _ = iyakki_storage::dm::SysKernel.loop_detach(dev);
    }
    fn mount(&self, dev: &str, target: &Path, fstype: &str, options: &str) -> Result<(), String> {
        let noatime = options.split(',').any(|o| o == "noatime");
        let data = options.split(',').filter(|o| *o != "noatime").collect::<Vec<_>>().join(",");
        crate::boot::mount_raw(dev, &target.display().to_string(), fstype, if noatime { libc::MS_NOATIME as u64 } else { 0 }, &data)
    }
    fn unmount(&self, target: &Path) {
        use std::os::unix::ffi::OsStrExt;
        if let Ok(t) = std::ffi::CString::new(target.as_os_str().as_bytes()) {
            // SAFETY: a valid NUL-terminated path.
            unsafe { libc::umount(t.as_ptr()) };
        }
    }
    fn resize_max(&self, mount: &Path) -> Result<(), String> {
        use std::os::fd::AsRawFd;
        // BTRFS_IOC_RESIZE = _IOW(0x94, 3, struct btrfs_ioctl_vol_args { s64 fd; char name[4088]; })
        const BTRFS_IOC_RESIZE: libc::c_ulong = 0x5000_9403;
        #[repr(C)]
        struct VolArgs {
            fd: i64,
            name: [u8; 4088],
        }
        let dir = std::fs::File::open(mount).map_err(|e| e.to_string())?;
        let mut a = VolArgs { fd: 0, name: [0; 4088] };
        a.name[..3].copy_from_slice(b"max");
        // SAFETY: `a` is the structure this ioctl reads, and `dir` is an open directory of the mounted file system.
        let rc = unsafe { libc::ioctl(dir.as_raw_fd(), BTRFS_IOC_RESIZE as _, &mut a as *mut VolArgs) };
        if rc != 0 {
            return Err(format!("the file system could not be grown to its device: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }
    fn make_dir(&self, p: &Path) -> Result<(), String> {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())
    }
    fn data_volume_up(&self) -> bool {
        matches!(iyakki_storage::data_location(&iyakki_storage::Roots::real(), Path::new(crate::boot::DATA_DIR)), iyakki_storage::DataLocation::Disk(_))
    }
    fn image_len(&self, image: &Path) -> Result<u64, String> {
        std::fs::metadata(image).map(|m| m.len()).map_err(|e| e.to_string())
    }
    fn set_image_len(&self, image: &Path, len: u64) -> Result<(), String> {
        std::fs::OpenOptions::new().write(true).open(image).and_then(|f| f.set_len(len)).map_err(|e| e.to_string())
    }
    fn loop_resize(&self, mount: &Path) -> Result<(), String> {
        use std::os::fd::AsRawFd;
        // LOOP_SET_CAPACITY (linux/loop.h): the loop device re-reads the size of its backing file
        const LOOP_SET_CAPACITY: libc::c_ulong = 0x4C07;
        let dev = loop_device_of(&std::fs::read_to_string("/proc/self/mounts").unwrap_or_default(), mount).ok_or("the loop device under the build volume was not found")?;
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&dev).map_err(|e| format!("{dev} could not be opened: {e}"))?;
        // SAFETY: an open loop device; this ioctl takes no argument.
        let rc = unsafe { libc::ioctl(f.as_raw_fd(), LOOP_SET_CAPACITY as _, 0) };
        if rc != 0 {
            return Err(format!("the loop device could not take the new size: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }
    fn kubectl(&self, args: &[&str]) -> Result<String, String> {
        self.run_kubectl(args)
    }
    fn usage(&self, mount: &Path, image: &Path) -> Option<(u64, u64, u64)> {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::MetadataExt;
        let c = std::ffi::CString::new(mount.as_os_str().as_bytes()).ok()?;
        // SAFETY: a valid NUL-terminated path and a zeroed out-parameter.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        let fr = s.f_frsize as u64;
        let size = s.f_blocks as u64 * fr;
        let used = size.saturating_sub(s.f_bfree as u64 * fr);
        let on_disk = std::fs::metadata(image).ok()?.blocks() * 512;
        Some((size, used, on_disk))
    }
}

/// The loop device that `/proc/self/mounts` (given as text) lists for the mount point `mount`: only a `/dev/loopN` is taken.
pub fn loop_device_of(mounts: &str, mount: &Path) -> Option<String> {
    mounts
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?, w.next()?))
        })
        .filter(|(_, m)| Path::new(m) == mount)
        .map(|(d, _)| d)
        .filter(|d| d.strip_prefix("/dev/loop").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        .last()
        .map(String::from)
}

/// At every start, once the data volume is up: mount an existing build volume image again. Off the boot path and never fatal (the `nofail`
/// rule): a thread of its own does the work and a watcher gives it [`REMOUNT_LIMIT`]; any failure or a timeout is one line in the log and boot
/// goes on. Call it from the part of start-up that runs after the sign-in screen is up.
#[cfg(target_os = "linux")]
pub fn remount_in_background() {
    let _ = std::thread::Builder::new().name("iyakki-buildvol-remount".into()).spawn(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::bootlog::note("build volume: looking for a volume to mount again");
        let worker = std::thread::Builder::new().name("iyakki-buildvol-mount".into()).spawn(move || {
            let _ = tx.send(remount(&Real).words());
        });
        if let Err(e) = worker {
            log::warn!("build volume: NOT mounted again, boot goes on: the work could not be started: {e}");
            return;
        }
        match rx.recv_timeout(REMOUNT_LIMIT) {
            Ok(words) if words.contains("NOT mounted") => {
                crate::bootlog::note(&words);
                log::warn!("{words}")
            }
            Ok(words) => {
                crate::bootlog::note(&words);
                log::info!("{words}")
            }
            Err(_) => {
                let w = format!("build volume: NOT mounted again, boot goes on: it took longer than {} seconds (the image is kept; ask the core to make the volume to try again)", REMOUNT_LIMIT.as_secs());
                crate::bootlog::note(&w);
                log::warn!("{w}")
            }
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn remount_in_background() {}

/// How long the remount may take before the log says it gave up waiting.
pub const REMOUNT_LIMIT: std::time::Duration = std::time::Duration::from_secs(90);

#[cfg(target_os = "linux")]
impl Real {
    /// The argument list of one `k3s kubectl` run: fixed words in front, the caller's arguments after.
    pub fn kubectl_argv(args: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = vec!["kubectl".into(), "--kubeconfig".into(), DEV_KUBECONFIG.into(), "--request-timeout=30s".into()];
        v.extend(args.iter().map(|a| a.to_string()));
        v
    }

    fn run_kubectl(&self, args: &[&str]) -> Result<String, String> {
        if !Path::new(DEV_KUBECONFIG).exists() {
            return Err("the dev cluster is not set up on this computer (no kubeconfig)".into());
        }
        let out = std::process::Command::new("k3s").args(Self::kubectl_argv(args)).output().map_err(|e| format!("k3s did not run: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_loop_device_under_the_volume_is_read_from_the_mount_table_and_nothing_else_is_taken() {
        let t = "/dev/vda2 /var/lib/iyakki ext4 rw 0 0\n/dev/loop3 /var/lib/iyakki/buildvol btrfs rw,noatime,compress=zstd:3 0 0\n/dev/sda1 /mnt/x vfat rw 0 0\n";
        let m = std::path::Path::new(crate::buildvol::MOUNT);
        assert_eq!(super::loop_device_of(t, m).as_deref(), Some("/dev/loop3"));
        assert_eq!(super::loop_device_of("/dev/loopx /var/lib/iyakki/buildvol btrfs rw 0 0\n", m), None, "a name that is not loopN is not opened");
        assert_eq!(super::loop_device_of("/dev/sda1 /var/lib/iyakki/buildvol btrfs rw 0 0\n", m), None);
        assert_eq!(super::loop_device_of("", m), None);
    }

    #[test]
    fn the_start_up_remount_runs_after_the_data_volume_off_the_boot_path_with_a_time_limit() {
        let b = include_str!("boot.rs");
        let late = b.split("pub fn late_boot").nth(1).unwrap().split("pub const SSH_KEYS_SRC").next().unwrap();
        assert!(late.contains("crate::buildvol::remount_in_background();"), "late boot (after the sign-in screen) starts it");
        let early = b.split("pub fn early_boot_critical").nth(1).unwrap().split("pub fn late_boot").next().unwrap();
        assert!(!early.contains("remount_in_background"), "never on the critical path");
        let me = include_str!("buildvol.rs");
        let f = me.split("pub fn remount_in_background").nth(1).unwrap().split("pub const REMOUNT_LIMIT").next().unwrap();
        assert!(f.contains("spawn") && f.contains("recv_timeout(REMOUNT_LIMIT)") && !f.contains(".join()"), "a thread and a limit, never a join");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kubectl_runs_with_the_dev_clusters_own_kubeconfig_and_the_given_words_only() {
        let v = super::Real::kubectl_argv(&["-n", "kube-system", "get", "configmap"]);
        assert_eq!(v[..4], ["kubectl", "--kubeconfig", super::DEV_KUBECONFIG, "--request-timeout=30s"]);
        assert_eq!(v[4..], ["-n", "kube-system", "get", "configmap"]);
    }
}

