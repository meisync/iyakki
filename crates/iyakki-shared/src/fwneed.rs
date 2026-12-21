//! One answer to "which firmware does this computer still lack, and where does each file come from" (KI-45500 follow-up, F-DRIVERS-55).
//!
//! Three places looked at the kernel log by themselves and disagreed: `iyakki dev info` listed every `Direct firmware load for X failed`
//! line, the Hardware firmware item said "none" for a file linux-firmware does not carry, and DOCTOR did not look at all. Here is the one
//! reading they share:
//!
//! * a file the kernel asked for counts as **missing** only while the kernel still cannot load it: a name that is now in one of the
//!   folders the kernel searches (the `firmware_class` path, `/lib/firmware/updates`, `/lib/firmware`) is not a gap any more, although
//!   the early line stays in the log (the NVIDIA module asks a few seconds into the start, before the data volume is there);
//! * every gap names its **source**: the Hardware firmware item (linux-firmware), NVIDIA's own driver package (the GSP files
//!   `nvidia/<version>/gsp_*.bin`, which are not in linux-firmware and come with "NVIDIA GPU driver (CUDA)"), or no known source;
//! * a file of NVIDIA's package that is **on this computer already** (staged by an earlier click) but outside the search path is said so:
//!   nothing needs downloading, the kernel only has to be told where it is.
//!
//! Nothing here downloads anything: vendor files come at the person's click in the Store.

use std::path::{Path, PathBuf};

/// The Store's Setup item that installs NVIDIA's package (`Item::GpuNvidia.id()`), and its title.
pub const NVIDIA_ITEM: &str = "gpu-nvidia";
pub const NVIDIA_TITLE: &str = "NVIDIA GPU driver (CUDA)";
/// The Store's Setup item for the files of linux-firmware (`Item::FwHardware.id()`), and its title.
pub const HARDWARE_ITEM: &str = crate::fwextra::PACK_ID;
pub const HARDWARE_TITLE: &str = "Hardware firmware";

/// The line the NVIDIA install writes to the kernel log (`/dev/kmsg`, prefixed `iyakki: `) once it told the kernel where the staged GSP firmware
/// is. A `Direct firmware load ... failed` line before it is history: the file is loadable from then on (KI-45703: `dev info` kept
/// the boot-time line after the install fixed the path).
pub const INSTALL_MARKER: &str = "iyakki: gpu firmware search path set";

/// Whether this kernel-log line is the marker of [`INSTALL_MARKER`].
pub fn is_marker(line: &str) -> bool {
    line.contains(INSTALL_MARKER)
}

/// The kernel log after its last install marker (the whole log when there is none). A boot starts a new log, so the start of the log is the
/// other marker: lines of an earlier boot are never in it.
pub fn after_last_marker(log: &str) -> &str {
    let mut start = 0;
    let mut at = 0;
    for l in log.split_inclusive('\n') {
        at += l.len();
        if is_marker(l) {
            start = at;
        }
    }
    &log[start..]
}

/// Where a missing file comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The pinned linux-firmware release has it: the Hardware firmware item fetches it at the person's click.
    LinuxFirmware,
    /// A GSP file of NVIDIA's own driver package of this version: it comes with "NVIDIA GPU driver (CUDA)".
    NvidiaDriver { version: String },
    /// Nothing IYAKKI knows of carries it.
    Unknown,
}

/// One file the kernel asked for and still cannot load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub name: String,
    /// The driver that asked (`nvidia`, `iwlwifi`), empty when the line did not say.
    pub driver: String,
    pub source: Source,
    /// The file is on this computer (NVIDIA's package was staged by an earlier click) but not where the kernel looks.
    pub staged_at: Option<PathBuf>,
}

/// The driver version of a GSP file of NVIDIA's own package: `nvidia/595.99.02/gsp_ga10x.bin` gives `595.99.02`. The GSP files nouveau
/// loads (`nvidia/ad102/gsp/gsp-535.113.01.bin`) are files of linux-firmware and give `None`.
pub fn nvidia_driver_version(name: &str) -> Option<&str> {
    let mut parts = name.split('/');
    let (Some("nvidia"), Some(version), Some(file), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
    let version_like = !version.is_empty() && version.contains('.') && version.bytes().all(|b| b.is_ascii_digit() || b == b'.') && version.as_bytes()[0].is_ascii_digit();
    (version_like && file.starts_with("gsp_") && file.ends_with(".bin")).then_some(version)
}

/// The folders the kernel searches for a firmware file, in its order: the `firmware_class` path when one is set (`param` is the text of
/// `/sys/module/firmware_class/parameters/path`), then `lib/firmware/updates` and `lib/firmware` under `root`.
pub fn search_dirs(root: &Path, param: &str) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let custom = param.trim();
    if !custom.is_empty() {
        // the path is as the kernel sees it; under a root that is not `/` (tests) a path that is already inside the root is taken as it is
        let c = Path::new(custom);
        v.push(if c.starts_with(root) { c.to_path_buf() } else { root.join(custom.trim_start_matches('/')) });
    }
    v.push(root.join("lib/firmware/updates"));
    v.push(root.join("lib/firmware"));
    v
}

/// The same for the running system.
pub fn search_dirs_now(root: &Path) -> Vec<PathBuf> {
    search_dirs(root, &std::fs::read_to_string(root.join("sys/module/firmware_class/parameters/path")).unwrap_or_default())
}

/// Whether the kernel would find `name` in one of `dirs` (as it is, or compressed as `.zst` or `.xz`).
pub fn loadable(name: &str, dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|d| ["", ".zst", ".xz"].iter().any(|ext| d.join(format!("{name}{ext}")).is_file()))
}

