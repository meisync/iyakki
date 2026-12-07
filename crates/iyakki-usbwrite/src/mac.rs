//! macOS side of the lean writer (F-SDK-9981): the disks come from `diskutil list -plist external physical` and
//! `diskutil info -plist DISK`, the raw device is /dev/rdiskN, volumes are released with `diskutil unmountDisk`
//! and the final flush is fcntl F_FULLFSYNC. The parsing and the rules compile and run on every system, so the unit
//! tests on Linux use sample plists and a fake [`Runner`]; only [`DiskUtil`] calls the real program.
//!
//! Every key is optional: macOS versions differ in what `diskutil` reports, and a missing key must never crash.
//! When a safety fact is missing the disk is treated as NOT removable (so it is refused), never the other way round.

use crate::plist::{self, Value};
use crate::{Disk, Partition, Platform, Refusal};
use std::path::PathBuf;

/// Runs `diskutil` with the given arguments and returns its output text.
pub trait Runner {
    fn run(&self, args: &[&str]) -> Result<String, String>;
}

/// The real /usr/sbin/diskutil.
pub struct DiskUtil;

impl Runner for DiskUtil {
    fn run(&self, args: &[&str]) -> Result<String, String> {
        let out = std::process::Command::new("/usr/sbin/diskutil").args(args).output().map_err(|e| format!("cannot run diskutil: {e}"))?;
        if !out.status.success() {
            return Err(format!("diskutil {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

pub struct Mac<R: Runner> {
    pub run: R,
    /// Where the device nodes are (real: /dev).
    pub dev: PathBuf,
    /// The loudly named test-only door: offer a disk image (hdiutil attach -nomount) as if it were a stick.
    pub allow_disk_image: bool,
}

impl Mac<DiskUtil> {
    pub fn real(allow_disk_image: bool) -> Self {
        Mac { run: DiskUtil, dev: PathBuf::from("/dev"), allow_disk_image }
    }
}

/// `disk4s2` -> `disk4`; None when the text does not start with `disk` and a number.
pub fn whole_of(id: &str) -> Option<String> {
    let rest = id.strip_prefix("disk")?;
    let n = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    (n > 0).then(|| format!("disk{}", &rest[..n]))
}

fn is_whole(id: &str) -> bool {
    whole_of(id).as_deref() == Some(id)
}

impl<R: Runner> Mac<R> {
    fn plist(&self, args: &[&str]) -> Option<Value> {
        plist::parse(&self.run.run(args).ok()?).ok()
    }
    fn info(&self, id: &str) -> Option<Value> {
        self.plist(&["info", "-plist", id])
    }
    /// The partitions entry for one whole disk out of `diskutil list -plist DISK`.
    fn listing(&self, name: &str) -> Vec<Value> {
        let Some(v) = self.plist(&["list", "-plist", name]) else { return Vec::new() };
        let all = v.array("AllDisksAndPartitions");
        let entry = all.iter().find(|e| e.str("DeviceIdentifier") == Some(name));
        entry.map(|e| e.array("Partitions").to_vec()).unwrap_or_default()
    }
    fn is_image(info: &Value) -> bool {
        info.str("BusProtocol") == Some("Disk Image") || info.bool("DiskImage") == Some(true)
    }
    /// The whole disks macOS runs from: the parent of `/` and, for an APFS container, the physical disks under it.
    fn system_disks(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(i) = self.info("/") {
            for k in ["ParentWholeDisk", "DeviceIdentifier"] {
                if let Some(w) = i.str(k).and_then(whole_of) {
                    v.push(w);
                }
            }
            for s in i.array("APFSPhysicalStores") {
                let id = s.str("APFSPhysicalStore").or(match s {
                    Value::Str(x) => Some(x.as_str()),
                    _ => None,
                });
                if let Some(w) = id.and_then(whole_of) {
                    v.push(w);
                }
            }
        }
        v
    }
}

impl<R: Runner> Platform for Mac<R> {
    fn disk_names(&self) -> Vec<String> {
        let Some(v) = self.plist(&["list", "-plist", "external", "physical"]) else { return Vec::new() };
        let mut n: Vec<String> = v.array("WholeDisks").iter().filter_map(|x| if let Value::Str(s) = x { Some(s.clone()) } else { None }).collect();
        n.sort();
        n
    }

    fn read_disk(&self, name: &str) -> Option<Disk> {
        if !is_whole(name) {
            return None;
        }
        let i = self.info(name)?;
        if i.bool("WholeDisk") == Some(false) {
            return None;
        }
        let image = Self::is_image(&i);
        let external = i.bool("Internal") == Some(false);
        let removable = external && i.bool("RemovableMediaOrExternalDevice") != Some(false);
        let usb = i.str("BusProtocol") == Some("USB");
        let partitions = self
            .listing(name)
            .iter()
            .filter_map(|p| Some(Partition { name: p.str("DeviceIdentifier")?.to_string(), bytes: p.int("Size").unwrap_or(0) }))
            .collect();
        let model = i.str("MediaName").or(i.str("IORegistryEntryName")).map(str::trim).filter(|m| !m.is_empty()).unwrap_or("unknown model").to_string();
        Some(Disk {
            name: name.to_string(),
            node: self.dev.join(format!("r{name}")),
            bytes: i.int("TotalSize").or(i.int("Size")).unwrap_or(0),
            model,
            // The test-only door: a disk image counts as a removable USB disk, and only a disk image.
            removable: removable || (image && self.allow_disk_image),
            usb: usb || (image && self.allow_disk_image),
            partitions,
        })
    }

    fn host_refusals(&self, disk: &Disk) -> Vec<Refusal> {
        let mut r = Vec::new();
        let Some(i) = self.info(&disk.name) else {
            r.push(Refusal::Virtual);
            return r;
        };
        let image = Self::is_image(&i);
        let virt = i.str("VirtualOrPhysical") == Some("Virtual") || image;
        if virt && !(image && self.allow_disk_image) {
            r.push(Refusal::Virtual);
        }
        if self.system_disks().contains(&disk.name) {
            r.push(Refusal::Mounted("the disk macOS is running from".into()));
        } else if self.listing(&disk.name).iter().any(|p| p.str("MountPoint") == Some("/")) {
            r.push(Refusal::Mounted("/".into()));
        }
        r
    }

    fn mounted_volumes(&self, disk: &Disk) -> Vec<String> {
        self.listing(&disk.name)
            .iter()
            .filter_map(|p| {
                let mp = p.str("MountPoint").filter(|m| !m.is_empty())?;
                Some(match p.str("VolumeName") {
                    Some(n) if !n.is_empty() => format!("{n} ({mp})"),
                    _ => mp.to_string(),
                })
            })
            .collect()
    }

    fn unmount(&self, disk: &Disk) -> Result<(), String> {
        self.run.run(&["unmountDisk", &disk.name]).map(|_| ())
    }

    fn flush_device(&self, f: &std::fs::File) -> std::io::Result<()> {
        full_fsync(f)
    }

    fn normalise(&self, name: &str) -> String {
        let n = name.strip_prefix("/dev/").unwrap_or(name);
        n.strip_prefix("rdisk").map(|r| format!("disk{r}")).unwrap_or_else(|| n.to_string())
    }

    fn example_name(&self) -> &'static str {
        "disk4"
    }

    fn needs_admin(&self) -> bool {
        true
    }
}

/// Make the device take the data: fcntl F_FULLFSYNC on macOS (plain fsync does not reach the medium there),
/// plain sync everywhere else. Falls back to fsync when the device says it does not know F_FULLFSYNC.
pub fn full_fsync(f: &std::fs::File) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        extern "C" {
            fn fcntl(fd: i32, cmd: i32, ...) -> i32;
        }
        const F_FULLFSYNC: i32 = 51;
        // SAFETY: fcntl with F_FULLFSYNC takes no argument and only reads the descriptor of the open file.
        if unsafe { fcntl(f.as_raw_fd(), F_FULLFSYNC) } == -1 {
            let e = std::io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(22) | Some(25) | Some(45) => crate::sync_ok_if_unsupported(f.sync_all()),
                _ => Err(e),
            };
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        f.sync_all()
    }
}

/// True when the program runs with administrator rights (effective user id 0).
pub fn is_admin() -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: geteuid has no arguments and cannot fail.
        unsafe { geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}
