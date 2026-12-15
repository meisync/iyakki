//! "Install to this computer": copy IYAKKI from the stick it is running from onto an internal disk.
//!
//! The installed disk has the layout `iyakki-usb --install` makes, in one of two flavours (`--table auto|gpt|mbr`):
//!
//! * **MBR**: boot code in sector 0, GRUB's core image in the gap, partition 1 (FAT32 "IYAKKI-BOOT", type EF: GRUB for UEFI,
//!   the kernel and the initramfs), partition 2 filling the rest up to 2 TiB. 512-byte sectors only.
//! * **GPT** ([`crate::gpt_install`]): protective MBR with GRUB's boot code, a BIOS boot partition, an EFI System Partition
//!   "IYAKKI-BOOT" and the data partition "IYAKKI-DATA" filling the rest of the disk, primary and backup tables. Any size, 512 or
//!   4096-byte sectors.
//!
//! The data partition is marked "format me" (the first boot makes it the IYAKKI-DATA volume). The choices made in the
//! installer (zram, swap file, host name) travel inside that marked partition and become `system.conf` on the first boot.
//! Whole-disk erase only; "install next to another system" and data encryption are planned.
//!
//! Everything before [`execute`] is pure (it works on [`DiskInfo`] values), so the plan, the refusals and the layout are
//! tested without a disk; [`execute`] with `dry_run` writes nothing.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use sha2::{Digest, Sha256};

use crate::drives::{self, Drive, Verdict};
use crate::ui::human_size;
use crate::gpt_install::{self, GptLayout};
pub use crate::gpt_install::{booted_uefi, resolve_table, TableChoice, TableKind};
use crate::writer::{self, InstallLayout, Phase, Progress, BLOCK, MIN_DATA_SECTORS};
use iyakki_storage::gpt as gptfmt;

/// The smallest disk we install on, and the size from which it is comfortable.
pub const MIN_DISK: u64 = 4_000_000_000;
pub const COMFORTABLE_DISK: u64 = 16_000_000_000;
/// MBR sector counts are 32 bit: the data partition ends at 2 TiB.
pub const MBR_LIMIT: u64 = 2 * 1024 * 1024 * 1024 * 1024;
pub const MIB: u64 = 1024 * 1024;

/// The questions the installer asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    /// `auto`, `off`, `4G`, `50%`, `4G,zstd` (same syntax as `iyakki.zram=`).
    pub zram: String,
    /// `off` or a size.
    pub swapfile: String,
    pub hostname: Option<String>,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices { zram: "auto".into(), swapfile: "off".into(), hostname: None }
    }
}

pub fn valid_hostname(h: &str) -> bool {
    !h.is_empty() && h.len() <= 63 && !h.starts_with('-') && !h.ends_with('-') && h.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Choices {
    pub fn validate(&self) -> Result<(), String> {
        if iyakki_zram::config::parse_zram_value(&self.zram).is_none() {
            return Err(format!("zram: \"{}\" is not auto, off, a size like 4G, or a percentage like 50%", self.zram));
        }
        if !matches!(self.swapfile.as_str(), "off" | "0") && iyakki_zram::config::parse_bytes(&self.swapfile).is_none() {
            return Err(format!("swap file: \"{}\" is not off or a size like 2G", self.swapfile));
        }
        if let Some(h) = &self.hostname {
            if !valid_hostname(h) {
                return Err(format!("host name \"{h}\": use lower-case letters, digits and '-' (up to 63 characters)"));
            }
        }
        Ok(())
    }

    /// The `system.conf` text the first boot starts from.
    pub fn conf_text(&self) -> String {
        let mut s = format!("# written by the IYAKKI installer\nzram={}\nswapfile={}\n", self.zram, self.swapfile);
        if let Some(h) = &self.hostname {
            s.push_str(&format!("hostname={h}\n"));
        }
        s
    }
}

/// A disk with everything the installer shows and decides on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskInfo {
    pub drive: Drive,
    pub serial: String,
    pub logical_sector: u32,
    /// (name, bytes, what is on it when known)
    pub partitions: Vec<(String, u64, String)>,
    /// The disk already carries a GUID partition table.
    pub gpt: bool,
    /// What the table on the disk is, for the confirmation: "GPT", "MBR", "none" (empty when not looked at yet), with
    /// damage noted ("GPT, backup table missing").
    pub table: String,
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

/// Disks from `sys` (`/sys`), their nodes under `dev` (`/dev`; tests point both at a made-up machine so nothing real is ever
/// named), `proc_mounts` and `swaps` the text of `/proc/mounts` and `/proc/swaps`.
pub fn list_disks(sys: &Path, dev: &Path, proc_mounts: &str, swaps: &str) -> Vec<DiskInfo> {
    drives::list_linux(sys, proc_mounts, swaps)
        .into_iter()
        .map(|mut drive| {
            drive.path = dev.join(&drive.name).display().to_string();
            let d = sys.join("block").join(&drive.name);
            let serial = ["device/serial", "serial", "device/wwid", "wwid"].iter().map(|f| read(&d.join(f))).find(|s| !s.is_empty()).unwrap_or_default();
            let logical_sector = read(&d.join("queue/logical_block_size")).parse().unwrap_or(512);
            let mut partitions: Vec<(String, u64, String)> = std::fs::read_dir(&d)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().join("partition").exists())
                .map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let sectors: u64 = read(&e.path().join("size")).parse().unwrap_or(0);
                    (n, sectors * 512, String::new())
                })
                .collect();
            partitions.sort_by_key(|p| (p.0.len(), p.0.clone()));
            DiskInfo { drive, serial, logical_sector, partitions, gpt: false, table: String::new() }
        })
        .collect()
}

/// Fill in what is on each partition and what the disk's partition table is (reads the disks; run as root). The table is read with
/// the disk's own sector size: GPT (both copies checked) or MBR, with each partition's type and label.
pub fn probe_contents(disks: &mut [DiskInfo], dev: &Path) {
    for d in disks {
        let node = dev.join(&d.drive.name);
        if let Ok(mut f) = std::fs::File::open(&node) {
            let size = if d.drive.size_bytes > 0 { d.drive.size_bytes } else { f.metadata().map_or(0, |m| m.len()) };
            let info = gptfmt::read_disk_table(&mut f, d.logical_sector, size);
            d.gpt = info.kind == gptfmt::Kind::Gpt;
            d.table = match info.kind {
                gptfmt::Kind::Gpt => "GPT",
                gptfmt::Kind::Mbr => "MBR",
                gptfmt::Kind::None => "none",
            }
            .to_string();
            if !info.notes.is_empty() {
                d.table = format!("{} ({})", d.table, info.notes.join("; "));
            }
            for p in &mut d.partitions {
                p.2 = iyakki_storage::probe(&dev.join(&p.0)).map(|c| c.describe()).unwrap_or_default();
                let number = p.0.strip_prefix(d.drive.name.as_str()).map(|r| r.trim_start_matches('p')).and_then(|r| r.parse::<u32>().ok());
                if let Some(t) = number.and_then(|n| info.parts.iter().find(|x| x.index == n)) {
                    let label = if t.label.is_empty() { String::new() } else { format!(" “{}”", t.label) };
                    p.2 = if p.2.is_empty() { format!("{}{label}", t.type_name) } else { format!("{} · {}{label}", p.2, t.type_name) };
                }
            }
        } else {
            for p in &mut d.partitions {
                p.2 = iyakki_storage::probe(&dev.join(&p.0)).map(|c| c.describe()).unwrap_or_default();
            }
        }
    }
}

/// Name of partition `n` of `disk` (`sda` -> `sda1`; `nvme0n1`, `mmcblk0` -> `nvme0n1p1`).
pub fn partition_name(disk: &str, n: u32) -> String {
    if disk.chars().last().is_some_and(|c| c.is_ascii_digit()) { format!("{disk}p{n}") } else { format!("{disk}{n}") }
}

/// Where the system itself (the root the machine runs) is on the disk the installer copies from (KI-7650). The installer copies the
/// BOOT volume; whether that alone makes a disk that starts depends on this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceSystem {
    /// The boot volume could not be looked into (not FAT32, or not laid out like a PC boot volume: a board card image): nothing is
    /// known and nothing is checked, as before. The reason is shown in the plan.
    Unknown(String),
    /// `boot/initrd` is the full RAM disk: the whole system is inside it, so the copied boot volume starts by itself.
    FullRamDisk { initrd_bytes: u64 },
    /// The small first-stage RAM disk plus the system image on the boot volume (`boot/root.sfs`, or the layers named by
    /// `boot/layers.json`): the copied boot volume starts by itself.
    SeedOnBoot { what: String, bytes: u64 },
    /// The small first-stage RAM disk and NO system on the boot volume: the system is the image `file` on the source's data volume
    /// (found mounted), version `id`. The installer copies it onto the new boot volume as `boot/root.sfs`.
    OnData { file: PathBuf, id: String, bytes: u64 },
    /// The same, but the system is a SET OF LAYERS (`iyakki/layers/current.json` on the source's data volume, F-INST-32). The installer copies the layer
    /// files that are on the data volume onto the new boot volume (`boot/layers/<file>`) and writes the manifest as the seed `boot/layers.json`
    /// (every layer now on the boot volume); layers that are already on the source's boot volume come with it. `bytes` is the size of the files copied.
    LayersOnData { manifest: String, files: Vec<CarriedFile>, bytes: u64 },
    /// The small first-stage RAM disk, no system on the boot volume, and none that can be copied: the reason, in plain words. A disk
    /// installed from this source could not start, so the plan is refused before anything is erased.
    Missing(String),
}

/// One layer file the installer copies from the source's data volume onto the new boot volume (F-INST-32).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedFile {
    /// The layer's name (`base`, `core`, `ui`, a pack).
    pub name: String,
    pub from: PathBuf,
    /// Where it goes on the new boot volume, without a leading slash (`boot/layers/core-<12 hex>.sfs`).
    pub to: String,
    pub bytes: u64,
    /// The SHA-256 the manifest names; the file is read against it before anything is erased and again while it is copied.
    pub sha256: String,
}

/// The seed manifest text (`boot/layers.json`) and the layer files to copy, for the layer set `current` that is on the data volume mounted at `data`;
/// `boot_has(path, size)` says whether the source's own boot volume holds a file (layers that are already there are not copied).
fn layers_system(lead: &str, data: &Path, current: &Path, boot_has: &dyn Fn(&str, u64) -> bool) -> SourceSystem {
    use iyakki_stage1::layers::LayerSet;
    let missing = |why: String| SourceSystem::Missing(format!("{lead}; its system is a set of layers on its data volume ({}), {why}", current.display()));
    let text = match std::fs::read_to_string(current) {
        Ok(t) => t,
        Err(e) => return missing(format!("which cannot be read ({e}).")),
    };
    let mut set = match LayerSet::parse(&text) {
        Ok(s) => s,
        Err(e) => return missing(format!("which is not a usable layer manifest ({e}).")),
    };
    let mut files = Vec::new();
    let mut bytes = 0u64;
    for l in set.layers.iter_mut() {
        if l.volume == "boot" {
            if !boot_has(&l.path, l.size) {
                return missing(format!("but its layer {} ({}) is not on the source's boot volume with the size the manifest names, so the set cannot be copied.", l.name, l.path));
            }
            continue;
        }
        let from = data.join(&l.path);
        match std::fs::metadata(&from) {
            Ok(m) if m.is_file() && m.len() == l.size => {}
            Ok(m) => return missing(format!("but its layer {} ({}) has {} bytes, not the {} the manifest names, so the set cannot be copied.", l.name, from.display(), m.len(), l.size)),
            Err(_) => return missing(format!("but its layer {} ({}) is not there, so the set cannot be copied.", l.name, from.display())),
        }
        let mut magic = [0u8; 4];
        if std::fs::File::open(&from).and_then(|mut f| f.read_exact(&mut magic)).is_err() || &magic != SQUASHFS_MAGIC {
            return missing(format!("but its layer {} ({}) cannot be read as a squashfs image.", l.name, from.display()));
        }
        if l.size >= FAT32_FILE_LIMIT {
            return missing(format!("but its layer {} is {}, too large for a file on the new boot volume (4 GiB).", l.name, human_size(l.size)));
        }
        let to = format!("{}/{}", iyakki_stage1::layers::BOOT_LAYERS_DIR, l.file_name());
        files.push(CarriedFile { name: l.name.clone(), from, to: to.clone(), bytes: l.size, sha256: l.sha256.clone() });
        bytes += l.size;
        l.volume = "boot".into();
        l.path = to;
    }
    if let Err(e) = set.check() {
        return missing(format!("which would not be a usable seed on the new disk ({e})."));
    }
    match serde_json::to_string_pretty(&set) {
        Ok(manifest) => SourceSystem::LayersOnData { manifest, files, bytes },
        Err(e) => missing(format!("whose seed manifest cannot be written ({e}).")),
    }
}