/// Whether the kernel would find any version of a family (`iwlwifi-cc-a0-*.ucode`: one `*` in the file name) in one of `dirs`. A driver
/// that tries the newest version first prints a failed line for each one it does not find and none for the one it loads, so the log alone
/// cannot tell that the family is served.
pub fn family_loadable(pattern: &str, dirs: &[PathBuf]) -> bool {
    let (dir, file) = pattern.rsplit_once('/').unwrap_or(("", pattern));
    let Some((head, tail)) = file.split_once('*') else { return loadable(pattern, dirs) };
    dirs.iter().any(|d| {
        std::fs::read_dir(if dir.is_empty() { d.clone() } else { d.join(dir) }).into_iter().flatten().flatten().any(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let n = n.strip_suffix(".zst").or_else(|| n.strip_suffix(".xz")).unwrap_or(&n);
            n.len() >= head.len() + tail.len() && n.starts_with(head) && n.ends_with(tail)
        })
    })
}

/// The files of `asked` (name, driver; from the kernel log) that the kernel still cannot load, each with its source.
/// `in_release` says whether the pinned linux-firmware release has the name; `nvidia_stage` gives the firmware folder of NVIDIA's staged
/// package for a driver version (`<data>/gpu/nvidia/<version>/stage/firmware`).
pub fn gaps(asked: &[(String, String)], dirs: &[PathBuf], in_release: &dyn Fn(&str) -> bool, nvidia_stage: &dyn Fn(&str) -> PathBuf) -> Vec<Gap> {
    let mut out: Vec<Gap> = Vec::new();
    for (name, driver) in asked {
        if out.iter().any(|g| &g.name == name) || loadable(name, dirs) {
            continue;
        }
        let (source, staged_at) = match nvidia_driver_version(name) {
            Some(v) => {
                let at = nvidia_stage(v).join(name);
                (Source::NvidiaDriver { version: v.to_string() }, at.is_file().then_some(at))
            }
            None if in_release(name) => (Source::LinuxFirmware, None),
            None => (Source::Unknown, None),
        };
        out.push(Gap { name: name.clone(), driver: driver.clone(), source, staged_at });
    }
    out
}

impl Gap {
    /// The Store's Setup item whose Install puts the file in place (`None`: no known source).
    pub fn store_item(&self) -> Option<&'static str> {
        match self.source {
            Source::LinuxFirmware => Some(HARDWARE_ITEM),
            Source::NvidiaDriver { .. } => Some(NVIDIA_ITEM),
            Source::Unknown => None,
        }
    }

    /// The file is for a graphics card.
    pub fn is_gpu(&self) -> bool {
        matches!(self.source, Source::NvidiaDriver { .. }) || crate::fwextra::GPU_DRIVERS.contains(&self.driver.as_str())
    }

    /// One plain sentence: what is missing and the click that gets it.
    pub fn sentence(&self) -> String {
        match (&self.source, &self.staged_at) {
            (Source::NvidiaDriver { .. }, Some(_)) => format!(
                "GPU firmware {} is on this computer but the kernel is not looking in its folder (the {NVIDIA_TITLE} install did not finish, or the computer was restarted before it did): open Store, Setup, {NVIDIA_TITLE} and press Install; nothing is downloaded again",
                self.name
            ),
            (Source::NvidiaDriver { .. }, None) => format!(
                "GPU firmware {} missing: it comes with NVIDIA's own driver package, not with IYAKKI; install it from Store, Setup, {NVIDIA_TITLE} (downloaded from NVIDIA at your click)",
                self.name
            ),
            (Source::LinuxFirmware, _) => format!("{}firmware {} missing: install it from Store, Setup, {HARDWARE_TITLE} (downloaded from linux-firmware at your click)", if self.is_gpu() { "GPU " } else { "" }, self.name),
            (Source::Unknown, _) => format!("{}firmware {} missing: neither linux-firmware {} nor a Store item carries it", if self.is_gpu() { "GPU " } else { "" }, self.name, crate::fwextra::TAG),
        }
    }
}

/// The line the Hardware firmware list prints for a name the pinned linux-firmware release does not have.
pub fn not_in_release_line(name: &str) -> String {
    match nvidia_driver_version(name) {
        Some(_) => format!("not in linux-firmware {}: {name}. It comes with NVIDIA's own driver package: Store, Setup, {NVIDIA_TITLE} (item {NVIDIA_ITEM}; downloaded from NVIDIA at your click)", crate::fwextra::TAG),
        None => format!("not in linux-firmware {}: {name} (nothing to download for it)", crate::fwextra::TAG),
    }
}

/// The last line of the Hardware firmware list when nothing of the release is to be installed: it must not say "no missing firmware"
/// while the list above names files that come from elsewhere.
pub fn nothing_from_release_line(unknown: &[String]) -> String {
    if unknown.is_empty() {
        return "No missing firmware file was found in the kernel log.".to_string();
    }
    let elsewhere = unknown.iter().filter(|n| nvidia_driver_version(n).is_some()).count();
    if elsewhere == unknown.len() {
        format!("Nothing to install from linux-firmware. {} firmware file(s) the kernel asked for come with another Store item (listed above).", unknown.len())
    } else {
        format!("Nothing to install from linux-firmware. {} firmware file(s) the kernel asked for are not in it (listed above).", unknown.len())
    }
}

#[cfg(test)]
#[path = "fwneed_tests.rs"]
mod tests;