/// A `boot/initrd` of at least this size is the full RAM disk (the whole system, hundreds of MB); the first-stage RAM disk is 2 to 3 MB.
pub const FULL_RAM_DISK_MIN: u64 = 32 * MIB;

#[cfg(test)]
thread_local! {
    /// Tests written before 2026-12-10 use a stand-in of a few KB to 5 MB for the full RAM disk; for them every `boot/initrd` is the full one.
    /// The real-layout tests call [`use_real_ram_disk_sizes`].
    static TEST_FULL_MIN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// For this test thread, tell the full RAM disk from the first-stage one by the real mark ([`FULL_RAM_DISK_MIN`]).
#[cfg(test)]
pub(crate) fn use_real_ram_disk_sizes() {
    TEST_FULL_MIN.with(|c| c.set(FULL_RAM_DISK_MIN));
}

/// What the installer copies from: the boot area of a disk (or template file) made by `iyakki-usb --install`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub path: PathBuf,
    pub sector0: Vec<u8>,
    pub p1_start: u64,
    pub p1_sectors: u64,
    pub p2_start: u64,
    /// MBR, gap and partition 1: this many bytes are copied.
    pub copy_bytes: u64,
    /// A GPT stick keeps GRUB's core image in its BIOS boot partition: (byte offset, length). `None`: the gap after sector 0.
    pub bios: Option<(u64, u64)>,
    /// Where the system itself is (KI-7650).
    pub system: SourceSystem,
}

fn entry(s0: &[u8], i: usize) -> (u8, u8, u64, u64) {
    let e = 446 + 16 * i;
    (s0[e], s0[e + 4], u32::from_le_bytes(s0[e + 8..e + 12].try_into().unwrap()) as u64, u32::from_le_bytes(s0[e + 12..e + 16].try_into().unwrap()) as u64)
}

/// Is `path` (a disk or a template file) an IYAKKI boot area? Checks the MBR layout (the install template) or the GPT layout (a
/// stick made with `--table gpt`), and the FAT label "IYAKKI-BOOT".
pub fn read_source(path: &Path) -> Result<SourceInfo, String> {
    read_source_with(path, &iyakki_storage::read_mounts().unwrap_or_default())
}

fn full_ram_disk_min() -> u64 {
    #[cfg(test)]
    {
        TEST_FULL_MIN.with(|c| c.get())
    }
    #[cfg(not(test))]
    {
        FULL_RAM_DISK_MIN
    }
}

/// The first four bytes of a squashfs image.
pub const SQUASHFS_MAGIC: &[u8; 4] = b"hsqs";
/// A file on a FAT32 volume is smaller than 4 GiB.
pub const FAT32_FILE_LIMIT: u64 = u32::MAX as u64;

/// Where is the system of the boot disk `path` (boot volume at 512-byte sector `p1_start`, data partition number `data_part`)? See
/// [`SourceSystem`]. Follows the first stage's own order (crate iyakki-stage1): layers on the data volume, the root the data volume's
/// pointer names, then the seed on the boot volume.
fn source_system(path: &Path, p1_start: u64, data_part: u32, proc_mounts: &str) -> SourceSystem {
    let Ok(mut f) = std::fs::File::open(path) else { return SourceSystem::Unknown("the source cannot be opened".into()) };
    let mut fat = match crate::fatclone::Fat32::open(&mut f, p1_start * 512) {
        Ok(fat) => fat,
        Err(e) => return SourceSystem::Unknown(e),
    };
    let items = match fat.walk_long() {
        Ok(i) => i,
        Err(e) => return SourceSystem::Unknown(e),
    };
    let size_of = |p: &str| items.iter().find(|i| !i.dir && i.path.eq_ignore_ascii_case(p)).map(|i| i.size as u64);
    let Some(initrd) = size_of("/boot/initrd") else { return SourceSystem::Unknown("its boot volume has no boot/initrd (a board card image)".into()) };
    if let Some(bytes) = size_of("/boot/root.sfs") {
        return SourceSystem::SeedOnBoot { what: "boot/root.sfs".into(), bytes };
    }
    if let Some(bytes) = size_of("/boot/layers.json") {
        return SourceSystem::SeedOnBoot { what: "boot/layers.json".into(), bytes };
    }
    if initrd >= full_ram_disk_min() {
        return SourceSystem::FullRamDisk { initrd_bytes: initrd };
    }
    // the small first-stage RAM disk and no system on the boot volume: the system is on the data volume, if anywhere
    let lead = format!("its boot volume holds only the small start-up RAM disk ({}) and no system image (boot/root.sfs)", human_size(initrd));
    let disk = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let part = partition_name(&disk, data_part);
    let mounted: Vec<PathBuf> = drives::parse_proc_mounts(proc_mounts).into_iter().filter(|(dev, _)| dev.rsplit('/').next() == Some(part.as_str())).map(|(_, mp)| PathBuf::from(mp)).collect();
    let Some(data) = mounted.iter().find(|mp| mp.join("iyakki").is_dir()) else {
        return SourceSystem::Missing(format!("{lead}, and its data volume ({part}) is not mounted on this computer, so the system on it cannot be read. Start IYAKKI from that disk and install from there, or use the full image."));
    };
    let current = data.join("iyakki/layers/current.json");
    if current.exists() {
        return layers_system(&lead, data, &current, &|p, size| items.iter().any(|i| !i.dir && i.size as u64 == size && i.path.trim_start_matches('/').eq_ignore_ascii_case(p)));
    }
    let pointer = std::fs::read_to_string(data.join("iyakki/root/current")).ok();
    let Some(id) = pointer.as_deref().and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).filter(|id| id.len() <= 64 && *id != "." && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))) else {
        return SourceSystem::Missing(format!("{lead}, and its data volume names no system either (iyakki/root/current is missing or unreadable at {}).", data.display()));
    };
    let base = data.join("iyakki/root").join(id);
    let file = base.join("root.sfs");
    match std::fs::metadata(&file) {
        Ok(m) if m.is_file() => {
            let mut magic = [0u8; 4];
            if std::fs::File::open(&file).and_then(|mut f| f.read_exact(&mut magic)).is_err() || &magic != SQUASHFS_MAGIC {
                return SourceSystem::Missing(format!("{lead}; the system image on its data volume ({}) cannot be read as a squashfs image.", file.display()));
            }
            if m.len() >= FAT32_FILE_LIMIT {
                return SourceSystem::Missing(format!("{lead}; the system image on its data volume ({}) is {}, too large for a file on the new boot volume (4 GiB).", file.display(), human_size(m.len())));
            }
            SourceSystem::OnData { file, id: id.to_string(), bytes: m.len() }
        }
        _ if base.join("tree").is_dir() => SourceSystem::Missing(format!("{lead}; its system (version {id}) is an extracted folder on the data volume, not an image, and copying an extracted system to a new disk is not done yet (planned). Use the full image.")),
        _ => SourceSystem::Missing(format!("{lead}; iyakki/root/current on its data volume names version {id}, but {} is not there.", file.display())),
    }
}

/// [`read_source`] with the text of `/proc/mounts` given: where the source's data volume is mounted, when the system has to be
/// found there (see [`SourceSystem`]).
pub fn read_source_with(path: &Path, proc_mounts: &str) -> Result<SourceInfo, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut s0 = vec![0u8; 512];
    f.read_exact(&mut s0).map_err(|e| format!("{}: {e}", path.display()))?;
    if s0[510..512] != [0x55, 0xAA] {
        return Err(format!("{} has no partition table", path.display()));
    }
    let (_, t1, mut p1_start, mut p1_sectors) = entry(&s0, 0);
    let (_, t2, mut p2_start, _) = entry(&s0, 1);
    let mut bios = None;
    let mut data_part = 2u32;
    if (0..4).any(|i| s0[446 + 16 * i + 4] == 0xEE) {
        // a GPT stick: the boot volume, the data partition and GRUB's BIOS boot partition by their names
        let size = f.seek(SeekFrom::End(0)).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut found = None;
        for ss in [512u32, 4096] {
            if let Ok(p) = gptfmt::read_gpt(&mut f, ss, size / ss as u64) {
                found = Some((ss as u64, p.table));
                break;
            }
        }
        let (ss, t) = found.ok_or_else(|| format!("{} is not an IYAKKI boot disk (the GPT cannot be read)", path.display()))?;
        let by = |name: &str| t.entries.iter().find(|e| e.name == name);
        let (Some(boot), Some(data)) = (by(crate::gpt_install::NAME_BOOT), by(crate::gpt_install::NAME_DATA)) else {
            return Err(format!("{} is not an IYAKKI boot disk (expected partitions named IYAKKI-BOOT and IYAKKI-DATA)", path.display()));
        };
        p1_start = boot.first_lba * ss / 512;
        p1_sectors = boot.sectors() * ss / 512;
        p2_start = data.first_lba * ss / 512;
        data_part = data.index;
        bios = by(crate::gpt_install::NAME_BIOS).filter(|_| ss == 512).map(|b| (b.first_lba * ss, b.sectors() * ss));
    } else if !(t1 == 0xEF || t1 == 0x0C) || t2 != 0x83 || p1_start == 0 || p1_sectors == 0 || p2_start < p1_start + p1_sectors {
        return Err(format!("{} is not an IYAKKI boot disk (expected a FAT boot partition then a data partition)", path.display()));
    }
    let mut bs = vec![0u8; 512];
    f.seek(SeekFrom::Start(p1_start * 512)).and_then(|_| f.read_exact(&mut bs)).map_err(|e| format!("{}: {e}", path.display()))?;
    let label = |o: usize| String::from_utf8_lossy(&bs[o..o + 11]).trim().to_string();
    if bs[510..512] != [0x55, 0xAA] || (label(71) != "IYAKKI-BOOT" && label(43) != "IYAKKI-BOOT") {
        return Err(format!("{}: the first partition is not the IYAKKI-BOOT volume", path.display()));
    }
    drop(f);
    let system = source_system(path, p1_start, data_part, proc_mounts);
    Ok(SourceInfo { path: path.into(), sector0: s0, p1_start, p1_sectors, p2_start, copy_bytes: (p1_start + p1_sectors) * 512, bios, system })
}

/// The certificate a Secure Boot image carries on its boot partition (`dist/buildroot/secureboot.sh`, `docs/SECURE-BOOT.md`).
pub const MOK_CERT_PATH: &str = "/EFI/IYAKKI/iyakki-mok.cer";

/// Does the template's boot partition hold the Secure Boot certificate (is it a signed image)? A template that cannot be read as
/// FAT32 answers no.
pub fn is_secure_boot_image(source: &SourceInfo) -> bool {
    let Ok(mut f) = std::fs::File::open(&source.path) else { return false };
    let Ok(mut fat) = crate::fatclone::Fat32::open(&mut f, source.p1_start * 512) else { return false };
    fat.walk().map(|items| has_mok_cert(items.iter().map(|i| i.path.as_str()))).unwrap_or(false)
}

fn has_mok_cert<'a>(mut paths: impl Iterator<Item = &'a str>) -> bool {
    paths.any(|p| p.eq_ignore_ascii_case(MOK_CERT_PATH))
}

/// What the person is told when the image is signed: Secure Boot works, after a one-time key enrolment.
pub const SECURE_BOOT_NOTE: &str = "this IYAKKI image is signed for Secure Boot. With Secure Boot on, the first start shows a blue key screen: choose \"Enroll key from disk\", EFI, IYAKKI, iyakki-mok.cer, Continue, Yes, Reboot (once per computer; docs/SECURE-BOOT.md). With Secure Boot off nothing is needed.";

/// The boot disk to copy from: not the target, an IYAKKI boot disk; the removable one when several.
pub fn find_source(disks: &[DiskInfo], dev: &Path, not: Option<&str>) -> Result<SourceInfo, String> {
    let mut found: Vec<(&DiskInfo, SourceInfo)> = disks.iter().filter(|d| Some(d.drive.name.as_str()) != not).filter_map(|d| read_source(&dev.join(&d.drive.name)).ok().map(|s| (d, s))).collect();
    if found.len() > 1 {
        found.sort_by_key(|(d, _)| !(d.drive.usb || d.drive.removable));
        if found[0].0.drive.usb || found[0].0.drive.removable {
            found.truncate(1);
        }
    }
    match found.len() {
        0 => Err("no IYAKKI boot disk found to copy from. Run this from an IYAKKI USB stick made with `iyakki-usb --install`, or name a template with --template FILE".into()),
        1 => Ok(found.remove(0).1),
        _ => Err(format!("several IYAKKI boot disks found ({}); name the one to copy from with --source", found.iter().map(|(d, _)| d.drive.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// The new boot sector: the source's, with partition 2 grown to fill `device_bytes` (1 MiB aligned) and a fresh signature.
pub fn patch_mbr(sector0: &mut [u8], device_bytes: u64, signature: [u8; 4]) -> Result<InstallLayout, String> {
    if sector0.len() < 512 || sector0[510..512] != [0x55, 0xAA] {
        return Err("not a boot sector".into());
    }
    let (_, t2, start, _) = entry(sector0, 1);
    if t2 != 0x83 {
        return Err("the second partition is not a data partition".into());
    }
    let total = device_bytes / 512;
    if total <= start + MIN_DATA_SECTORS {
        return Err("this disk is too small".into());
    }
    let max = 0xFFFF_FFFFu64 - start;
    let sectors = ((total - start).min(max) / 2048) * 2048;
    let e = 446 + 16;
    sector0[e + 12..e + 16].copy_from_slice(&(sectors as u32).to_le_bytes());
    sector0[e + 1..e + 4].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
    sector0[e + 5..e + 8].copy_from_slice(&[0xFE, 0xFF, 0xFF]);
    sector0[440..444].copy_from_slice(&signature);
    Ok(InstallLayout { data_start: start, data_sectors: sectors })
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub target: DiskInfo,
    pub source: SourceInfo,
    /// Where the data partition goes, in 512-byte sectors (either table).
    pub layout: InstallLayout,
    pub choices: Choices,
    pub steps: Vec<String>,
    pub warnings: Vec<String>,
    /// The partition table the disk gets, and why.
    pub table: TableKind,
    pub table_why: String,
    /// The GPT layout (when `table` is GPT).
    pub gpt: Option<GptLayout>,
}

impl Plan {
    /// The planned partitions, one line each.
    pub fn layout_lines(&self) -> Vec<String> {
        match &self.gpt {
            Some(g) => g.lines(),
            None => vec![
                format!("1  IYAKKI-BOOT  {:>9}  FAT32, bootable: GRUB for UEFI, kernel, initial RAM disk (GRUB for legacy BIOS sits before it)", human_size(self.source.p1_sectors * 512)),
                format!("2  IYAKKI-DATA  {:>9}  formatted as ext4 on the first start", human_size(self.layout.data_sectors * 512)),
            ],
        }
    }

    /// What will be on the new disk once the install is done, and what will not (KI-7650): said before anything is erased.
    pub fn holds_lines(&self) -> Vec<String> {
        let src = self.source.path.display();
        let mut v = vec![format!("to start: the boot loader, the kernel and the start-up RAM disk on the boot volume IYAKKI-BOOT, copied from {src}")];
        let record = match &self.source.system {
            SourceSystem::FullRamDisk { initrd_bytes } => {
                v.push(format!("the system: inside the RAM disk boot/initrd ({}), copied from {src} with the boot volume", human_size(*initrd_bytes)));
                true
            }
            SourceSystem::SeedOnBoot { what, bytes } => {
                v.push(format!("the system: {what} ({}) on the boot volume, copied from {src} with the boot volume. It is the system of the image; an update installed later lives on the data volume and is NOT copied", human_size(*bytes)));
                true
            }
            SourceSystem::OnData { file, id, bytes } => {
                v.push(format!("the system: boot/root.sfs on the boot volume, version {id} ({}), copied from {} (the system this computer runs now)", human_size(*bytes), file.display()));
                true
            }
            SourceSystem::LayersOnData { files, bytes, .. } => {
                let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
                v.push(format!("the system: the layers of this computer's system ({}; {} in all) as boot/layers/ on the boot volume, with the seed manifest boot/layers.json, copied from the data volume of {src} (the layer set this computer runs now)", if names.is_empty() { "all already on the boot volume".to_string() } else { names.join(", ") }, human_size(*bytes)));
                true
            }
            SourceSystem::Missing(why) => {
                v.push(format!("NO system: {why}"));
                false
            }
            SourceSystem::Unknown(why) => {
                v.push(format!("the system: not looked into ({why}); the boot volume is copied as it is"));
                false
            }
        };
        v.push(format!("the data partition IYAKKI-DATA ({}): empty, formatted on the first start", human_size(self.layout.data_sectors * 512)));
        if record {
            v.push(format!("the install record {DISK_RECORD}: it names this disk's own data partition, so the disk uses its own data even when another IYAKKI disk is plugged in"));
        }
        v.push("NOT copied: accounts, settings, apps and their data, and anything else on the data volume. The new disk starts as a fresh IYAKKI and asks you to create the first account".to_string());
        v
    }

    /// Everything a person is shown before confirming.
    pub fn render(&self) -> String {
        let d = &self.target.drive;
        let mut s = format!("Install IYAKKI on {} ({}, {}{}), erasing EVERYTHING on it.\n", d.path, human_size(d.size_bytes), d.model, if self.target.serial.is_empty() { String::new() } else { format!(", serial {}", self.target.serial) });
        if !self.target.partitions.is_empty() || !self.target.table.is_empty() {
            s.push_str(&format!("It holds now{}:\n", if self.target.table.is_empty() || self.target.table == "none" { String::new() } else { format!(" (partition table: {})", self.target.table) }));
            for (n, b, what) in &self.target.partitions {
                s.push_str(&format!("  {n:<14} {:>9}  {what}\n", human_size(*b)));
            }
        }
        s.push_str(&format!("\nPartition table: {} ({}){}\n", self.table.label(), self.table_why, if self.target.logical_sector != 512 { format!(", {}-byte sectors", self.target.logical_sector) } else { String::new() }));
        s.push_str("The disk will be partitioned like this:\n");
        for l in self.layout_lines() {
            s.push_str(&format!("  {l}\n"));
        }
        s.push_str("\nWhat the new disk will hold:\n");
        for l in self.holds_lines() {
            s.push_str(&format!("  - {l}\n"));
        }
        s.push_str("\nThe plan:\n");
        for (i, st) in self.steps.iter().enumerate() {
            s.push_str(&format!("  {}. {st}\n", i + 1));
        }
        for w in &self.warnings {
            s.push_str(&format!("\nNote: {w}\n"));
        }
        s
    }
}

/// Plan the installation of `source` on the disk called `target` with the classic MBR layout. Refuses anything unsafe with the
/// reason. (The installer proper uses [`make_plan_with`], where the table is a choice.)
pub fn make_plan(disks: &[DiskInfo], target: &str, source: &SourceInfo, choices: &Choices) -> Result<Plan, String> {
    make_plan_with(disks, target, source, choices, TableChoice::Mbr, false)
}

/// The template is a board card image (a Raspberry Pi card: boot partition of type 0x0C, FAT32 LBA) and not a PC boot disk (type 0xEF).
pub fn is_card_template(source: &SourceInfo) -> bool {
    source.sector0.get(446 + 4) == Some(&0x0C)
}

/// The refusal when a disk made from `source` could not start (KI-7650), said before anything is erased.
pub fn not_startable(source: &SourceInfo, why: &str) -> String {
    format!("A disk installed from {} could not start: {why} Nothing was written.", source.path.display())
}

/// Plan the installation with a partition table `table` (`uefi`: this machine was started through UEFI, which `Auto` takes into
/// account). Refuses anything unsafe with the reason.
pub fn make_plan_with(disks: &[DiskInfo], target: &str, source: &SourceInfo, choices: &Choices, table: TableChoice, uefi: bool) -> Result<Plan, String> {
    choices.validate()?;
    let t = target.trim().trim_start_matches("/dev/");
    let disk = disks.iter().find(|d| d.drive.name == t).ok_or_else(|| format!("{target} is not a disk of this computer (see the list)"))?;
    let d = &disk.drive;
    match drives::verdict(d, &source.path) {
        Verdict::Refused(r) => return Err(format!("{} cannot be used: {r}", d.path)),
        Verdict::Ok | Verdict::Internal => {}
    }
    if let Some((dev, mp)) = d.mounts.first() {
        return Err(format!("{} cannot be used: {dev} is mounted at {mp}. Unmount it first.", d.path));
    }
    if source.path.file_name() == Path::new(&d.path).file_name() {
        return Err(format!("{} is the disk IYAKKI is being copied from", d.path));
    }
    if d.size_bytes < MIN_DISK {
        return Err(format!("{} is only {}: IYAKKI needs at least {} for an install", d.path, human_size(d.size_bytes), human_size(MIN_DISK)));
    }
    // A card image for a board (the Raspberry Pi 5: boot volume in a FAT32 LBA partition, type 0x0C) is laid out with an MBR, as the template
    // has it: the Pi firmware reads the first FAT partition, and a GPT with a BIOS boot partition and GRUB makes no sense for it
    let table = if is_card_template(source) {
        match table {
            TableChoice::Gpt => return Err(format!("{} cannot be used: this image is a board card image (MBR layout); GPT is not offered for it", d.path)),
            _ => TableChoice::Mbr,
        }
    } else {
        table
    };
    // the system itself must end up on the new disk (KI-7650): refuse now, before anything is erased, when it cannot
    let carried = match &source.system {
        SourceSystem::Missing(why) => return Err(not_startable(source, why)),
        SourceSystem::OnData { bytes, .. } | SourceSystem::LayersOnData { bytes, .. } => Some(*bytes),
        _ => None,
    };
    let table = match (carried, table) {
        (Some(_), _) if is_card_template(source) => return Err(not_startable(source, "its system is on its data volume, and carrying it onto a board card image is not done yet (planned). Use the full card image.")),
        (Some(_), TableChoice::Mbr) => return Err(format!("{} cannot be made with the MBR table from {}: the system has to be copied onto the new boot volume (boot/root.sfs), which the installer does with the GPT table only. Choose GPT or Auto. Nothing was written.", d.path, source.path.display())),
        (Some(_), _) => TableChoice::Gpt,
        (None, t) => t,
    };
    let (kind, mut table_why) = resolve_table(table, d.size_bytes, disk.logical_sector, uefi).map_err(|e| format!("{} cannot be used: {e}", d.path))?;
    if carried.is_some() && table_why == "chosen: GPT" {
        table_why = "GPT: the boot volume is built anew to hold the system image, which the installer does with GPT".into();
    }
    let mut warnings = Vec::new();
    if is_secure_boot_image(source) {
        warnings.push(SECURE_BOOT_NOTE.to_string());
    }
    if d.size_bytes < COMFORTABLE_DISK {
        warnings.push(format!("{} is small; 16 GB or more is comfortable.", human_size(d.size_bytes)));
    }
    let (layout, gpt) = match kind {
        TableKind::Mbr => {
            let mut sector0 = source.sector0.clone();
            let layout = patch_mbr(&mut sector0, d.size_bytes, [0, 0, 0, 0])?;
            if layout.data_start + layout.data_sectors < d.size_bytes / 512 - 4096 {
                warnings.push("this disk is larger than 2 TiB; only the first 2 TiB are used (the MBR partition table cannot address more). Choose GPT to use it all.".to_string());
            }
            (layout, None)
        }
        TableKind::Gpt => {
            let g = match carried {
                Some(bytes) => GptLayout::carrying(d.size_bytes, disk.logical_sector, source.p1_sectors * 512, bytes),
                None => GptLayout::new(d.size_bytes, disk.logical_sector, source.p1_sectors * 512),
            }
            .map_err(|e| format!("{} cannot be used: {e}", d.path))?;
            if g.sector_size != 512 {
                warnings.push(format!("this disk has {}-byte sectors: it starts through UEFI only (legacy BIOS boot is not supported there), and the boot volume is rebuilt for 4096-byte sectors.", g.sector_size));
            }
            (g.data_layout(), Some(g))
        }
    };
    if disk.gpt {
        warnings.push("the disk has a GPT partition table; it is replaced.".into());
    } else if disk.table.starts_with("MBR") {
        warnings.push("the disk has an MBR partition table; it is replaced.".into());
    }
    if !(d.usb || d.removable) {
        warnings.push("this is an internal disk. Other systems on it (Windows, Linux, macOS) will be gone; there is no \"install next to\" mode yet (planned).".into());
    }
    let boot_bytes = gpt.as_ref().map_or(source.p1_sectors * 512, |g| g.bytes(g.esp.1));
    let tables = match kind {
        TableKind::Mbr => "the partition table (sector 0) last".to_string(),
        TableKind::Gpt => "the backup GPT first, the primary GPT (protective MBR, entries, header) last".to_string(),
    };
    let mut steps = vec![
        match kind {
            TableKind::Mbr => format!("write the boot area ({} MB: boot code, GRUB, partition 1 \"IYAKKI-BOOT\" FAT32 {}) copied from {}", source.copy_bytes / 1_000_000, human_size(boot_bytes), source.path.display()),
            TableKind::Gpt => format!("write GRUB into the BIOS boot partition and the boot volume \"IYAKKI-BOOT\" (FAT32, {}{}) from {}", human_size(boot_bytes), if carried.is_some() { ", built anew to hold the system image" } else if gpt.as_ref().is_some_and(|g| g.esp_rebuilt) { ", rebuilt for 4096-byte sectors" } else { "" }, source.path.display()),
        },
        format!("create the data partition \"IYAKKI-DATA\" ({}), formatted on the first boot", human_size(layout.data_sectors * 512)),
        format!("save your choices for the first boot: zram {}, swap file {}{}", choices.zram, choices.swapfile, choices.hostname.as_ref().map_or(String::new(), |h| format!(", host name {h}"))),
        format!("wipe the old partition tables and the end of the disk; write {tables}"),
        "read everything back and compare checksums".to_string() + if kind == TableKind::Gpt { "; check both GPT copies (CRC32, locations)" } else { "" },
        "the first account is created on the first start, as always".to_string(),
    ];
    if let SourceSystem::OnData { file, id, bytes } = &source.system {
        steps.insert(1, format!("copy the system image (version {id}, {}) from {} onto the new boot volume as boot/root.sfs", human_size(*bytes), file.display()));
    }
    if let SourceSystem::LayersOnData { files, bytes, .. } = &source.system {
        steps.insert(1, format!("copy the {} layer file(s) of the system ({}) from the data volume of {} onto the new boot volume as boot/layers/, check each against the checksum its manifest names, and write the seed manifest boot/layers.json", files.len(), human_size(*bytes), source.path.display()));
    }
    if !matches!(source.system, SourceSystem::Unknown(_)) {
        let at = steps.len() - 1;
        steps.insert(at, format!("write the install record {DISK_RECORD} and run the self-check: read the new disk back the way its first start will (partition table, start files, the system and its checksum, the install record, the data partition's marker) and fail loudly if anything is missing"));
    }
    Ok(Plan { target: disk.clone(), source: source.clone(), layout, choices: choices.clone(), steps, warnings, table: kind, table_why, gpt })
}

/// The GPT plan for a drive `iyakki-usb --install` has already vetted (it checks mounts, swap and the rest itself and takes
/// sticks smaller than the installer's 4 GB minimum): no refusals of its own beyond "does it fit".
pub fn plan_stick_gpt(drive: &Drive, sector: u32, source: &SourceInfo, why: &str) -> Result<Plan, String> {
    let g = match &source.system {
        SourceSystem::Missing(reason) => return Err(not_startable(source, reason)),
        SourceSystem::OnData { bytes, .. } | SourceSystem::LayersOnData { bytes, .. } => GptLayout::carrying(drive.size_bytes, sector, source.p1_sectors * 512, *bytes),
        _ => GptLayout::new(drive.size_bytes, sector, source.p1_sectors * 512),
    }
    .map_err(|e| format!("{}: {e}", drive.path))?;
    let disk = DiskInfo { drive: drive.clone(), serial: String::new(), logical_sector: sector, partitions: vec![], gpt: false, table: String::new() };
    Ok(Plan {
        target: disk,
        source: source.clone(),
        layout: g.data_layout(),
        choices: Choices::default(),
        steps: vec![],
        warnings: vec![],
        table: TableKind::Gpt,
        table_why: why.to_string(),
        gpt: Some(g),
    })
}

/// The typed confirmations: the drive name, then its size as shown ("238.5 GB", spaces and case do not matter).
pub fn confirmation_ok(name_line: &str, size_line: &str, d: &Drive) -> bool {
    let norm = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let n = name_line.trim();
    !n.is_empty() && (n == d.name || n == d.path) && norm(size_line) == norm(&human_size(d.size_bytes))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallReport {
    pub written: u64,
    pub head_sha256: String,
    pub dry_run: bool,
    /// What the self-check read back from the new disk after writing it (one line each); empty for a dry run.
    pub checks: Vec<String>,
}

impl InstallReport {
    /// One line for the person: what the self-check read back.
    pub fn checks_line(&self) -> String {
        if self.checks.is_empty() { String::new() } else { format!("Self-check passed, read back from the new disk: {}.", self.checks.join("; ")) }
    }
}

/// The install record on the new boot volume (owner guidance 2026-12-10): which partition of THIS disk is its data volume and where
/// its system is, so the first stage does not have to guess (it reads it after mounting the boot volume; crate iyakki-stage1,
/// `DiskRecord`). The same path and first line as there (a test holds the two together).
pub const DISK_RECORD: &str = "boot/iyakki-disk.txt";
pub const DISK_RECORD_MAGIC: &str = "iyakki-disk-record 1";

/// The record's text. `data_partuuid`: lower case, as the kernel shows it. `system`: (path on the boot volume, bytes, SHA-256 and
/// version when the installer copied the image itself).
pub fn disk_record_text(data_partuuid: &str, data_partition: u32, system: Option<(&str, u64, Option<&str>, Option<&str>)>) -> String {
    let mut t = format!("{DISK_RECORD_MAGIC}\ndata-partuuid={data_partuuid}\ndata-partition={data_partition}\ndata-label={}\n", gpt_install::NAME_DATA);
    if let Some((path, bytes, sha, id)) = system {
        t.push_str(&format!("system={path}\nsystem-bytes={bytes}\n"));
        if let Some(sha) = sha {
            t.push_str(&format!("system-sha256={sha}\n"));
        }
        if let Some(id) = id {
            t.push_str(&format!("system-id={id}\n"));
        }
    }
    t.push_str("# Written by the IYAKKI installer. The first stage of the start reads this file: the data volume of this disk is the\n# partition named here, never a volume of another disk.\n");
    t
}

/// Shown before the plan when a disk already holds a completed install. Information only: it never blocks a new install (reinstalling
/// from the same stick, or installing next to an existing install, is normal; the wizard asks for typed confirmations anyway).
pub const EARLIER_INSTALL_NOTE: &str = "This computer already has IYAKKI from an earlier install.";

/// True when the record text is an IYAKKI install record whose data partition is one of the partitions (GUIDs, any case) of the same disk.
pub fn record_names_own_data(text: &str, partition_guids: &[String]) -> bool {
    if !text.starts_with(DISK_RECORD_MAGIC) {
        return false;
    }
    let named = record_value(text, "data-partuuid").unwrap_or("");
    !named.is_empty() && partition_guids.iter().any(|g| g.eq_ignore_ascii_case(named))
}

/// Does the disk at `path` (a device or an image file) hold a completed IYAKKI install: a GPT with a boot volume of IYAKKI's name whose
/// `boot/iyakki-disk.txt` names this disk's own data partition. Read only; anything unreadable is "no" (the installer then goes on as before).
pub fn disk_holds_completed_install(path: &Path, sector: u32, total_sectors: u64) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let Ok(parsed) = gptfmt::read_gpt(&mut f, sector, total_sectors) else { return false };
    let Some(boot) = parsed.table.entries.iter().find(|e| e.name == gpt_install::NAME_BOOT) else { return false };
    let guids: Vec<String> = parsed.table.entries.iter().map(|e| gptfmt::guid_to_string(&e.guid)).collect();
    let Ok(mut fat) = crate::fatclone::Fat32::open(&mut f, boot.first_lba * sector as u64) else { return false };
    let Ok(items) = fat.walk_long() else { return false };
    let Some(rec) = items.iter().find(|i| !i.dir && i.path.eq_ignore_ascii_case(&format!("/{DISK_RECORD}"))) else { return false };
    let Ok(bytes) = fat.read_file(rec) else { return false };
    record_names_own_data(&String::from_utf8_lossy(&bytes), &guids)
}

/// The value of `key=` in a record's text.
fn record_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().map(str::trim).filter(|l| !l.starts_with('#')).find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')).map(str::trim))
}

/// Where the system is on the new boot volume, for the record: (path, bytes, version).
fn record_system(system: &SourceSystem) -> Option<(String, u64, Option<String>)> {
    match system {
        SourceSystem::FullRamDisk { initrd_bytes } => Some(("boot/initrd".into(), *initrd_bytes, None)),
        SourceSystem::SeedOnBoot { what, bytes } => Some((what.clone(), *bytes, None)),
        SourceSystem::OnData { id, bytes, .. } => Some(("boot/root.sfs".into(), *bytes, Some(id.clone()))),
        SourceSystem::LayersOnData { manifest, .. } => Some(("boot/layers.json".into(), manifest.len() as u64, None)),
        SourceSystem::Unknown(_) | SourceSystem::Missing(_) => None,
    }
}

/// Write the install record into the boot volume at `boot_off` (`boot_len` bytes) of the open disk `dst`, replacing one the copy
/// brought along from the source (which names the SOURCE's data partition).
pub(crate) fn write_disk_record(dst: &std::fs::File, boot_off: u64, boot_len: u64, text: &str) -> Result<(), String> {
    let mut w = crate::fatwrite::Fat32Rw::open(dst, boot_off, boot_len)?;
    let (dir, _) = w.mkdir_p(&["boot"])?;
    let name = DISK_RECORD.rsplit('/').next().unwrap_or(DISK_RECORD);
    let bytes = text.as_bytes();
    if w.find(dir, name)?.is_some() {
        w.replace_file(dir, name, bytes.len() as u64, &mut &bytes[..], &mut |_| {})?;
    } else {
        w.create_file(dir, name, bytes.len() as u64, &mut &bytes[..], &mut |_| {})?;
    }
    w.flush()?;
    w.write_fsinfo()
}

/// Can the install record be added to the boot volume once it is copied as it is? The installer's FAT writer needs the volume marked
/// FAT32 (every formatter IYAKKI images are made with does that) and a little free room. `Err`: why not, in plain words.
pub(crate) fn record_fits_copied_volume(src: &SourceInfo) -> Result<(), String> {
    let mut input = std::fs::File::open(&src.path).map_err(|e| format!("{}: {e}", src.path.display()))?;
    let mut type_text = [0u8; 8];
    input.seek(SeekFrom::Start(src.p1_start * 512 + 82)).and_then(|_| input.read_exact(&mut type_text)).map_err(|e| format!("{}: {e}", src.path.display()))?;
    let vol = crate::fatclone::Fat32::open(&mut input, src.p1_start * 512)?;
    if &type_text[..5] != b"FAT32" {
        return Err("the boot volume is not marked FAT32".into());
    }
    if vol.free_bytes() < 4 * vol.cluster_bytes() + 8192 {
        return Err("the boot volume has no free room".into());
    }
    Ok(())
}

/// Does this plan put the install record on the new boot volume? `Err`: no, and why (said in the self-check's lines).
pub(crate) fn record_planned(plan: &Plan) -> Result<(), String> {
    match &plan.source.system {
        SourceSystem::Unknown(why) => Err(format!("the boot volume was not looked into: {why}")),
        SourceSystem::Missing(_) => Err("there is no system".into()),
        _ if plan.gpt.as_ref().is_some_and(|g| g.esp_rebuilt) => Ok(()),
        _ => record_fits_copied_volume(&plan.source),
    }
}

/// The SHA-256 of a file, read in blocks.
pub(crate) fn sha256_of_file(p: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Build the new boot volume once without writing it: everything of the source's boot volume and the carried system (`bytes`) must fit.
fn preflight_fits(plan: &Plan, g: &GptLayout, bytes: u64) -> Result<(), String> {
    let src = &plan.source;
    let nothing = |why: String| format!("{why} Nothing was written.");
    let mut input = std::fs::File::open(&src.path).map_err(|e| nothing(format!("{}: {e}.", src.path.display())))?;
    let mut vol = crate::fatclone::Fat32::open(&mut input, src.p1_start * 512).map_err(|e| nothing(format!("{e}.")))?;
    let mut editor = crate::leanstrip::LeanFree { own_root: true, ..crate::leanstrip::LeanFree::new() };
    let made = crate::fatclone::clone_to_geom(&mut vol, g.sector_size, 4096 / g.sector_size, g.bytes(g.esp.1), gpt_install::NAME_BOOT, 1, &mut editor, &mut |_| Ok(())).map_err(|e| nothing(format!("The new boot volume cannot be built: {e}.")))?;
    let free = (made.total_clusters as u64).saturating_sub(made.used_clusters as u64) * 4096;
    if free < bytes + 4 * MIB {
        return Err(nothing(format!("The new boot volume would have {} free, not enough for the system ({}).", human_size(free), human_size(bytes))));
    }
    Ok(())
}

/// Everything that can be found out before the first byte is written (KI-7650): a refusal here leaves the target untouched.
fn preflight(plan: &Plan) -> Result<(), String> {
    let src = &plan.source;
    let nothing = |why: String| format!("{why} Nothing was written.");
    match &src.system {
        SourceSystem::Unknown(_) => return Ok(()),
        SourceSystem::Missing(why) => return Err(not_startable(src, why)),
        SourceSystem::OnData { file, bytes, .. } => {
            let Some(g) = plan.gpt.as_ref().filter(|g| g.esp_rebuilt && plan.table == TableKind::Gpt) else {
                return Err(nothing(format!("The system of {} is on its data volume and this plan does not copy it onto the new disk (it needs the GPT layout with a boot volume built anew).", src.path.display())));
            };
            let mut magic = [0u8; 4];
            let len = std::fs::metadata(file).map(|m| m.len()).map_err(|e| nothing(format!("The system image {} cannot be read any more: {e}.", file.display())))?;
            if len != *bytes || std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut magic)).is_err() || &magic != SQUASHFS_MAGIC {
                return Err(nothing(format!("The system image {} changed since the plan was made ({len} bytes now, {bytes} then).", file.display())));
            }
            preflight_fits(plan, g, *bytes)?;
        }
        SourceSystem::LayersOnData { files, bytes, manifest } => {
            let Some(g) = plan.gpt.as_ref().filter(|g| g.esp_rebuilt && plan.table == TableKind::Gpt) else {
                return Err(nothing(format!("The system of {} is a set of layers on its data volume and this plan does not copy it onto the new disk (it needs the GPT layout with a boot volume built anew).", src.path.display())));
            };
            // every layer file is read now against the checksum its manifest names: a changed or damaged file stops the install before the disk is touched
            for f in files {
                let got = sha256_of_file(&f.from).map_err(|e| nothing(format!("The layer {} ({}) cannot be read any more: {e}.", f.name, f.from.display())))?;
                if got != f.sha256 {
                    return Err(nothing(format!("The layer {} ({}) does not have the checksum its manifest names (the file changed or is damaged, so it is not copied).", f.name, f.from.display())));
                }
            }
            preflight_fits(plan, g, *bytes + manifest.len() as u64)?;
        }
        SourceSystem::FullRamDisk { .. } | SourceSystem::SeedOnBoot { .. } => {}
    }
    Ok(())
}

/// Reads of the disk that follow come from the disk, not from the memory that just took the writes (as far as the system allows:
/// Linux drops the cached pages of the device; other systems re-read what they have not kept).
fn drop_cache(path: &Path) {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        if let Ok(f) = std::fs::File::open(path) {
            let _ = f.sync_all();
            // SAFETY: plain advice on an open descriptor; offset 0 and length 0 mean the whole file.
            unsafe { libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = path;
}

/// The install-time self-check (KI-7650): after everything is written, read the new disk back the way its first start will and make
/// sure it holds everything that start needs: the partitions, the boot files, the system itself, the install record, the data
/// partition's marker. `carried_sha256`: the checksum of the system image the installer copied onto the boot volume, when it did.
/// `Err` is a loud failure ("Do not boot this disk"); `Ok` gives the lines that were checked.
pub fn self_check(plan: &Plan, carried_sha256: Option<&str>) -> Result<Vec<String>, String> {
    let fail = |what: String| format!("self-check FAILED: {what}. Do not boot this disk.");
    let d = &plan.target.drive;
    let path = Path::new(&d.path);
    drop_cache(path);
    let mut f = std::fs::File::open(path).map_err(|e| fail(format!("{} cannot be opened to read it back ({e})", d.path)))?;
    let mut lines = Vec::new();
    // 1. the partition table, read the way the kernel of the first start reads it
    let (boot_off, data_off, data_number, data_partuuid) = match (plan.table, plan.gpt.as_ref()) {
        (TableKind::Gpt, Some(g)) => {
            let parsed = gptfmt::read_gpt(&mut f, g.sector_size, g.total_sectors).map_err(|e| fail(format!("the partition table of the new disk cannot be read back ({e})")))?;
            if !parsed.primary_ok || !parsed.backup_ok || !parsed.problems.is_empty() {
                return Err(fail(format!("the two copies of the partition table are not both valid ({})", parsed.problems.join("; "))));
            }
            let by = |name: &str| parsed.table.entries.iter().find(|e| e.name == name);
            let (Some(boot), Some(data)) = (by(gpt_install::NAME_BOOT), by(gpt_install::NAME_DATA)) else {
                return Err(fail("the partition table of the new disk has no boot volume and data partition of IYAKKI's names".into()));
            };
            if (boot.first_lba, boot.sectors()) != g.esp || (data.first_lba, data.sectors()) != g.data {
                return Err(fail("the partitions on the new disk are not where the plan put them".into()));
            }
            lines.push(format!("partition table: GPT, both copies valid; boot volume is partition {}, data partition is partition {}", boot.index, data.index));
            (g.bytes(g.esp.0), g.bytes(g.data.0), data.index, gptfmt::guid_to_string(&data.guid).to_ascii_lowercase())
        }
        (TableKind::Gpt, None) => return Err(fail("the plan has no GPT layout to check the disk against".into())),
        (TableKind::Mbr, _) => {
            let mut s0 = vec![0u8; 512];
            f.seek(SeekFrom::Start(0)).and_then(|_| f.read_exact(&mut s0)).map_err(|e| fail(format!("the first sector of the new disk cannot be read back ({e})")))?;
            let ((_, _, b_start, b_secs), (_, t2, d_start, d_secs)) = (entry(&s0, 0), entry(&s0, 1));
            let sig = u32::from_le_bytes([s0[440], s0[441], s0[442], s0[443]]);
            if s0[510..512] != [0x55, 0xAA] || (b_start, b_secs) != (plan.source.p1_start, plan.source.p1_sectors) || t2 != 0x83 || (d_start, d_secs) != (plan.layout.data_start, plan.layout.data_sectors) || sig == 0 {
                return Err(fail("the partition table (MBR) on the new disk is not the planned one".into()));
            }
            lines.push("partition table: MBR; boot volume is partition 1, data partition is partition 2".to_string());
            (b_start * 512, d_start * 512, 2, format!("{sig:08x}-02"))
        }
    };
    // 2. the boot volume: every start file of the source is on it; 3. the system; 4. the install record
    let looked = match &plan.source.system {
        SourceSystem::Unknown(why) => {
            lines.push(format!("boot volume: copied as it is and compared by checksum; its files were not looked into ({why})"));
            false
        }
        SourceSystem::Missing(why) => return Err(fail(format!("the new disk holds no system: {why}"))),
        _ => true,
    };
    if looked {
        let carry = matches!(plan.source.system, SourceSystem::OnData { .. } | SourceSystem::LayersOnData { .. });
        let layers = matches!(plan.source.system, SourceSystem::LayersOnData { .. });
        let wanted: Vec<crate::fatclone::Item> = {
            let mut sf = std::fs::File::open(&plan.source.path).map_err(|e| fail(format!("the source {} cannot be read to compare with ({e})", plan.source.path.display())))?;
            let mut sfat = crate::fatclone::Fat32::open(&mut sf, plan.source.p1_start * 512).map_err(|e| fail(format!("the source's boot volume cannot be read to compare with ({e})")))?;
            sfat.walk_long().map_err(|e| fail(format!("the source's boot volume cannot be read to compare with ({e})")))?.into_iter().filter(|i| !i.dir && !(carry && crate::leanstrip::is_leftover(&i.path)) && !i.path.eq_ignore_ascii_case(&format!("/{DISK_RECORD}"))).collect()
        };
        let mut fat = crate::fatclone::Fat32::open(&mut f, boot_off).map_err(|e| fail(format!("the boot volume of the new disk cannot be read as a FAT32 volume ({e})")))?;
        let items = fat.walk_long().map_err(|e| fail(format!("the boot volume of the new disk cannot be read ({e})")))?;
        let find = |p: &str| items.iter().find(|i| !i.dir && i.path.eq_ignore_ascii_case(p));
        for w in &wanted {
            match find(&w.path) {
                None => return Err(fail(format!("the boot volume of the new disk is missing {} (it is on the source)", w.path.trim_start_matches('/')))),
                Some(i) if i.size != w.size => return Err(fail(format!("{} on the boot volume of the new disk has {} bytes; the source's has {}", w.path.trim_start_matches('/'), i.size, w.size))),
                Some(_) => {}
            }
        }
        lines.push(format!("boot volume: all {} start files of the source are on it with the same sizes", wanted.len()));
        let (sys_path, sys_bytes, sys_id) = record_system(&plan.source.system).ok_or_else(|| fail("the plan names no system".into()))?;
        let Some(sys) = find(&format!("/{sys_path}")).cloned() else {
            return Err(fail(format!("the new disk holds no system: {sys_path} is missing from its boot volume{}", if carry { " (the system is on the source's data volume and was not copied)" } else { "" })));
        };
        if sys.size as u64 != sys_bytes {
            return Err(fail(format!("{sys_path} on the new disk has {} bytes, not the {sys_bytes} of the system that was to be copied", sys.size)));
        }
        if let SourceSystem::LayersOnData { manifest, files, .. } = &plan.source.system {
            // the seed manifest is the planned text, and every carried layer is on the new disk with the checksum its manifest names
            let mut fat = crate::fatclone::Fat32::open(&mut f, boot_off).map_err(|e| fail(format!("the boot volume of the new disk cannot be read ({e})")))?;
            let on_disk = fat.read_file(&sys).map_err(|e| fail(format!("{sys_path} cannot be read back ({e})")))?;
            if on_disk != manifest.as_bytes() {
                return Err(fail(format!("{sys_path} on the new disk is not the seed manifest that was written")));
            }
            for lf in files {
                let Some(item) = find(&format!("/{}", lf.to)).cloned() else { return Err(fail(format!("the layer {} is missing from the new disk ({} is not on its boot volume)", lf.name, lf.to))) };
                if item.size as u64 != lf.bytes {
                    return Err(fail(format!("the layer {} on the new disk has {} bytes, not the {} that were copied", lf.name, item.size, lf.bytes)));
                }
                let mut h = Sha256::new();
                fat.read_file_with(&item, &mut |b| h.update(b)).map_err(|e| fail(format!("the layer {} cannot be read back ({e})", lf.name)))?;
                let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
                if got != lf.sha256 {
                    return Err(fail(format!("the layer {} on the new disk does not have the checksum of the layer that was copied (expected {}…, read {}…)", lf.name, &lf.sha256[..12], &got[..12])));
                }
            }
            lines.push(format!("system: {} layer file(s) and the seed manifest {sys_path} read back from the new disk; every layer's checksum equals the one its manifest names", files.len()));
        } else if carry {
            let mut head = Vec::new();
            let mut h = Sha256::new();
            let direct = fat.contiguous(&sys).then(|| fat.offset_of(&sys)).flatten();
            let got = match (direct, carried_sha256) {
                // one unbroken run: read it straight from the disk, past any cache
                (Some(off), Some(want)) => {
                    head = {
                        let mut b = vec![0u8; 4];
                        f.seek(SeekFrom::Start(off)).and_then(|_| f.read_exact(&mut b)).map_err(|e| fail(format!("{sys_path} cannot be read back ({e})")))?;
                        b
                    };
                    writer::verify_range(path, off, sys_bytes, want, &mut |_| {}).map_err(|e| fail(format!("{sys_path} on the new disk does not have the checksum of the system that was copied ({})", e.lines().next().unwrap_or(""))))?;
                    want.to_string()
                }
                _ => {
                    let mut fat = crate::fatclone::Fat32::open(&mut f, boot_off).map_err(|e| fail(format!("the boot volume of the new disk cannot be read ({e})")))?;
                    fat.read_file_with(&sys, &mut |b| {
                        if head.len() < 4 {
                            head.extend_from_slice(&b[..b.len().min(4 - head.len())]);
                        }
                        h.update(b);
                    })
                    .map_err(|e| fail(format!("{sys_path} cannot be read back ({e})")))?;
                    h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
                }
            };
            if head != SQUASHFS_MAGIC {
                return Err(fail(format!("{sys_path} on the new disk is not a squashfs image")));
            }
            match carried_sha256 {
                Some(want) if want != got => return Err(fail(format!("{sys_path} on the new disk does not have the checksum of the system that was copied (expected {}…, read {}…)", &want[..want.len().min(12)], &got[..12]))),
                Some(_) => lines.push(format!("system: boot/root.sfs{} ({}) read back from the new disk; its checksum (sha256 {}…) equals the copied system's", sys_id.as_ref().map_or(String::new(), |i| format!(", version {i}")), human_size(sys_bytes), &got[..12])),
                None => lines.push(format!("system: boot/root.sfs ({}) read back from the new disk (sha256 {}…); no checksum of the copy was given to compare with", human_size(sys_bytes), &got[..12])),
            }
        } else {
            lines.push(format!("system: {sys_path} ({}) is on the boot volume, the size the source's has", human_size(sys_bytes)));
        }
        // 4. the install record names the data partition the table really holds
        if let Err(why) = record_planned(plan) {
            lines.push(format!("install record: NOT written ({why}); the first stage takes the data partition of the boot volume's own disk by its same-disk rule"));
            return data_partition_check(plan, &mut f, data_off, data_number, lines);
        }
        let mut fat = crate::fatclone::Fat32::open(&mut f, boot_off).map_err(|e| fail(format!("the boot volume of the new disk cannot be read ({e})")))?;
        let Some(rec) = find(&format!("/{DISK_RECORD}")) else { return Err(fail(format!("the install record {DISK_RECORD} is missing from the boot volume"))) };
        let text = String::from_utf8_lossy(&fat.read_file(rec).map_err(|e| fail(format!("the install record {DISK_RECORD} cannot be read back ({e})")))?).into_owned();
        let named = record_value(&text, "data-partuuid").unwrap_or("");
        if !text.starts_with(DISK_RECORD_MAGIC) || named != data_partuuid || record_value(&text, "data-partition") != Some(data_number.to_string().as_str()) {
            return Err(fail(format!("the install record {DISK_RECORD} names data partition \"{named}\" (number {}), but the partition table of the new disk holds {data_partuuid} (number {data_number})", record_value(&text, "data-partition").unwrap_or("?"))));
        }
        if record_value(&text, "system") != Some(sys_path.as_str()) || carried_sha256.is_some_and(|w| carry && !layers && record_value(&text, "system-sha256") != Some(w)) {
            return Err(fail(format!("the install record {DISK_RECORD} does not name the system that is on the disk ({sys_path})")));
        }
        lines.push(format!("install record: {DISK_RECORD} names this disk's own data partition (partition {data_number}, PARTUUID {data_partuuid})"));
    }
    data_partition_check(plan, &mut f, data_off, data_number, lines)
}

/// The last part of [`self_check`]: the data partition carries the marker the first start formats it by, and the choices.
fn data_partition_check(plan: &Plan, f: &mut std::fs::File, data_off: u64, data_number: u32, mut lines: Vec<String>) -> Result<Vec<String>, String> {
    let fail = |what: String| format!("self-check FAILED: {what}. Do not boot this disk.");
    let conf = iyakki_storage::pending_conf_bytes(&plan.choices.conf_text()).map_err(&fail)?;
    let off = iyakki_storage::PENDING_CONF_OFFSET as usize;
    let mut m = vec![0u8; (off + conf.len()).max(8192)];
    f.seek(SeekFrom::Start(data_off)).and_then(|_| f.read_exact(&mut m)).map_err(|e| fail(format!("the data partition cannot be read back ({e})")))?;
    if iyakki_storage::classify(&m) != iyakki_storage::Content::Pending {
        return Err(fail("the data partition does not carry the \"format me\" marker: the first start would not make the data volume".into()));
    }
    if m[off..off + conf.len()] != conf[..] {
        return Err(fail("the data partition does not carry your choices (zram, swap file, host name) as they were written".into()));
    }
    lines.push(format!("data partition: partition {data_number} ({}) carries the marker and your choices; the first start formats it as IYAKKI-DATA", human_size(plan.layout.data_sectors * 512)));
    Ok(lines)
}

fn random_signature() -> [u8; 4] {
    let mut b = [0u8; 4];
    let ok = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_ok();
    if !ok || b == [0; 4] {
        b = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()).to_le_bytes();
    }
    b
}

/// Do it. With `dry_run` nothing is opened for writing. Order: data marker and settings, end-of-disk wipe, the boot area
/// without its first sector, then the first sector (the partition table) last, so a half-finished install never looks
/// bootable. `mounts` is the current text of /proc/mounts, checked again just before writing.
pub fn execute(plan: &Plan, dry_run: bool, proc_mounts: &str, progress: &mut dyn FnMut(Progress)) -> Result<InstallReport, String> {
    let d = &plan.target.drive;
    if drives::mounts_of(&d.name, &drives::parse_proc_mounts(proc_mounts)).first().is_some() {
        return Err(format!("{} was mounted while the installer was waiting; nothing was written", d.path));
    }
    if dry_run {
        return Ok(InstallReport { written: 0, head_sha256: String::new(), dry_run: true, checks: vec![] });
    }
    preflight(plan)?;
    if plan.table == TableKind::Gpt {
        return gpt_install::execute(plan, progress);
    }
    let t0 = Instant::now();
    let total = plan.source.copy_bytes + MIB;
    let mut s0 = plan.source.sector0.clone();
    let signature = random_signature();
    patch_mbr(&mut s0, d.size_bytes, signature)?;
    let mut src = std::fs::File::open(&plan.source.path).map_err(|e| format!("{}: {e}", plan.source.path.display()))?;
    let mut dst = std::fs::OpenOptions::new().write(true).open(&d.path).map_err(|e| format!("{}: {e}", d.path))?;
    let fail = |e: std::io::Error| format!("writing {}: {e}\nThe disk may be half-written; do not boot it.", d.path);
    // 1. the data partition's marker and the settings
    let mut marker = vec![0u8; MIB as usize];
    marker[..iyakki_storage::PENDING_MARKER.len()].copy_from_slice(iyakki_storage::PENDING_MARKER);
    let conf = iyakki_storage::pending_conf_bytes(&plan.choices.conf_text())?;
    let off = iyakki_storage::PENDING_CONF_OFFSET as usize;
    marker[off..off + conf.len()].copy_from_slice(&conf);
    let data_off = plan.layout.data_start * 512;
    dst.seek(SeekFrom::Start(data_off)).and_then(|_| dst.write_all(&marker)).map_err(fail)?;
    // 2. the end of the disk: a stale backup GPT would confuse the kernel
    let tail = d.size_bytes.min(MIB);
    dst.seek(SeekFrom::Start(d.size_bytes - tail)).and_then(|_| dst.write_all(&vec![0u8; tail as usize])).map_err(fail)?;
    progress(Progress { phase: Phase::Writing, done: MIB, total, elapsed: t0.elapsed() });
    // 3. the boot area, sector 0 excluded
    let mut h = Sha256::new();
    h.update(&s0);
    src.seek(SeekFrom::Start(512)).map_err(|e| e.to_string())?;
    dst.seek(SeekFrom::Start(512)).map_err(fail)?;
    let mut buf = vec![0u8; BLOCK];
    let (mut done, mut since_flush) = (512u64, 0u64);
    while done < plan.source.copy_bytes {
        let want = ((plan.source.copy_bytes - done) as usize).min(BLOCK);
        src.read_exact(&mut buf[..want]).map_err(|e| format!("reading {}: {e}", plan.source.path.display()))?;
        h.update(&buf[..want]);
        dst.write_all(&buf[..want]).map_err(fail)?;
        done += want as u64;
        since_flush += want as u64;
        if since_flush >= 8 * MIB {
            dst.sync_data().map_err(fail)?;
            since_flush = 0;
        }
        progress(Progress { phase: Phase::Writing, done: MIB + done, total, elapsed: t0.elapsed() });
    }
    dst.sync_all().map_err(fail)?;
    // 4. the partition table, last
    dst.seek(SeekFrom::Start(0)).and_then(|_| dst.write_all(&s0)).map_err(fail)?;
    progress(Progress { phase: Phase::Syncing, done: total, total, elapsed: t0.elapsed() });
    dst.sync_all().map_err(fail)?;
    drop(dst);
    let sha = h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    // 5. read it back
    writer::verify(Path::new(&d.path), plan.source.copy_bytes, &sha, progress).map_err(|e| format!("{e}\nDo not boot this disk."))?;
    let mut back = std::fs::File::open(&d.path).map_err(|e| e.to_string())?;
    let mut m = vec![0u8; 8192];
    back.seek(SeekFrom::Start(data_off)).and_then(|_| back.read_exact(&mut m)).map_err(|e| format!("reading back the data partition: {e}"))?;
    if iyakki_storage::classify(&m) != iyakki_storage::Content::Pending {
        return Err("verification FAILED: the data partition marker did not arrive. Do not boot this disk.".into());
    }
    drop(back);
    // 6. the install record (after the compare: it changes the copied boot volume), then the self-check
    if let (Some((sys_path, sys_bytes, _)), Ok(())) = (record_system(&plan.source.system), record_planned(plan)) {
        let rw = std::fs::OpenOptions::new().read(true).write(true).open(&d.path).map_err(|e| format!("{}: {e}", d.path))?;
        let text = disk_record_text(&format!("{:08x}-02", u32::from_le_bytes(signature)), 2, Some((&sys_path, sys_bytes, None, None)));
        write_disk_record(&rw, plan.source.p1_start * 512, plan.source.p1_sectors * 512, &text).map_err(|e| format!("writing the install record on {}: {e}\nDo not boot this disk.", d.path))?;
        rw.sync_all().map_err(|e| format!("flushing {}: {e}\nDo not boot this disk.", d.path))?;
    }
    let checks = self_check(plan, None)?;
    drives::reread_partitions(&d.path);
    Ok(InstallReport { written: total, head_sha256: sha, dry_run: false, checks })
}

/// Where the installer looks on a real machine (tests pass a made-up tree instead).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub sys: PathBuf,
    pub dev: PathBuf,
    pub mounts: PathBuf,
    pub swaps: PathBuf,
}

impl Paths {
    pub fn real() -> Paths {
        Paths { sys: "/sys".into(), dev: "/dev".into(), mounts: iyakki_storage::MOUNTS_PATH.into(), swaps: iyakki_storage::SWAPS_PATH.into() }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn real_paths_are_the_kernel_ones() {
        let p = super::Paths::real();
        assert_eq!((p.sys.to_str(), p.dev.to_str(), p.mounts.to_str(), p.swaps.to_str()), (Some("/sys"), Some("/dev"), Some("/proc/mounts"), Some("/proc/swaps")));
    }

    use super::*;

    pub(crate) fn tmp(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("iyakki-inst-{}-{tag}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A small fake install template: MBR + gap + FAT boot partition "IYAKKI-BOOT" + data partition.
    pub(crate) fn template(path: &Path) -> Vec<u8> {
        let mut t = vec![0u8; 8 * 1024 * 1024];
        for (i, b) in t[..440].iter_mut().enumerate() {
            *b = (i % 251) as u8 + 1;
        }
        t[440..444].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        // like GRUB's boot.img and core.img: the boot code names the core image's sector (1), whose first sector ends with a
        // block list {start 2, 10 sectors, segment 0x820}
        t[0x5C..0x64].copy_from_slice(&1u64.to_le_bytes());
        for (i, x) in t[512..512 + 11 * 512].iter_mut().enumerate() {
            *x = (i * 13 % 251) as u8 + 1;
        }
        t[512 + 488..512 + 500].fill(0); // the zero-length entry that ends the block list, as in GRUB's diskboot.img
        t[512 + 500..512 + 508].copy_from_slice(&2u64.to_le_bytes());
        t[512 + 508..512 + 510].copy_from_slice(&10u16.to_le_bytes());
        t[512 + 510..512 + 512].copy_from_slice(&0x820u16.to_le_bytes());
        let (p1, p2) = (446, 462);
        t[p1] = 0x80;
        t[p1 + 4] = 0xEF;
        t[p1 + 8..p1 + 12].copy_from_slice(&2048u32.to_le_bytes());
        t[p1 + 12..p1 + 16].copy_from_slice(&8192u32.to_le_bytes()); // 4 MiB
        t[p2 + 4] = 0x83;
        t[p2 + 8..p2 + 12].copy_from_slice(&10240u32.to_le_bytes());
        t[p2 + 12..p2 + 16].copy_from_slice(&2048u32.to_le_bytes());
        t[510] = 0x55;
        t[511] = 0xAA;
        let b = 2048 * 512;
        t[b + 71..b + 82].copy_from_slice(b"IYAKKI-BOOT");
        t[b + 510] = 0x55;
        t[b + 511] = 0xAA;
        for (i, x) in t[b + 4096..b + 4096 + 100000].iter_mut().enumerate() {
            *x = (i * 7 % 256) as u8;
        }
        std::fs::write(path, &t).unwrap();
        t
    }

    pub(crate) fn disk(name: &str, gb: u64) -> DiskInfo {
        DiskInfo {
            drive: Drive { path: format!("/dev/{name}"), name: name.into(), model: "Samsung SSD".into(), size_bytes: gb * 1_000_000_000, removable: false, usb: false, read_only: false, mounts: vec![], swap: false },
            serial: "S123".into(),
            logical_sector: 512,
            partitions: vec![(partition_name(name, 1), 500_000_000, "vfat".into()), (partition_name(name, 2), 200_000_000_000, "ntfs".into())],
            gpt: true,
            table: "GPT".into(),
        }
    }

    pub(crate) fn src() -> SourceInfo {
        let d = tmp("srcinfo");
        template(&d.join("t.img"));
        read_source(&d.join("t.img")).unwrap()
    }

    #[test]
    fn the_secure_boot_certificate_is_recognised_by_its_path_and_a_non_fat_template_is_not_signed() {
        assert!(has_mok_cert(["/EFI", "/efi/iyakki/IYAKKI-MOK.CER"].into_iter()));
        assert!(!has_mok_cert(["/EFI/BOOT/bootx64.efi"].into_iter()));
        assert!(SECURE_BOOT_NOTE.contains("Enroll key from disk") && SECURE_BOOT_NOTE.contains("iyakki-mok.cer"));
        let junk = SourceInfo { path: "/nonexistent/template.img".into(), sector0: vec![], p1_start: 1, p1_sectors: 1, p2_start: 2, copy_bytes: 512, bios: None, system: SourceSystem::Unknown(String::new()) };
        assert!(!is_secure_boot_image(&junk));
    }

    #[test]
    fn partition_names_follow_the_kernel() {
        assert_eq!(partition_name("sda", 2), "sda2");
        assert_eq!(partition_name("nvme0n1", 1), "nvme0n1p1");
        assert_eq!(partition_name("mmcblk0", 2), "mmcblk0p2");
        assert_eq!(partition_name("vda", 1), "vda1");
    }

    /// The Raspberry Pi card image (docs/BOARD-RPI5-FIRST-BOOT.md) has its boot volume in a FAT32 (LBA) partition, type 0x0C, which is what a
    /// Pi expects; a PC template names an EFI System Partition (0xEF). Both are accepted; any other type is still refused.
    #[test]
    fn a_raspberry_pi_card_image_with_a_fat32_lba_boot_partition_is_a_boot_disk() {
        let d = tmp("pi-type");
        let t = template(&d.join("t.img"));
        for (ty, ok) in [(0xEFu8, true), (0x0C, true), (0x0B, false), (0x83, false), (0x07, false)] {
            let mut x = t.clone();
            x[446 + 4] = ty;
            std::fs::write(d.join("x.img"), &x).unwrap();
            let r = read_source(&d.join("x.img"));
            assert_eq!(r.is_ok(), ok, "partition type {ty:#x}: {:?}", r.err());
            if ok {
                let s = r.unwrap();
                assert_eq!((s.p1_start, s.p2_start), (2048, 10240));
            }
        }
    }

    #[test]
    fn the_source_must_be_an_iyakki_boot_disk() {
        let d = tmp("source");
        let t = template(&d.join("t.img"));
        let s = read_source(&d.join("t.img")).unwrap();
        assert_eq!((s.p1_start, s.p1_sectors, s.p2_start, s.copy_bytes), (2048, 8192, 10240, 10240 * 512));
        assert_eq!(s.sector0, t[..512]);
        let mut bad = t.clone();
        bad[2048 * 512 + 71..2048 * 512 + 82].copy_from_slice(b"SOMETHINGEL");
        std::fs::write(d.join("bad.img"), &bad).unwrap();
        assert!(read_source(&d.join("bad.img")).unwrap_err().contains("IYAKKI-BOOT"));
        std::fs::write(d.join("zero.img"), vec![0u8; 4096]).unwrap();
        assert!(read_source(&d.join("zero.img")).unwrap_err().contains("no partition table"));
        let mut wrong = t.clone();
        wrong[446 + 4] = 0x0B;
        std::fs::write(d.join("wrong.img"), &wrong).unwrap();
        assert!(read_source(&d.join("wrong.img")).unwrap_err().contains("not an IYAKKI boot disk"));
        assert!(read_source(&d.join("missing")).is_err());
        // the FAT16 label position works too
        let mut f16 = t.clone();
        f16[2048 * 512 + 71..2048 * 512 + 82].copy_from_slice(&[b' '; 11]);
        f16[2048 * 512 + 43..2048 * 512 + 54].copy_from_slice(b"IYAKKI-BOOT");
        std::fs::write(d.join("f16.img"), &f16).unwrap();
        assert!(read_source(&d.join("f16.img")).is_ok());
    }

    #[test]
    fn find_source_prefers_the_removable_boot_disk_and_skips_the_target() {
        let dev = tmp("devdir");
        let d = tmp("findsrc");
        template(&dev.join("sdb"));
        template(&dev.join("sdc"));
        let mut usb = disk("sdb", 16);
        usb.drive.usb = true;
        usb.drive.removable = true;
        let internal = disk("sdc", 500);
        let none = disk("sdd", 500);
        assert_eq!(find_source(&[usb.clone(), internal.clone(), none.clone()], &dev, None).unwrap().path, dev.join("sdb"), "the stick wins");
        assert_eq!(find_source(&[usb.clone(), internal.clone()], &dev, Some("sdb")).unwrap().path, dev.join("sdc"), "never the target");
        assert!(find_source(&[none.clone()], &dev, None).unwrap_err().contains("no IYAKKI boot disk"));
        let mut other = internal.clone();
        other.drive.name = "sde".into();
        template(&dev.join("sde"));
        assert!(find_source(&[internal, other], &dev, None).unwrap_err().contains("several"));
        let _ = d;
    }

    #[test]
    fn plan_for_an_internal_disk_shows_everything_and_warns() {
        let p = make_plan(&[disk("nvme0n1", 512)], "/dev/nvme0n1", &src(), &Choices::default()).unwrap();
        assert_eq!(p.layout.data_start, 10240);
        assert_eq!(p.layout.data_sectors % 2048, 0);
        assert!(p.layout.data_start + p.layout.data_sectors <= 512_000_000_000 / 512);
        let text = p.render();
        for want in ["/dev/nvme0n1", "512.0 GB", "serial S123", "nvme0n1p2", "ntfs", "IYAKKI-BOOT", "IYAKKI-DATA", "zram auto", "internal disk", "GPT", "read everything back"] {
            assert!(text.contains(want), "{want} in:\n{text}");
        }
    }

    #[test]
    fn unsafe_targets_are_refused_with_the_reason() {
        let s = src();
        let c = Choices::default();
        let mut sys = disk("nvme0n1", 512);
        sys.drive.mounts = vec![("/dev/nvme0n1p2".into(), "/".into())];
        assert!(make_plan(&[sys], "nvme0n1", &s, &c).unwrap_err().contains("running system"));
        let mut mounted = disk("sda", 512);
        mounted.drive.mounts = vec![("/dev/sda1".into(), "/mnt/x".into())];
        assert!(make_plan(&[mounted], "sda", &s, &c).unwrap_err().contains("Unmount it first"));
        let mut ro = disk("sdb", 512);
        ro.drive.read_only = true;
        assert!(make_plan(&[ro], "sdb", &s, &c).unwrap_err().contains("write-protected"));
        let mut swap = disk("sdc", 512);
        swap.drive.swap = true;
        assert!(make_plan(&[swap], "sdc", &s, &c).unwrap_err().contains("swap"));
        let mut fourk = disk("sdd", 512);
        fourk.logical_sector = 4096;
        assert!(make_plan(&[fourk], "sdd", &s, &c).unwrap_err().contains("4Kn"));
        assert!(make_plan(&[disk("sde", 2)], "sde", &s, &c).unwrap_err().contains("at least"));
        assert!(make_plan(&[disk("sdf", 512)], "sdz", &s, &c).unwrap_err().contains("not a disk"));
        let mut empty = disk("sdg", 512);
        empty.drive.size_bytes = 0;
        assert!(make_plan(&[empty], "sdg", &s, &c).unwrap_err().contains("no media"));
        // the disk we copy from
        let mut from = src();
        from.path = PathBuf::from("/dev/sdh");
        assert!(make_plan(&[disk("sdh", 512)], "sdh", &from, &c).unwrap_err().contains("copied from"));
        // the image file lives on a mount of the target
        let mut holder = disk("sdi", 512);
        holder.drive.mounts = vec![("/dev/sdi1".into(), "/mnt".into())];
        assert!(make_plan(&[holder], "sdi", &s, &c).is_err());
    }

    #[test]
    fn small_and_huge_disks_get_notes() {
        let s = src();
        let small = make_plan(&[disk("sda", 8)], "sda", &s, &Choices::default()).unwrap();
        assert!(small.warnings.iter().any(|w| w.contains("small")));
        let mut big = disk("sdb", 4096);
        big.gpt = false;
        let p = make_plan(&[big], "sdb", &s, &Choices::default()).unwrap();
        assert!(p.warnings.iter().any(|w| w.contains("2 TiB")), "{:?}", p.warnings);
        assert!(p.layout.data_start + p.layout.data_sectors <= 0xFFFF_FFFF);
        let mut usb = disk("sdc", 32);
        usb.drive.usb = true;
        usb.gpt = false;
        assert!(make_plan(&[usb], "sdc", &s, &Choices::default()).unwrap().warnings.is_empty());
    }

    #[test]
    fn choices_are_validated_and_become_a_config() {
        assert!(Choices::default().validate().is_ok());
        let c = Choices { zram: "4G,zstd".into(), swapfile: "2G".into(), hostname: Some("laptop-1".into()) };
        assert!(c.validate().is_ok());
        let t = c.conf_text();
        let r = iyakki_zram::config::resolve("", &t);
        assert_eq!((r.config.size, r.config.swapfile), (iyakki_zram::Size::Bytes(4 << 30), Some(2 << 30)));
        assert!(t.contains("hostname=laptop-1"));
        for bad in [Choices { zram: "potato".into(), ..Default::default() }, Choices { swapfile: "lots".into(), ..Default::default() }, Choices { hostname: Some("Bad Name".into()), ..Default::default() }, Choices { hostname: Some("-x".into()), ..Default::default() }] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
        assert!(Choices { zram: "off".into(), swapfile: "off".into(), hostname: None }.validate().is_ok());
    }

    #[test]
    fn typed_confirmation_needs_the_name_and_the_size() {
        let d = disk("sda", 512).drive;
        assert!(confirmation_ok("sda", "512.0 GB", &d));
        assert!(confirmation_ok(" /dev/sda ", "512.0gb", &d));
        assert!(!confirmation_ok("sda", "512 GB", &d), "the size as shown");
        assert!(!confirmation_ok("sdb", "512.0 GB", &d));
        assert!(!confirmation_ok("", "", &d));
        assert!(!confirmation_ok("sd", "512.0 GB", &d));
    }

    #[test]
    fn disks_are_listed_with_serial_sector_size_and_partitions() {
        let root = tmp("sys");
        let w = |rel: &str, v: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v).unwrap();
        };
        let base = "devices/pci0000:00/0000:00:1d.0/nvme/nvme0/nvme0n1";
        w(&format!("{base}/size"), "1000215216\n");
        w(&format!("{base}/removable"), "0\n");
        w(&format!("{base}/device/serial"), "S4EVNX0\n");
        w(&format!("{base}/device/model"), "Samsung SSD 970\n");
        w(&format!("{base}/queue/logical_block_size"), "4096\n");
        w(&format!("{base}/nvme0n1p1/size"), "1048576\n");
        w(&format!("{base}/nvme0n1p1/partition"), "1\n");
        w(&format!("{base}/nvme0n1p2/size"), "999000000\n");
        w(&format!("{base}/nvme0n1p2/partition"), "2\n");
        std::fs::create_dir_all(root.join("block")).unwrap();
        std::os::unix::fs::symlink(root.join(base), root.join("block/nvme0n1")).unwrap();
        let v = list_disks(&root, Path::new("/dev"), "", "");
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].serial.as_str(), v[0].logical_sector, v[0].partitions.len()), ("S4EVNX0", 4096, 2));
        assert_eq!(v[0].partitions[0].0, "nvme0n1p1");
        assert_eq!(v[0].drive.model, "Samsung SSD 970");
    }

    fn file_disk(dir: &Path, name: &str, mib: u64) -> (PathBuf, DiskInfo) {
        let f = dir.join(name);
        std::fs::File::create(&f).unwrap().set_len(mib * MIB).unwrap();
        let mut d = disk(name, 8);
        d.drive.path = f.display().to_string();
        d.drive.size_bytes = mib * MIB;
        d.drive.usb = true;
        d.gpt = false;
        d.table = String::new();
        d.partitions.clear();
        (f, d)
    }

    #[test]
    fn dry_run_writes_nothing_and_refuses_a_disk_mounted_meanwhile() {
        let dir = tmp("dry");
        let t = template(&dir.join("t.img"));
        let s = read_source(&dir.join("t.img")).unwrap();
        let (f, mut d) = file_disk(&dir, "target", 4200);
        d.drive.size_bytes = 8_000_000_000; // planned as an 8 GB disk, the file stays sparse
        let plan = make_plan(&[d.clone()], "target", &s, &Choices::default()).unwrap();
        let before = std::fs::read(&f).unwrap();
        let r = execute(&plan, true, "", &mut |_| panic!("no progress when nothing is written")).unwrap();
        assert!(r.dry_run && r.written == 0);
        assert_eq!(std::fs::read(&f).unwrap(), before, "the target is untouched");
        assert!(std::fs::read(&f).unwrap().iter().all(|b| *b == 0));
        let _ = t;
        let mut named = plan.clone();
        named.target.drive.name = "sda".into();
        named.target.drive.path = "/dev/sda".into();
        assert!(execute(&named, false, "/dev/sda1 /mnt vfat rw 0 0\n", &mut |_| {}).unwrap_err().contains("was mounted"));
    }

    #[test]
    fn installing_onto_an_image_file_gives_the_template_layout_and_a_marked_data_partition() {
        let dir = tmp("real");
        let t = template(&dir.join("t.img"));
        let s = read_source(&dir.join("t.img")).unwrap();
        let (f, mut disk) = file_disk(&dir, "target", 600);
        disk.drive.size_bytes = 600 * MIB;
        // pre-existing junk: an old GPT at the start and a stale backup at the end
        let mut old = vec![0u8; 600 * MIB as usize];
        old[512..520].copy_from_slice(b"EFI PART");
        let n = old.len();
        old[n - 512..n - 504].copy_from_slice(b"EFI PART");
        std::fs::write(&f, &old).unwrap();
        // 4 GB minimum applies to real disks: bypass by planning with a bigger nominal size, then write the small file
        let mut nominal = disk.clone();
        nominal.drive.size_bytes = 4_100_000_000;
        let mut plan = make_plan(&[nominal], "target", &s, &Choices { zram: "2G,lz4".into(), swapfile: "1G".into(), hostname: Some("mybox".into()) }).unwrap();
        plan.target.drive.size_bytes = 600 * MIB;
        plan.layout = patch_mbr(&mut s.sector0.clone(), 600 * MIB, [0; 4]).unwrap();
        let mut phases = Vec::new();
        let r = execute(&plan, false, "", &mut |p| phases.push(p.phase)).unwrap();
        assert!(!r.dry_run && r.written > 0);
        assert!(phases.contains(&Phase::Writing) && phases.contains(&Phase::Verifying));
        let out = std::fs::read(&f).unwrap();
        assert_eq!(out.len(), 600 * MIB as usize);
        assert_eq!(&out[512..s.copy_bytes as usize], &t[512..s.copy_bytes as usize], "boot area copied verbatim (except sector 0)");
        assert_eq!(&out[..440], &t[..440], "boot code identical");
        assert_ne!(&out[440..444], &t[440..444], "a fresh disk signature");
        assert_eq!(&out[446..462], &t[446..462], "partition 1 as built");
        let (_, ty, start, sectors) = entry(&out, 1);
        assert_eq!((ty, start), (0x83, 10240));
        assert_eq!(sectors, (600 * MIB / 512 - 10240) / 2048 * 2048);
        assert_ne!(&out[512..520], b"EFI PART", "the old GPT header is gone");
        assert!(out[n - 1024..].iter().all(|b| *b == 0), "the stale backup table is wiped");
        let part = &out[start as usize * 512..];
        assert_eq!(iyakki_storage::classify(&part[..65536]), iyakki_storage::Content::Pending);
        let tmpf = dir.join("part");
        std::fs::write(&tmpf, &part[..65536]).unwrap();
        let conf = iyakki_storage::read_pending_conf(&tmpf).unwrap();
        let rz = iyakki_zram::config::resolve("", &conf);
        assert_eq!((rz.config.algo.as_deref(), rz.config.swapfile), (Some("lz4"), Some(1 << 30)));
        assert!(conf.contains("hostname=mybox"));
        // fdisk agrees about the table, when it exists on this machine
        if let Ok(o) = std::process::Command::new("fdisk").arg("-l").arg(&f).output() {
            if o.status.success() {
                let text = String::from_utf8_lossy(&o.stdout);
                assert!(text.contains("EFI") && text.contains("Linux"), "{text}");
            }
        }
    }

    #[test]
    fn a_failed_read_of_the_source_is_reported() {
        let dir = tmp("failsrc");
        template(&dir.join("t.img"));
        let mut s = read_source(&dir.join("t.img")).unwrap();
        let (_, disk) = file_disk(&dir, "target", 600);
        let mut nominal = disk.clone();
        nominal.drive.size_bytes = 4_100_000_000;
        let mut plan = make_plan(&[nominal], "target", &s, &Choices::default()).unwrap();
        plan.target.drive.size_bytes = 600 * MIB;
        s.path = dir.join("gone.img");
        plan.source = s;
        assert!(execute(&plan, false, "", &mut |_| {}).is_err());
    }
}

#[cfg(test)]
mod already_installed_tests {
    use super::*;

    #[test]
    fn a_record_naming_a_partition_of_its_own_disk_is_a_completed_install() {
        let rec = disk_record_text("6bba4164-4571-4847-a4a0-01199cd2e42f", 2, None);
        assert!(record_names_own_data(&rec, &["11111111-0000-0000-0000-000000000000".into(), "6BBA4164-4571-4847-A4A0-01199CD2E42F".into()]));
    }

    #[test]
    fn a_record_of_another_disk_a_foreign_text_or_none_is_not() {
        let rec = disk_record_text("6bba4164-4571-4847-a4a0-01199cd2e42f", 2, None);
        assert!(!record_names_own_data(&rec, &["22222222-0000-0000-0000-000000000000".into()]));
        assert!(!record_names_own_data("hello\ndata-partuuid=6bba4164-4571-4847-a4a0-01199cd2e42f\n", &["6bba4164-4571-4847-a4a0-01199cd2e42f".into()]));
        assert!(!record_names_own_data("", &[]));
    }

    #[test]
    fn the_note_is_informational_and_the_refusal_is_gone() {
        assert_eq!(EARLIER_INSTALL_NOTE, "This computer already has IYAKKI from an earlier install.");
        let cli = include_str!("plan_cli.rs");
        assert!(!cli.contains("ALREADY_INSTALLED") && !cli.contains("return Ok(3)"), "an earlier install must never block a new one");
        assert!(cli.contains("EARLIER_INSTALL_NOTE"));
    }
}
